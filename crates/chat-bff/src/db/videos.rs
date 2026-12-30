//! Videos that models make. Like files, they go with the message that they are made for.

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::FromRow;

use super::{Db, FileInfo, files, now_ms, random_id};
use crate::tools::File;

/// For the web page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Video {
    pub id: String,
    pub model: String,
    /// `queued`, `running`, `done` or `failed`.
    pub status: String,
    /// In percent, if the engine tells it.
    pub progress: Option<i64>,
    /// The code of an error.
    pub error: Option<String>,
    /// The reason of the engine.
    pub message: Option<String>,
    pub file: Option<FileInfo>,
}

/// A video that is not finished.
#[derive(Debug, Clone, FromRow)]
pub struct Unfinished {
    pub id: String,
    pub llama_lb_id: String,
    pub user_id: i64,
    pub created_at: i64,
}

#[derive(FromRow)]
struct Row {
    id: String,
    model: String,
    status: String,
    progress: Option<i64>,
    error: Option<String>,
    message: Option<String>,
    file_id: Option<String>,
    name: Option<String>,
    mime: Option<String>,
    size: Option<i64>,
}

impl From<Row> for Video {
    fn from(row: Row) -> Self {
        let file = row.file_id.map(|id| FileInfo {
            id,
            name: row.name.unwrap_or_default(),
            mime: row.mime.unwrap_or_default(),
            size: row.size.and_then(|n| n.try_into().ok()).unwrap_or_default(),
            chars: None,
        });
        Self {
            id: row.id,
            model: row.model,
            status: row.status,
            progress: row.progress,
            error: row.error,
            message: row.message,
            file,
        }
    }
}

impl Db {
    /// Adds a video to the last message of the user. None when the conversation is gone.
    pub(crate) async fn add_video(
        &self,
        user: i64,
        conversation: &str,
        llama_lb_id: &str,
        model: &str,
    ) -> Result<Option<Unfinished>> {
        let video = Unfinished {
            id: random_id(),
            llama_lb_id: llama_lb_id.to_owned(),
            user_id: user,
            created_at: now_ms(),
        };
        let added = sqlx::query(
            "INSERT INTO videos (id, message_id, llama_lb_id, model, status, created_at)
             SELECT ?, max(items.id), ?, ?, 'queued', ? FROM items
             JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND conversation_id = ? AND item ->> 'role' = 'user'
             HAVING max(items.id) IS NOT NULL",
        )
        .bind(&video.id)
        .bind(llama_lb_id)
        .bind(model)
        .bind(video.created_at)
        .bind(user)
        .bind(conversation)
        .execute(&self.pool)
        .await
        .context("saving a video")?;
        Ok((added.rows_affected() > 0).then_some(video))
    }

    /// A video from a conversation of the user.
    pub(crate) async fn video(&self, user: i64, id: &str) -> Result<Option<Video>> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT videos.id, videos.model, status, progress, error, message, file_id, name, mime,
                    length(content) AS size
             FROM videos
             JOIN items ON items.id = videos.message_id
             JOIN conversations ON conversations.id = conversation_id
             LEFT JOIN files ON files.id = file_id
             WHERE user_id = ? AND videos.id = ?",
        )
        .bind(user)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("reading a video")?;
        Ok(row.map(Video::from))
    }

    /// Of all users.
    pub(crate) async fn unfinished_videos(&self) -> Result<Vec<Unfinished>> {
        sqlx::query_as(
            "SELECT videos.id, llama_lb_id, user_id, videos.created_at FROM videos
             JOIN items ON items.id = message_id
             JOIN conversations ON conversations.id = conversation_id
             WHERE status IN ('queued', 'running')",
        )
        .fetch_all(&self.pool)
        .await
        .context("reading the unfinished videos")
    }

    /// False when it is cancelled or gone.
    pub(crate) async fn is_video_unfinished(&self, id: &str) -> Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM videos WHERE id = ? AND status IN ('queued', 'running'))",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .context("reading the state of a video")
    }

    pub(crate) async fn note_progress(
        &self,
        id: &str,
        status: &str,
        progress: Option<i64>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE videos SET status = ?1, progress = ?2
             WHERE id = ?3 AND status IN ('queued', 'running')
             AND (status, progress) IS NOT (?1, ?2)",
        )
        .bind(status)
        .bind(progress)
        .bind(id)
        .execute(&self.pool)
        .await
        .context("saving the progress of a video")?;
        Ok(())
    }

    /// Changes nothing when the video is finished or gone.
    pub(crate) async fn fail_video(&self, id: &str, error: &str, message: &str) -> Result<()> {
        sqlx::query(
            "UPDATE videos SET status = 'failed', error = ?, message = nullif(?, '')
             WHERE id = ? AND status IN ('queued', 'running')",
        )
        .bind(error)
        .bind(message)
        .bind(id)
        .execute(&self.pool)
        .await
        .context("saving the end of a video")?;
        Ok(())
    }

    /// Saves the file. Changes nothing when the video was cancelled or is gone.
    pub(crate) async fn finish_video(&self, id: &str, file: &File) -> Result<()> {
        let mut tx = self.pool.begin().await.context("saving a video")?;
        // First, so that the transaction begins with a write and waits for others.
        let message: Option<i64> = sqlx::query_scalar(
            "UPDATE videos SET status = 'done', progress = 100
             WHERE id = ? AND status IN ('queued', 'running') RETURNING message_id",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .context("saving a video")?;
        let Some(message) = message else {
            return Ok(());
        };
        let info = FileInfo::of(file);
        files::insert(&mut tx, message, &info, file, false).await?;
        sqlx::query("UPDATE videos SET file_id = ? WHERE id = ?")
            .bind(&info.id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .context("saving a video")?;
        tx.commit().await.context("saving a video")
    }
}
