//! SQLite storage.

use std::{path::Path, time::Duration};

use anyhow::{Context, Result};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

#[derive(Debug, Clone)]
pub struct Db {
    pool: SqlitePool,
}

impl Db {
    /// Opens the database, creating the file if needed, and brings its schema up to date.
    ///
    /// # Errors
    ///
    /// When the file cannot be opened, or its schema is not one that this version can bring up to
    /// date.
    pub async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            // Readers and the writer do not block each other.
            .journal_mode(SqliteJournalMode::Wal)
            // With WAL, only the last transactions can be lost on power failure, never the file.
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .with_context(|| format!("opening the database {}", path.display()))?;
        sqlx::migrate!()
            .run(&pool)
            .await
            .with_context(|| format!("migrating the database {}", path.display()))?;
        Ok(Self { pool })
    }

    /// Waits for running queries and writes everything into the database file.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn insert(db: &Db, username: &str, key_id: Option<&str>, key: Option<&[u8]>) -> bool {
        sqlx::query(
            "INSERT INTO users (username, key_id, key_ciphertext, created_at) VALUES (?, ?, ?, 0)",
        )
        .bind(username)
        .bind(key_id)
        .bind(key)
        .execute(&db.pool)
        .await
        .is_ok()
    }

    #[tokio::test]
    async fn keeps_data_when_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let db = Db::open(&path).await.unwrap();
        assert!(insert(&db, "ana", Some("k1"), Some(b"x")).await);
        db.close().await;
        let db = Db::open(&path).await.unwrap();
        let names: Vec<String> = sqlx::query_scalar("SELECT username FROM users")
            .fetch_all(&db.pool)
            .await
            .unwrap();
        assert_eq!(names, ["ana"]);
    }

    #[tokio::test]
    async fn connections_have_the_intended_settings() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(journal, "wal");
        for (pragma, expected) in [
            ("PRAGMA foreign_keys", 1),
            ("PRAGMA busy_timeout", 5000),
            ("PRAGMA synchronous", 1),
        ] {
            let value: i64 = sqlx::query_scalar(pragma)
                .fetch_one(&db.pool)
                .await
                .unwrap();
            assert_eq!(value, expected, "{pragma}");
        }
    }

    #[tokio::test]
    async fn a_user_is_unique_and_has_a_whole_key_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        assert!(insert(&db, "ana", None, None).await);
        assert!(!insert(&db, "ana", None, None).await);
        assert!(!insert(&db, "ben", Some("k1"), None).await);
        assert!(!insert(&db, "ben", None, Some(b"x")).await);
        assert!(insert(&db, "ben", Some("k1"), Some(b"x")).await);
    }

    #[tokio::test]
    async fn an_error_names_the_file() {
        let error = Db::open(Path::new("/nonexistent/test.sqlite"))
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("/nonexistent/test.sqlite"),
            "{error}"
        );
    }
}
