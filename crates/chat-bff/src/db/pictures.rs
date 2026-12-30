//! The pictures of the editor and their versions.

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::FromRow;

use super::{Db, now_ms, random_id};

#[derive(Debug, FromRow, Serialize)]
pub struct Picture {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
}

/// A version without its content.
#[derive(Debug, FromRow, Serialize)]
pub struct Version {
    pub id: i64,
    pub created_at: i64,
    pub size: i64,
}

/// What became of a version that a user wanted to delete.
#[derive(Debug, PartialEq, Eq)]
pub enum Deleted {
    Yes,
    /// The original has to stay.
    IsFirst,
    NotFound,
}

impl Db {
    /// All of a user, the last changed first.
    pub(crate) async fn pictures(&self, user: i64) -> Result<Vec<Picture>> {
        sqlx::query_as(
            "SELECT id, name, updated_at FROM pictures WHERE user_id = ?
             ORDER BY updated_at DESC, rowid DESC",
        )
        .bind(user)
        .fetch_all(&self.pool)
        .await
        .context("reading the pictures of a user")
    }

    pub(crate) async fn picture(&self, user: i64, id: &str) -> Result<Option<Picture>> {
        sqlx::query_as("SELECT id, name, updated_at FROM pictures WHERE user_id = ? AND id = ?")
            .bind(user)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .context("reading a picture")
    }

    /// Saves a new picture with its first version.
    pub(crate) async fn add_picture(
        &self,
        user: i64,
        name: &str,
        content: &[u8],
    ) -> Result<Picture> {
        let (id, now) = (random_id(), now_ms());
        let added = async {
            let mut transaction = self.pool.begin().await?;
            let picture = sqlx::query_as(
                "INSERT INTO pictures (id, user_id, name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4) RETURNING id, name, updated_at",
            )
            .bind(&id)
            .bind(user)
            .bind(name)
            .bind(now)
            .fetch_one(&mut *transaction)
            .await?;
            sqlx::query(
                "INSERT INTO picture_versions (picture_id, created_at, content)
                 VALUES (?, ?, ?)",
            )
            .bind(&id)
            .bind(now)
            .bind(content)
            .execute(&mut *transaction)
            .await?;
            transaction.commit().await?;
            Ok::<_, sqlx::Error>(picture)
        };
        added.await.context("saving a picture")
    }

    /// None if it does not exist.
    pub(crate) async fn rename_picture(
        &self,
        user: i64,
        id: &str,
        name: &str,
    ) -> Result<Option<Picture>> {
        sqlx::query_as(
            "UPDATE pictures SET name = ? WHERE user_id = ? AND id = ?
             RETURNING id, name, updated_at",
        )
        .bind(name)
        .bind(user)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("renaming a picture")
    }

    /// Renames a picture, but only if it still has the name from before.
    pub(crate) async fn replace_name(
        &self,
        user: i64,
        id: &str,
        before: &str,
        name: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE pictures SET name = ? WHERE user_id = ? AND id = ? AND name = ?")
            .bind(name)
            .bind(user)
            .bind(id)
            .bind(before)
            .execute(&self.pool)
            .await
            .context("naming a picture")?;
        Ok(())
    }

    /// Whether there was one.
    pub(crate) async fn delete_picture(&self, user: i64, id: &str) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM pictures WHERE user_id = ? AND id = ?")
            .bind(user)
            .bind(id)
            .execute(&self.pool)
            .await
            .context("deleting a picture")?;
        Ok(deleted.rows_affected() > 0)
    }

    /// The oldest first.
    pub(crate) async fn versions(&self, user: i64, picture: &str) -> Result<Vec<Version>> {
        sqlx::query_as(
            "SELECT picture_versions.id, picture_versions.created_at, length(content) AS size
             FROM picture_versions JOIN pictures ON pictures.id = picture_id
             WHERE user_id = ? AND picture_id = ? ORDER BY picture_versions.id",
        )
        .bind(user)
        .bind(picture)
        .fetch_all(&self.pool)
        .await
        .context("reading the versions of a picture")
    }

    /// None if the picture does not exist.
    pub(crate) async fn add_version(
        &self,
        user: i64,
        picture: &str,
        content: &[u8],
    ) -> Result<Option<Version>> {
        let now = now_ms();
        let added = async {
            let mut transaction = self.pool.begin().await?;
            let changed =
                sqlx::query("UPDATE pictures SET updated_at = ? WHERE user_id = ? AND id = ?")
                    .bind(now)
                    .bind(user)
                    .bind(picture)
                    .execute(&mut *transaction)
                    .await?;
            if changed.rows_affected() == 0 {
                return Ok(None);
            }
            let version = sqlx::query_as(
                "INSERT INTO picture_versions (picture_id, created_at, content)
                 VALUES (?, ?, ?) RETURNING id, created_at, length(content) AS size",
            )
            .bind(picture)
            .bind(now)
            .bind(content)
            .fetch_one(&mut *transaction)
            .await?;
            transaction.commit().await?;
            Ok::<_, sqlx::Error>(Some(version))
        };
        added.await.context("saving a version of a picture")
    }

    /// The content of a version.
    pub(crate) async fn version(
        &self,
        user: i64,
        picture: &str,
        version: i64,
    ) -> Result<Option<Vec<u8>>> {
        sqlx::query_scalar(
            "SELECT content FROM picture_versions JOIN pictures ON pictures.id = picture_id
             WHERE user_id = ? AND picture_id = ? AND picture_versions.id = ?",
        )
        .bind(user)
        .bind(picture)
        .bind(version)
        .fetch_optional(&self.pool)
        .await
        .context("reading a version of a picture")
    }

    pub(crate) async fn delete_version(
        &self,
        user: i64,
        picture: &str,
        version: i64,
    ) -> Result<Deleted> {
        let versions = self.versions(user, picture).await?;
        match versions.iter().position(|known| known.id == version) {
            None => return Ok(Deleted::NotFound),
            // It stays the first one, because new ones get higher ids.
            Some(0) => return Ok(Deleted::IsFirst),
            Some(_) => {}
        }
        sqlx::query("DELETE FROM picture_versions WHERE id = ?")
            .bind(version)
            .execute(&self.pool)
            .await
            .context("deleting a version of a picture")?;
        Ok(Deleted::Yes)
    }
}
