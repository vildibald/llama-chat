//! What tools have returned besides text. It goes with the message that it was made for.

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::FromRow;

use super::{Db, now_ms, random_id};
use crate::tools::File;

/// A file without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: usize,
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
        let id = random_id();
        let added = sqlx::query(
            "INSERT INTO files (id, message_id, name, mime, created_at, content)
             SELECT ?, max(items.id), ?, ?, ?, ? FROM items
             JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND conversation_id = ? AND item ->> 'role' = 'user'
             HAVING max(items.id) IS NOT NULL",
        )
        .bind(&id)
        .bind(&file.name)
        .bind(&file.mime)
        .bind(now_ms())
        .bind(&file.content)
        .bind(user)
        .bind(conversation)
        .execute(&self.pool)
        .await
        .context("saving a file")?;
        Ok((added.rows_affected() > 0).then(|| FileInfo {
            id,
            name: file.name.clone(),
            mime: file.mime.clone(),
            size: file.content.len(),
        }))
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
