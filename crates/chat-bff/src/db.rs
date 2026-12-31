//! SQLite storage.

mod announcements;
mod computers;
mod conversations;
mod files;
mod memory;
mod pictures;
mod preferred;
mod videos;

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};
use sqlx::{
    FromRow, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

pub use announcements::{Announcement, Draft};
pub use computers::{Computer, NotPaired};
pub use conversations::{Change, Conversation, Cursor, Models};
pub use files::{FileInfo, Upload};
pub use memory::{Found, Note, Saved, Scope};
pub use pictures::{Deleted, Picture, Version};
pub use preferred::Preferred;
pub use videos::{Unfinished, Video};

#[derive(Debug, Clone)]
pub struct Db {
    pool: SqlitePool,
}

/// Someone who has logged in.
#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    /// The API key at llama-lb. Both fields are set or none, see [`crate::keys`].
    pub key_id: Option<String>,
    pub key_ciphertext: Option<Vec<u8>>,
    /// As of the last login.
    pub is_admin: bool,
    /// Whether models may note something about them and find their earlier conversations.
    pub memory: bool,
}

/// Unix milliseconds.
pub(crate) fn now_ms() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// 43 characters are 256 bits, and the least that PKCE allows.
pub(crate) fn random_id() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(43)
        .map(char::from)
        .collect()
}

fn hash(session: &str) -> Vec<u8> {
    Sha256::digest(session).to_vec()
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

    /// The id of a user of llama-lb, who is added at the first login.
    pub(crate) async fn ensure_user(&self, llama_lb_id: i64, username: &str) -> Result<i64> {
        // The update changes nothing, but makes SQLite return the row.
        sqlx::query_scalar(
            "INSERT INTO users (llama_lb_id, username, created_at) VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET username = excluded.username
             RETURNING id",
        )
        .bind(llama_lb_id)
        .bind(username)
        .bind(now_ms())
        .fetch_one(&self.pool)
        .await
        .context("saving the user")
    }

    pub(crate) async fn user(&self, id: i64) -> Result<User> {
        sqlx::query_as(
            "SELECT id, username, key_id, key_ciphertext, is_admin, memory FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .context("reading a user")
    }

    pub(crate) async fn set_admin(&self, user: i64, is_admin: bool) -> Result<()> {
        sqlx::query("UPDATE users SET is_admin = ? WHERE id = ?")
            .bind(is_admin)
            .bind(user)
            .execute(&self.pool)
            .await
            .context("saving the role of a user")?;
        Ok(())
    }

    pub(crate) async fn set_key(&self, user: i64, key_id: &str, sealed: &[u8]) -> Result<()> {
        sqlx::query("UPDATE users SET key_id = ?, key_ciphertext = ? WHERE id = ?")
            .bind(key_id)
            .bind(sealed)
            .bind(user)
            .execute(&self.pool)
            .await
            .context("saving an API key")?;
        Ok(())
    }

    /// Also removes the sessions that have expired.
    pub(crate) async fn add_session(&self, id: &str, user: i64, expires_at: i64) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now_ms())
            .execute(&self.pool)
            .await
            .context("removing old sessions")?;
        sqlx::query("INSERT INTO sessions (id_sha256, user_id, expires_at) VALUES (?, ?, ?)")
            .bind(hash(id))
            .bind(user)
            .bind(expires_at)
            .execute(&self.pool)
            .await
            .context("saving a session")?;
        Ok(())
    }

    /// The user of a session that has not ended.
    pub(crate) async fn session_user(&self, id: &str) -> Result<Option<User>> {
        sqlx::query_as(
            "SELECT users.id, username, key_id, key_ciphertext, is_admin, memory
             FROM sessions JOIN users ON users.id = user_id
             WHERE id_sha256 = ? AND expires_at > ?",
        )
        .bind(hash(id))
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await
        .context("reading a session")
    }

    pub(crate) async fn end_session(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE id_sha256 = ?")
            .bind(hash(id))
            .execute(&self.pool)
            .await
            .context("ending a session")?;
        Ok(())
    }

    /// Ends all sessions of a user, unless a login has replaced the user's API key by now.
    pub(crate) async fn end_sessions(&self, user: &User) -> Result<()> {
        sqlx::query(
            "DELETE FROM sessions WHERE user_id IN
                 (SELECT id FROM users WHERE id = ? AND key_id IS ?)",
        )
        .bind(user.id)
        .bind(&user.key_id)
        .execute(&self.pool)
        .await
        .context("ending the sessions of a user")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn insert(db: &Db, username: &str, key_id: Option<&str>, key: Option<&[u8]>) -> bool {
        sqlx::query(
            "INSERT INTO users (llama_lb_id, username, key_id, key_ciphertext, created_at)
             VALUES (1, ?, ?, ?, 0)",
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
    async fn a_user_is_known_by_id_and_name() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        let ana = db.ensure_user(1, "ana").await.unwrap();
        db.set_key(ana, "k1", b"x").await.unwrap();
        assert_eq!(db.ensure_user(1, "ana").await.unwrap(), ana);
        assert_eq!(db.user(ana).await.unwrap().key_id.unwrap(), "k1");
        // Someone new with an old name, and a new database of llama-lb.
        assert_ne!(db.ensure_user(2, "ana").await.unwrap(), ana);
        assert_ne!(db.ensure_user(1, "ben").await.unwrap(), ana);
    }

    #[tokio::test]
    async fn sessions_end() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        let (ana, ben) = (
            db.ensure_user(1, "ana").await.unwrap(),
            db.ensure_user(2, "ben").await.unwrap(),
        );
        let later = now_ms() + 60_000;
        db.add_session("old", ana, now_ms()).await.unwrap();
        assert!(db.session_user("old").await.unwrap().is_none());
        for (id, user) in [("a1", ana), ("a2", ana), ("a3", ana), ("b1", ben)] {
            db.add_session(id, user, later).await.unwrap();
        }
        let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT id_sha256 FROM sessions")
            .fetch_all(&db.pool)
            .await
            .unwrap();
        assert_eq!(stored.len(), 4, "the expired one is gone");
        assert!(!stored.contains(&b"a1".to_vec()));

        let is_open = async |id: &str| db.session_user(id).await.unwrap().is_some();
        db.end_session("a1").await.unwrap();
        assert!(!is_open("a1").await && is_open("a2").await);

        // An answer to the old key must not end sessions that use the new one.
        let before = db.user(ana).await.unwrap();
        db.set_key(ana, "k2", b"x").await.unwrap();
        db.end_sessions(&before).await.unwrap();
        assert!(is_open("a2").await);
        db.end_sessions(&db.user(ana).await.unwrap()).await.unwrap();
        assert!(!is_open("a2").await && !is_open("a3").await && is_open("b1").await);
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
