//! What admins tell all users.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use super::{Db, now_ms};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Kind {
    Info,
    Warning,
}

/// What an admin writes.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// Markdown.
    pub text: String,
    pub kind: Kind,
    /// Unix milliseconds. Without it, the announcement is visible at once.
    pub starts_at: Option<i64>,
    /// Without it, the announcement is visible until it is deleted.
    pub ends_at: Option<i64>,
}

#[derive(Debug, FromRow, Serialize)]
pub struct Announcement {
    pub id: i64,
    pub text: String,
    pub kind: Kind,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    /// Another one after every change.
    pub updated_at: i64,
}

impl Db {
    /// Those that a user should see now, the newest first.
    pub(crate) async fn open_announcements(&self, user: i64) -> Result<Vec<Announcement>> {
        sqlx::query_as(
            "SELECT id, text, kind, starts_at, ends_at, updated_at FROM announcements
             WHERE coalesce(starts_at <= ?1, TRUE) AND coalesce(ends_at > ?1, TRUE)
                 AND id NOT IN
                     (SELECT announcement_id FROM closed_announcements WHERE user_id = ?2)
             ORDER BY id DESC",
        )
        .bind(now_ms())
        .bind(user)
        .fetch_all(&self.pool)
        .await
        .context("reading the announcements for a user")
    }

    /// All of them, the newest first.
    pub(crate) async fn announcements(&self) -> Result<Vec<Announcement>> {
        sqlx::query_as(
            "SELECT id, text, kind, starts_at, ends_at, updated_at FROM announcements
             ORDER BY id DESC",
        )
        .fetch_all(&self.pool)
        .await
        .context("reading the announcements")
    }

    pub(crate) async fn add_announcement(&self, draft: &Draft) -> Result<Announcement> {
        sqlx::query_as(
            "INSERT INTO announcements (text, kind, starts_at, ends_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             RETURNING id, text, kind, starts_at, ends_at, updated_at",
        )
        .bind(&draft.text)
        .bind(draft.kind)
        .bind(draft.starts_at)
        .bind(draft.ends_at)
        .bind(now_ms())
        .fetch_one(&self.pool)
        .await
        .context("adding an announcement")
    }

    /// Also shows it again to those who have closed it. None if it does not exist.
    pub(crate) async fn change_announcement(
        &self,
        id: i64,
        draft: &Draft,
    ) -> Result<Option<Announcement>> {
        let changed = async {
            let mut transaction = self.pool.begin().await?;
            let changed = sqlx::query_as(
                "UPDATE announcements SET text = ?1, kind = ?2, starts_at = ?3, ends_at = ?4,
                     updated_at = max(?5, updated_at + 1)
                 WHERE id = ?6
                 RETURNING id, text, kind, starts_at, ends_at, updated_at",
            )
            .bind(&draft.text)
            .bind(draft.kind)
            .bind(draft.starts_at)
            .bind(draft.ends_at)
            .bind(now_ms())
            .bind(id)
            .fetch_optional(&mut *transaction)
            .await?;
            sqlx::query("DELETE FROM closed_announcements WHERE announcement_id = ?")
                .bind(id)
                .execute(&mut *transaction)
                .await?;
            transaction.commit().await?;
            Ok::<_, sqlx::Error>(changed)
        };
        changed.await.context("changing an announcement")
    }

    /// Whether there was one.
    pub(crate) async fn delete_announcement(&self, id: i64) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM announcements WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .context("deleting an announcement")?;
        Ok(deleted.rows_affected() > 0)
    }

    /// Hides an announcement from a user, unless it was changed after the version that they saw.
    pub(crate) async fn close_announcement(
        &self,
        user: i64,
        id: i64,
        updated_at: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO closed_announcements (user_id, announcement_id)
             SELECT ?, id FROM announcements WHERE id = ? AND updated_at = ?",
        )
        .bind(user)
        .bind(id)
        .bind(updated_at)
        .execute(&self.pool)
        .await
        .context("closing an announcement")?;
        Ok(())
    }
}
