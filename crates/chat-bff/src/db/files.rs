//! Pictures of the user, and what tools and models have made besides text. A file goes with the
//! message that it was sent with or made for.

use std::collections::HashMap;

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
    /// The length of the text, only of documents that the user has attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<usize>,
}

/// What comes with a message of the user.
#[derive(Debug, Clone)]
pub struct Upload {
    pub info: FileInfo,
    pub file: File,
    /// Only of documents.
    pub text: Option<String>,
}

impl Upload {
    #[must_use]
    pub fn new(file: File, text: Option<String>) -> Self {
        let mut info = FileInfo::of(&file);
        info.chars = text.as_ref().map(|text| text.chars().count());
        Self { info, file, text }
    }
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
            chars: None,
        }
    }
}

/// Adds a file of the user to a message.
pub(super) async fn insert_upload(
    db: &mut SqliteConnection,
    message: i64,
    upload: &Upload,
) -> Result<()> {
    let Upload { info, file, text } = upload;
    insert(db, message, info, file, true).await?;
    if let Some(text) = text {
        sqlx::query("UPDATE files SET text = ? WHERE id = ?")
            .bind(text)
            .bind(&info.id)
            .execute(db)
            .await
            .context("saving the text of a file")?;
    }
    Ok(())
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
                 (SELECT coalesce(sum(length(content) + coalesce(octet_length(text), 0)), 0)
                  FROM conversations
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

    /// The texts of all documents in a conversation, by the id of the file.
    pub(crate) async fn texts(
        &self,
        user: i64,
        conversation: &str,
    ) -> Result<HashMap<String, String>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT files.id, text FROM files
             JOIN items ON items.id = message_id
             JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND conversation_id = ? AND text IS NOT NULL",
        )
        .bind(user)
        .bind(conversation)
        .fetch_all(&self.pool)
        .await
        .context("reading the texts of files")?;
        Ok(rows.into_iter().collect())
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
