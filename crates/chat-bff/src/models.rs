//! `GET /api/models`.

use std::sync::Arc;

use axum::{Extension, Json, Router, extract::State, middleware, routing::get};
use serde_json::{Value, json};

use crate::{
    auth::{self, Failure, Session},
    keys,
    llama_lb::KeyError,
    media::{self, Ability},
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
/// one is for, and `preferred` for which of that an admin prefers it.
async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<Json<Value>, Failure> {
    let Some(key) = keys::of(&app, &user) else {
        return Err(auth::end_sessions(&app, &user).await);
    };
    match app.llama_lb.models(&key).await {
        Ok(mut models) => {
            let preferred = app.db.preferred_models().await?;
            for model in models["data"].as_array_mut().into_iter().flatten() {
                let can = media::abilities(model);
                let is_preferred = |&ability: &Ability| {
                    preferred
                        .of(ability)
                        .is_some_and(|name| model["id"] == name)
                };
                let preferred: Vec<_> = can.iter().copied().filter(is_preferred).collect();
                model["can"] = json!(can);
                model["preferred"] = json!(preferred);
            }
            Ok(Json(models))
        }
        Err(KeyError::Refused) => Err(auth::end_sessions(&app, &user).await),
        Err(KeyError::Other(error)) => Err(error.into()),
    }
}
