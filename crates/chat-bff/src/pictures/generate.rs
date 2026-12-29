//! `POST /api/pictures/generate`: a model makes a picture for the editor, or changes one. Nothing
//! is stored, because the user decides in the editor what to keep.

use std::sync::Arc;

use axum::{
    Extension,
    extract::{Multipart, State, multipart::MultipartError},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;

use crate::{
    auth::{self, Failure, Session},
    chat::too_large_or_bad,
    config::Secret,
    db::User,
    events::{self, Event, Problem},
    keys,
    llama_lb::KeyError,
    media::{self, Ability, Kind, Order},
    state::App,
    tools::File,
};

/// The picture comes in parts, because the browser is slow with long events. Divisible by three, so
/// that the base64 of the parts can be joined.
const PART: usize = 96 << 10;

/// The `order` of the form.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wanted {
    model: String,
    /// Upscalers need none.
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    size: Option<String>,
}

struct Work {
    app: Arc<App>,
    user: User,
    key: Secret,
    order: Order,
    prompt: String,
    picture: Option<File>,
    mask: Option<File>,
}

pub async fn generate(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    form: Multipart,
) -> Result<Response, Failure> {
    let (wanted, picture, mask) = read(form).await?;
    let order = Order {
        kind: Kind::Image,
        model: wanted.model,
        size: wanted.size,
        n: None,
        seconds: None,
    };
    let prompt = wanted.prompt.trim().to_owned();
    let is_empty = prompt.is_empty() && picture.is_none();
    let is_lost = mask.is_some() && picture.is_none();
    if is_empty || is_lost || !order.fits(&prompt, usize::from(picture.is_some())) {
        return Err(Failure::BadRequest);
    }

    let Some(key) = keys::of(&app, &user) else {
        return Err(auth::end_sessions(&app, &user).await);
    };
    let models = match app.llama_lb.models(&key).await {
        Ok(models) => models,
        Err(KeyError::Refused) => return Err(auth::end_sessions(&app, &user).await),
        Err(KeyError::Other(error)) => return Err(error.into()),
    };
    let model = media::find(&models, &order.model).ok_or(Failure::ModelNotFound)?;
    let can = media::abilities(model);
    let needed = if picture.is_some() {
        Ability::EditImage
    } else {
        Ability::MakeImage
    };
    if !can.contains(&needed) {
        return Err(Failure::ModelNotFound);
    }

    let work = Work {
        app: Arc::clone(&app),
        user,
        key,
        order,
        prompt,
        picture,
        // The editor lays the result back by the mask in any case.
        mask: mask.filter(|_| can.contains(&Ability::Mask)),
    };
    let (events, received) = mpsc::channel(4);
    app.answers.spawn(async move {
        let app = Arc::clone(&work.app);
        // Whatever does not win is dropped, and with it the request to llama-lb.
        let made = tokio::select! {
            biased;
            () = events.closed() => return,
            () = app.stop.cancelled() => Err(Problem::new("stopped")),
            made = work.run() => made,
        };
        let file = match made {
            Ok(file) => file,
            Err(problem) => {
                let _ = events.send(problem.event()).await;
                return;
            }
        };
        let parts = file.content.chunks(PART).map(|part| Event {
            name: "part",
            data: json!({"content": STANDARD.encode(part)}),
        });
        let last = Event {
            name: "picture",
            data: json!({"mime": file.mime}),
        };
        for event in parts.chain([last]) {
            if events.send(event).await.is_err() {
                return;
            }
        }
    });
    Ok(events::respond(received))
}

impl Work {
    async fn run(self) -> Result<File, Problem> {
        let pictures = self.picture.into_iter().collect();
        let made = media::make_pictures(
            &self.app.llama_lb,
            &self.key,
            &self.order,
            &self.prompt,
            pictures,
            self.mask,
        );
        match made.await {
            // There is always one.
            Ok(made) => made.into_iter().next().ok_or_else(|| Problem::of_model("")),
            Err(error) => Err(Problem::refused(&self.app, &self.user, error).await),
        }
    }
}

/// The texts, the picture and the mask of a form.
async fn read(mut form: Multipart) -> Result<(Wanted, Option<File>, Option<File>), Failure> {
    let failed = |error: MultipartError| too_large_or_bad(error.status());
    let (mut wanted, mut picture, mut mask) = (None, None, None);
    while let Some(field) = form.next_field().await.map_err(failed)? {
        let name = field.name().unwrap_or_default().to_owned();
        let content = field.bytes().await.map_err(failed)?;
        let file = |name| media::picture(name, content.to_vec()).ok_or(Failure::NotAPicture);
        match name.as_str() {
            "order" => wanted = serde_json::from_slice(&content).ok(),
            "picture" => picture = Some(file("picture")?),
            "mask" => mask = Some(file("mask")?),
            _ => return Err(Failure::BadRequest),
        }
    }
    Ok((wanted.ok_or(Failure::BadRequest)?, picture, mask))
}

#[cfg(test)]
mod tests;
