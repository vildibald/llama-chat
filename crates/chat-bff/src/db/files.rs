//! Pictures of the user, and what tools and models have made besides text. A file goes with the
//! message that it was sent with or made for.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection};

use super::{Db, now_ms, random_id};
use crate::tools::File;

/// A file without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: usize,
}

impl FileInfo {
    /// With a new id.
    #[must_use]
    pub fn of(file: &File) -> Self {
        Self {
            id: random_id(),
            name: file.name.clone(),
            mime: file.mime.clone(),
            size: file.content.len(),
        }
    }
}

/// Adds a file to a message.
pub(super) async fn insert(
    db: &mut SqliteConnection,
    message: i64,
    info: &FileInfo,
    file: &File,
    uploaded: bool,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO files (id, message_id, name, mime, created_at, uploaded, content)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&info.id)
    .bind(message)
    .bind(&file.name)
    .bind(&file.mime)
    .bind(now_ms())
    .bind(uploaded)
    .bind(&file.content)
    .execute(db)
    .await
    .context("saving a file")?;
    Ok(())
}

#[derive(FromRow)]
struct Row {
    name: String,
    mime: String,
    content: Vec<u8>,
}

impl Db {
    /// Adds a file to the last message of the user. None when the conversation is gone.
    pub(crate) async fn add_file(
        &self,
        user: i64,
        conversation: &str,
        file: &File,
    ) -> Result<Option<FileInfo>> {
        let info = FileInfo::of(file);
        let added = sqlx::query(
            "INSERT INTO files (id, message_id, name, mime, created_at, content)
             SELECT ?, max(items.id), ?, ?, ?, ? FROM items
             JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND conversation_id = ? AND item ->> 'role' = 'user'
             HAVING max(items.id) IS NOT NULL",
        )
        .bind(&info.id)
        .bind(&file.name)
        .bind(&file.mime)
        .bind(now_ms())
        .bind(&file.content)
        .bind(user)
        .bind(conversation)
        .execute(&self.pool)
        .await
        .context("saving a file")?;
        Ok((added.rows_affected() > 0).then_some(info))
    }

    /// The size of all files of a user, also those of the editor. SQLite knows it without reading them.
    pub(crate) async fn stored_bytes(&self, user: i64) -> Result<i64> {
        sqlx::query_scalar(
            "SELECT
                 (SELECT coalesce(sum(length(content)), 0) FROM conversations
                  JOIN items ON conversation_id = conversations.id
                  JOIN files ON message_id = items.id
                  WHERE user_id = ?1)
                 + (SELECT coalesce(sum(length(content)), 0) FROM pictures
                    JOIN picture_versions ON picture_id = pictures.id
                    WHERE user_id = ?1)",
        )
        .bind(user)
        .fetch_one(&self.pool)
        .await
        .context("measuring the files of a user")
    }

    /// A file from a conversation of the user.
    pub(crate) async fn file(&self, user: i64, id: &str) -> Result<Option<File>> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT name, mime, content FROM files
             JOIN items ON items.id = message_id
             JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND files.id = ?",
        )
        .bind(user)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("reading a file")?;
        Ok(row.map(|row| File {
            name: row.name,
            mime: row.mime,
            content: row.content,
        }))
    }
}
