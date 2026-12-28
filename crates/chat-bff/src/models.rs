//! `GET /api/models`.

use std::sync::Arc;

use axum::{Extension, Json, Router, extract::State, middleware, routing::get};
use serde_json::{Value, json};

use crate::{
    auth::{self, Failure, Session},
    keys,
    llama_lb::KeyError,
    media,
    state::App,
};

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/models", get(list))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

/// The models that the user may use, in the format of llama-lb. `can` tells the web page what each
/// one is for.
async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<Json<Value>, Failure> {
    let Some(key) = keys::of(&app, &user) else {
        return Err(auth::end_sessions(&app, &user).await);
    };
    match app.llama_lb.models(&key).await {
        Ok(mut models) => {
            for model in models["data"].as_array_mut().into_iter().flatten() {
                model["can"] = json!(media::abilities(model));
            }
            Ok(Json(models))
        }
        Err(KeyError::Refused) => Err(auth::end_sessions(&app, &user).await),
        Err(KeyError::Other(error)) => Err(error.into()),
    }
}
