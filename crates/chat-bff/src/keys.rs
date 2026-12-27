//! The API key that each user has at llama-lb.

use anyhow::Result;

use crate::{
    auth::Failure,
    config::Secret,
    db::{User, now_ms},
    state::App,
};

/// Binds an encrypted key to its user, see [`crate::crypto::Keys::encrypt`].
fn owner(user: &User) -> String {
    format!("users/{}", user.id)
}

/// The API key of a user, if there is one that can be read.
pub fn of(app: &App, user: &User) -> Option<Secret> {
    let sealed = user.key_ciphertext.as_deref()?;
    app.keys
        .decrypt(&owner(user), sealed)
        .inspect_err(|error| tracing::warn!(username = user.username, "{error:#}"))
        .ok()
}

/// Makes sure that a user who logs in has a key which works. `token` is from llama-lb.
pub async fn provision(app: &App, token: &Secret, user_id: i64) -> Result<(), Failure> {
    let _guard = app.provisioning.lock().await;
    // Read only now: another login may have made the key while this one waited.
    let user = app.db.user(user_id).await?;
    if let Some(id) = &user.key_id {
        let known = app.llama_lb.keys(token).await?;
        if let Some(key) = known.iter().find(|key| key.id == *id) {
            if !key.enabled {
                // A new key would get around the decision of whoever disabled it.
                return Err(Failure::KeyDisabled);
            }
            let is_valid = key.expires_at.is_none_or(|end| end > now_ms());
            if is_valid && of(app, &user).is_some() {
                return Ok(());
            }
            delete(app, token, id).await;
        }
    }
    let new = app.llama_lb.create_key(token).await?;
    let saved = async {
        let sealed = app.keys.encrypt(&owner(&user), &new.key)?;
        app.db.set_key(user.id, &new.id, &sealed).await
    };
    if let Err(error) = saved.await {
        delete(app, token, &new.id).await;
        return Err(error.into());
    }
    tracing::info!(username = user.username, key = new.id, "new API key");
    Ok(())
}

/// Removes a key that nobody can use any more. The login goes on without that.
async fn delete(app: &App, token: &Secret, id: &str) {
    if let Err(error) = app.llama_lb.delete_key(token, id).await {
        tracing::warn!("the API key {id} stays in llama-lb: {error:#}");
    }
}
