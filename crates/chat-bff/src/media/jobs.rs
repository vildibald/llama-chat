//! Videos: starts them, follows them until their end, and `/api/videos/{id}`.

use std::{sync::Arc, time::Duration};

use anyhow::Result;
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    middleware,
    routing::get,
};
use serde_json::Value;
use tokio::{sync::oneshot, time::sleep};

use super::{Order, video};
use crate::{
    auth::{self, Failure, Session},
    config::Secret,
    db::{Unfinished, User, Video, now_ms},
    keys,
    llama_lb::{AskError, read_up_to},
    state::App,
    tools::File,
};

const POLL: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 2000 });
/// Between attempts while llama-lb does not work. Doubles until this.
const LONGEST_WAIT: Duration = Duration::from_millis(if cfg!(test) { 40 } else { 60_000 });
/// llama-lb says at once whether it starts a video. After this, nobody would know about it.
const START: Duration = Duration::from_mins(1);
/// A video that is not done by then never will be.
const MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_VIDEO: usize = 200 << 20;

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/videos/{id}", get(show).delete(cancel))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn show(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<Json<Video>, Failure> {
    let video = app.db.video(user.id, &id).await?;
    video.map(Json).ok_or(Failure::NotFound)
}

/// The task that follows the video notices this, and tells llama-lb.
async fn cancel(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<StatusCode, Failure> {
    let video = app.db.video(user.id, &id).await?;
    let video = video.ok_or(Failure::NotFound)?;
    app.db.fail_video(&video.id, "cancelled", "").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What a video is made from, and for whom.
pub struct Start {
    pub user: User,
    pub key: Secret,
    pub conversation: String,
    pub order: Order,
    pub prompt: String,
    pub first_frame: Option<File>,
}

/// Starts a video and returns its id. When the future is dropped, the video is cancelled.
pub async fn start(app: &Arc<App>, start: Start) -> Result<String, AskError> {
    let (sender, started) = oneshot::channel();
    let app = Arc::clone(app);
    let tracker = app.answers.clone();
    // On its own: once the request is on its way, llama-lb makes the video in any case, and someone
    // has to know its id.
    tracker.spawn(async move {
        let begun = begin(&app, &start).await;
        let id = begun.as_ref().ok().cloned();
        if sender.send(begun).is_err()
            && let Some(id) = id
            && let Err(error) = app.db.fail_video(&id, "cancelled", "").await
        {
            tracing::error!("{error:#}");
        }
    });
    let broken = |_| AskError::Other(String::new());
    started.await.map_err(broken)?
}

async fn begin(app: &Arc<App>, start: &Start) -> Result<String, AskError> {
    let Start {
        user, key, order, ..
    } = start;
    let nothing = || AskError::Other(String::new());
    let mut files = Vec::new();
    files.extend(start.first_frame.clone().map(|file| ("first_frame", file)));
    let state = async {
        let fields = order.fields(&start.prompt);
        let response = app.llama_lb.make(key, "/v1/videos", fields, files).await?;
        let body = read_up_to(response, 1 << 20).await.ok().flatten();
        let state = body.and_then(|body| serde_json::from_slice::<Value>(&body).ok());
        state.ok_or_else(nothing)
    };
    let state = tokio::time::timeout(START, state)
        .await
        .map_err(|_| nothing())??;
    let id = state["id"].as_str().filter(|id| is_plain(id));
    let Some(id) = id else {
        tracing::warn!("{} did not answer with a video", order.model);
        return Err(nothing());
    };
    let added = app
        .db
        .add_video(user.id, &start.conversation, id, &order.model);
    match added.await {
        Ok(Some(video)) => {
            let id = video.id.clone();
            follow(app, video);
            Ok(id)
        }
        // The user has deleted the conversation meanwhile, or the video cannot be saved.
        other => {
            if let Err(error) = other {
                tracing::error!("{error:#}");
            }
            give_up(app, key, id).await;
            Err(nothing())
        }
    }
}

/// Whether an id can be put into a path as it is.
fn is_plain(id: &str) -> bool {
    let is_allowed = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    (1..=200).contains(&id.len()) && id.bytes().all(is_allowed)
}

/// Goes on with the videos that were not finished when the server stopped.
pub async fn resume(app: &Arc<App>) -> Result<()> {
    for video in app.db.unfinished_videos().await? {
        follow(app, video);
    }
    Ok(())
}

fn follow(app: &Arc<App>, video: Unfinished) {
    let task = Arc::clone(app);
    let task = async move {
        if let Err(error) = watch(&task, &video).await {
            tracing::error!("a video is not followed any more until a restart: {error:#}");
        }
    };
    app.answers
        .spawn(app.stop.clone().run_until_cancelled_owned(task));
}

/// What there is to know about a video.
enum Progress {
    Unfinished {
        status: &'static str,
        progress: Option<i64>,
    },
    Done(File),
    Failed {
        code: &'static str,
        message: String,
    },
}

const fn failed(code: &'static str) -> Progress {
    Progress::Failed {
        code,
        message: String::new(),
    }
}

async fn watch(app: &App, video: &Unfinished) -> Result<()> {
    let Unfinished { id, .. } = video;
    let user = app.db.user(video.user_id).await?;
    let Some(key) = keys::of(app, &user) else {
        return app.db.fail_video(id, "video-lost", "").await;
    };
    let mut wait = POLL;
    loop {
        sleep(wait).await;
        if !app.db.is_video_unfinished(id).await? {
            // The user has cancelled it, or removed the answer or the conversation.
            give_up(app, &key, &video.llama_lb_id).await;
            return Ok(());
        }
        let state = look(app, &key, &video.llama_lb_id).await;
        match state {
            Ok(Progress::Unfinished { status, progress }) => {
                wait = POLL;
                app.db.note_progress(id, status, progress).await?;
            }
            Ok(Progress::Done(file)) => return app.db.finish_video(id, &file).await,
            Ok(Progress::Failed { code, message }) => {
                return app.db.fail_video(id, code, &message).await;
            }
            // The reason is in the log. llama-lb may be back soon, and goes on with its videos.
            Err(_) if now_ms() - video.created_at < MAX_AGE_MS => {
                wait = (wait * 2).min(LONGEST_WAIT);
            }
            Err(_) => return app.db.fail_video(id, "video-lost", "").await,
        }
    }
}

/// Asks llama-lb for the state, and for the file if the video is done.
async fn look(app: &App, key: &Secret, id: &str) -> Result<Progress, AskError> {
    let state = match app.llama_lb.video(key, id).await {
        Ok(state) => state,
        // A new key does not reach the videos of the old one.
        Err(AskError::NotFound | AskError::Refused) => return Ok(failed("video-lost")),
        Err(error) => return Err(error),
    };
    match state["status"].as_str().unwrap_or_default() {
        "completed" => {}
        "failed" | "cancelled" => {
            let error = &state["error"];
            return Ok(if error["code"] == "backend_lost" {
                failed("video-lost")
            } else {
                Progress::Failed {
                    code: "model-failed",
                    message: error["message"].as_str().unwrap_or_default().to_owned(),
                }
            });
        }
        status => {
            // Some engines send a fraction, and some nothing.
            #[allow(clippy::cast_possible_truncation, reason = "it is at most 100")]
            let percent = |progress: f64| progress.clamp(0.0, 100.0) as i64;
            return Ok(Progress::Unfinished {
                status: if status == "queued" {
                    "queued"
                } else {
                    "running"
                },
                progress: state["progress"].as_f64().map(percent),
            });
        }
    }
    // At once, because engines keep the files only for a while.
    let response = match app.llama_lb.video_file(key, id).await {
        Ok(response) => response,
        Err(AskError::NotFound) => return Ok(failed("video-expired")),
        Err(error) => return Err(error),
    };
    match read_up_to(response, MAX_VIDEO).await {
        Ok(Some(content)) => Ok(Progress::Done(video(content))),
        Ok(None) => Ok(failed("video-too-large")),
        Err(error) => {
            tracing::warn!("the file of a video broke off: {error:#}");
            Err(AskError::Other(String::new()))
        }
    }
}

/// Cancels a video in llama-lb, which frees its slot.
async fn give_up(app: &App, key: &Secret, id: &str) {
    let mut wait = POLL;
    for _ in 0..5 {
        match app.llama_lb.cancel_video(key, id).await {
            Ok(()) | Err(AskError::NotFound | AskError::Refused) => return,
            Err(_) => sleep(wait).await,
        }
        wait *= 2;
    }
    tracing::warn!("the video {id} could not be cancelled in llama-lb");
}
