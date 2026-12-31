//! `/api/admin/preferred-models`: which models the tools for pictures and videos usually take, see
//! docs/media.md.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{State, rejection::JsonRejection},
    middleware,
    routing::get,
};

use crate::{
    auth::{self, Failure, Session},
    db::Preferred,
    media::Ability,
    state::App,
};

const MAX_NAME_BYTES: usize = 200;

impl Preferred {
    /// The one for this work. Users may not have it, and it may not be able to do it.
    pub(crate) fn of(&self, ability: Ability) -> Option<&str> {
        let name = match ability {
            Ability::MakeImage => &self.make_image,
            Ability::EditImage => &self.edit_image,
            Ability::MakeVideo => &self.make_video,
            _ => return None,
        };
        (!name.is_empty()).then_some(name)
    }
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/admin/preferred-models", get(read).put(change))
        .route_layer(middleware::from_fn(auth::require_admin))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn read(State(app): State<Arc<App>>) -> Result<Json<Preferred>, Failure> {
    Ok(Json(app.db.preferred_models().await?))
}

/// Takes any name, because a model can be away for a while.
async fn change(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    body: Result<Json<Preferred>, JsonRejection>,
) -> Result<Json<Preferred>, Failure> {
    let Json(models) = body.map_err(|_| Failure::BadRequest)?;
    let names = [&models.make_image, &models.edit_image, &models.make_video];
    if names.iter().any(|name| name.len() > MAX_NAME_BYTES) {
        return Err(Failure::BadRequest);
    }
    app.db.set_preferred_models(&models).await?;
    tracing::info!(
        username = user.username,
        ?models,
        "preferred models changed"
    );
    Ok(Json(models))
}

#[cfg(test)]
mod tests {
    use reqwest::{Client, Method};
    use serde_json::{Value, json};

    use super::*;
    use crate::{db::now_ms, testing};

    #[tokio::test]
    async fn only_admins_change_them() {
        let app = testing::app(|_| {}).await;
        for (id, name) in [(1, "ana"), (2, "ben")] {
            let db = &app.app.db;
            let user = db.ensure_user(id, name).await.unwrap();
            db.set_admin(user, name == "ana").await.unwrap();
            db.add_session(name, user, now_ms() + 60_000).await.unwrap();
        }
        let url = testing::start(&app).await + "/api/admin/preferred-models";
        let http = Client::new();
        let ask = async |who: &str, method: Method, body: &Value| {
            let request = http.request(method, &url).json(body);
            let request = request
                .header("cookie", format!("llama_chat_session={who}"))
                .header("x-requested-with", "llama-chat");
            let response = request.send().await.unwrap();
            let status = response.status().as_u16();
            (status, response.json::<Value>().await.unwrap())
        };
        let none = json!({"make_image": "", "edit_image": "", "make_video": ""});
        let some = json!({"make_image": "painter", "edit_image": "", "make_video": "filmer"});
        assert_eq!(ask("ana", Method::GET, &none).await, (200, none.clone()));
        for method in [Method::GET, Method::PUT] {
            let refused = (403, json!({"error": "not-admin"}));
            assert_eq!(ask("ben", method.clone(), &some).await, refused);
            assert_eq!(ask("nobody", method, &some).await.0, 401);
        }
        assert_eq!(ask("ana", Method::PUT, &some).await, (200, some.clone()));
        let long = "x".repeat(MAX_NAME_BYTES + 1);
        for wrong in [
            json!({"make_image": "painter"}),
            json!({"make_image": long, "edit_image": "", "make_video": ""}),
            json!({"make_image": "", "edit_image": "", "make_video": "", "typo": ""}),
        ] {
            let refused = (400, json!({"error": "bad-request"}));
            assert_eq!(ask("ana", Method::PUT, &wrong).await, refused);
        }
        assert_eq!(ask("ana", Method::GET, &none).await, (200, some));
    }
}
