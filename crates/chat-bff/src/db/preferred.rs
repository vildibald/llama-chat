//! The models that admins prefer for the tools for pictures and videos.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use super::Db;

/// By what they are for. Empty: none.
#[derive(Debug, Clone, Default, FromRow, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferred {
    pub make_image: String,
    pub edit_image: String,
    pub make_video: String,
}

impl Db {
    pub(crate) async fn preferred_models(&self) -> Result<Preferred> {
        sqlx::query_as("SELECT make_image, edit_image, make_video FROM preferred_models")
            .fetch_one(&self.pool)
            .await
            .context("reading the preferred models")
    }

    pub(crate) async fn set_preferred_models(&self, models: &Preferred) -> Result<()> {
        sqlx::query("UPDATE preferred_models SET make_image = ?, edit_image = ?, make_video = ?")
            .bind(&models.make_image)
            .bind(&models.edit_image)
            .bind(&models.make_video)
            .execute(&self.pool)
            .await
            .context("changing the preferred models")?;
        Ok(())
    }
}
