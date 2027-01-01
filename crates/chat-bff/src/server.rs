//! The HTTP server.

use std::{future::Future, net::SocketAddr, sync::Arc};

use anyhow::{Context, Result};
use axum::{
    Router,
    routing::get,
    serve::{ListenerExt, TapIo},
};
use tokio::{
    net::{TcpListener, TcpStream},
    signal::unix::{SignalKind, signal},
};

use crate::{
    announcements, auth, chat, computers, conversations, files, media, memory, models, pictures,
    preferred, skills, state::App, tools, web, web_search,
};

/// All routes.
pub(crate) fn app(app: Arc<App>) -> Router {
    let browser = app.web.as_ref().and_then(|web| web.browser());
    let search = browser.and_then(web_search::browser::Browser::origin);
    let page = web::routes(search.as_deref());
    Router::new()
        .merge(auth::routes(&app))
        .merge(models::routes(&app))
        .merge(conversations::routes(&app))
        .merge(chat::routes(&app))
        .merge(tools::routes(&app))
        .merge(computers::routes(&app))
        .merge(skills::routes(&app))
        .merge(files::routes(&app))
        .merge(media::jobs::routes(&app))
        .merge(pictures::routes(&app))
        .merge(announcements::routes(&app))
        .merge(preferred::routes(&app))
        .merge(memory::routes(&app))
        .merge(web_search::browser::routes(&app))
        .with_state(app)
        .route("/healthz", get(|| async { "ok" }))
        .merge(page)
}

/// Sends every token at once. By default, the system holds back a small packet until the previous one
/// was confirmed, which can take 40 ms.
fn without_delay(listener: TcpListener) -> TapIo<TcpListener, fn(&mut TcpStream)> {
    listener.tap_io(|connection| {
        if let Err(error) = connection.set_nodelay(true) {
            tracing::debug!("TCP_NODELAY not set: {error}");
        }
    })
}

/// Serves until SIGTERM or Ctrl-C, then lets running requests finish. Answers of models end at once,
/// and what they have is saved.
pub(crate) async fn serve(addr: SocketAddr, state: Arc<App>) -> Result<()> {
    // Handlers are installed before listening, so a signal during startup is not lost. As PID 1 in
    // a container, the process would ignore SIGTERM without one.
    let mut terminate = signal(SignalKind::terminate()).context("installing SIGTERM handler")?;
    let mut interrupt = signal(SignalKind::interrupt()).context("installing SIGINT handler")?;
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("listening on {addr}"))?;
    tracing::info!(%addr, "listening");
    media::jobs::resume(&state).await?;
    let stopping = Arc::clone(&state);
    let served = serve_until(listener, app(Arc::clone(&state)), async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        tracing::info!("shutting down");
        stopping.stop.cancel();
    })
    .await;
    // Also those whose browser has left, and what follows videos. After this, the database closes.
    state.answers.close();
    state.answers.wait().await;
    served
}

async fn serve_until(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    // The address of the client is for the limit of failed logins, which llama-lb keeps.
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(without_delay(listener), app)
        .with_graceful_shutdown(stop)
        .await
        .context("serving")
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use axum::serve::Listener as _;
    use tokio::sync::{Notify, oneshot};

    use super::*;
    use crate::testing;

    #[tokio::test]
    async fn healthz_answers_ok_and_only_to_get() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/healthz", listener.local_addr().unwrap());
        let state = testing::app(|_| {}).await;
        tokio::spawn(serve_until(
            listener,
            app(state.app),
            std::future::pending(),
        ));
        let response = reqwest::get(&url).await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.text().await.unwrap(), "ok");
        let response = reqwest::Client::new().post(&url).send().await.unwrap();
        assert_eq!(response.status(), 405);
    }

    #[tokio::test]
    async fn a_running_request_finishes_after_the_stop() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let started = Arc::new(Notify::new());
        let finish = Arc::new(Notify::new());
        let app = Router::new().route(
            "/slow",
            get({
                let (started, finish) = (Arc::clone(&started), Arc::clone(&finish));
                || async move {
                    started.notify_one();
                    finish.notified().await;
                    "done"
                }
            }),
        );
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(serve_until(listener, app, async move {
            let _ = stopped.await;
        }));
        let request = tokio::spawn(reqwest::get(format!("http://{addr}/slow")));
        started.notified().await;
        stop.send(()).unwrap();
        // New connections are refused while the old request still runs.
        tokio::time::timeout(Duration::from_secs(5), async {
            while TcpStream::connect(addr).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(!server.is_finished());
        finish.notify_one();
        assert_eq!(
            request.await.unwrap().unwrap().text().await.unwrap(),
            "done"
        );
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn small_packets_are_not_held_back() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut tapped = without_delay(listener);
        let _client = TcpStream::connect(addr).await.unwrap();
        let (accepted, _peer) = tapped.accept().await;
        assert!(accepted.nodelay().unwrap());
    }

    #[tokio::test]
    async fn an_address_in_use_is_named() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = testing::app(|_| {}).await;
        let error = serve(addr, state.app).await.unwrap_err();
        assert!(error.to_string().contains(&addr.to_string()), "{error}");
    }
}
