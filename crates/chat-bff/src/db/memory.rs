//! What models know from earlier conversations: notes about the user, and a search in what was said.
//! Every query names the user, so nobody reaches what belongs to someone else.

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;

use super::{Db, now_ms};

/// How many a user can have.
const MAX_NOTES: i64 = 100;
/// Of all together. Local models often have little room, and get them with every message.
const MAX_CHARS: i64 = 8000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
pub struct Note {
    pub id: i64,
    pub text: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    Note(Note),
    /// There is no such note to replace.
    Missing,
    /// The user has too many already.
    Full,
}

/// A message that fits a search, or only a conversation.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Found {
    /// The beginning of the id of the conversation. Models make mistakes in long ones.
    pub conversation: String,
    pub title: String,
    /// The day of the last message.
    pub day: String,
    /// What was said around the words.
    pub part: String,
}

/// Where a model may look: all conversations of the user but the one that it answers in, and those
/// where the user has switched off the server with this name.
#[derive(Debug, Clone, Copy)]
pub struct Scope<'a> {
    pub user: i64,
    pub current: &'a str,
    pub server: &'a str,
}

impl Db {
    pub(crate) async fn set_memory(&self, user: i64, on: bool) -> Result<()> {
        sqlx::query("UPDATE users SET memory = ? WHERE id = ?")
            .bind(on)
            .bind(user)
            .execute(&self.pool)
            .await
            .context("switching the memory of a user")?;
        Ok(())
    }

    /// The oldest first.
    pub(crate) async fn notes(&self, user: i64) -> Result<Vec<Note>> {
        sqlx::query_as("SELECT id, text, updated_at FROM notes WHERE user_id = ? ORDER BY id")
            .bind(user)
            .fetch_all(&self.pool)
            .await
            .context("reading the notes of a user")
    }

    /// Adds a note. The same one again changes nothing.
    pub(crate) async fn add_note(&self, user: i64, text: &str) -> Result<Saved> {
        let known: Option<Note> = sqlx::query_as(
            "SELECT id, text, updated_at FROM notes WHERE user_id = ? AND text = ? LIMIT 1",
        )
        .bind(user)
        .bind(text)
        .fetch_optional(&self.pool)
        .await
        .context("looking for a note")?;
        if let Some(note) = known {
            return Ok(Saved::Note(note));
        }
        let added = sqlx::query_as(
            "INSERT INTO notes (user_id, text, created_at, updated_at)
             SELECT ?1, ?2, ?3, ?3 WHERE
                 (SELECT count(*) < ?4 AND coalesce(sum(length(text)), 0) + length(?2) <= ?5
                  FROM notes WHERE user_id = ?1)
             RETURNING id, text, updated_at",
        )
        .bind(user)
        .bind(text)
        .bind(now_ms())
        .bind(MAX_NOTES)
        .bind(MAX_CHARS)
        .fetch_optional(&self.pool)
        .await
        .context("saving a note")?;
        Ok(added.map_or(Saved::Full, Saved::Note))
    }

    pub(crate) async fn replace_note(&self, user: i64, id: i64, text: &str) -> Result<Saved> {
        let replaced = sqlx::query_as(
            "UPDATE notes SET text = ?3, updated_at = ?4 WHERE user_id = ?1 AND id = ?2 AND
                 (SELECT coalesce(sum(length(text)), 0) + length(?3) <= ?5
                  FROM notes WHERE user_id = ?1 AND id <> ?2)
             RETURNING id, text, updated_at",
        )
        .bind(user)
        .bind(id)
        .bind(text)
        .bind(now_ms())
        .bind(MAX_CHARS)
        .fetch_optional(&self.pool)
        .await
        .context("changing a note")?;
        if let Some(note) = replaced {
            return Ok(Saved::Note(note));
        }
        let is_known = self.notes(user).await?.iter().any(|note| note.id == id);
        Ok(if is_known {
            Saved::Full
        } else {
            Saved::Missing
        })
    }

    /// Whether there was such a note.
    pub(crate) async fn delete_note(&self, user: i64, id: i64) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM notes WHERE user_id = ? AND id = ?")
            .bind(user)
            .bind(id)
            .execute(&self.pool)
            .await
            .context("deleting a note")?;
        Ok(deleted.rows_affected() > 0)
    }

    pub(crate) async fn delete_notes(&self, user: i64) -> Result<()> {
        sqlx::query("DELETE FROM notes WHERE user_id = ?")
            .bind(user)
            .execute(&self.pool)
            .await
            .context("deleting the notes of a user")?;
        Ok(())
    }

    /// The messages that fit best. `query` is in the language of FTS5.
    pub(crate) async fn search(&self, scope: Scope<'_>, query: &str) -> Result<Vec<Found>> {
        sqlx::query_as(
            "SELECT substr(conversations.id, 1, 8) AS conversation, title,
                 date(updated_at / 1000, 'unixepoch') AS day,
                 snippet(said, 0, '', '', ' … ', 40) AS part
             FROM said
             JOIN items ON items.id = said.rowid
             JOIN conversations ON conversations.id = conversation_id
             WHERE said MATCH ? AND user_id = ? AND conversations.id <> ?
                 AND NOT EXISTS (SELECT 1 FROM json_each(tools_off) WHERE value = ?)
             ORDER BY said.rank LIMIT 100",
        )
        .bind(query)
        .bind(scope.user)
        .bind(scope.current)
        .bind(scope.server)
        .fetch_all(&self.pool)
        .await
        .context("searching in conversations")
    }

    /// The most recently active conversations.
    pub(crate) async fn latest(&self, scope: Scope<'_>, limit: u32) -> Result<Vec<Found>> {
        sqlx::query_as(
            "SELECT substr(id, 1, 8) AS conversation, title,
                 date(updated_at / 1000, 'unixepoch') AS day, '' AS part
             FROM conversations
             WHERE user_id = ? AND id <> ?
                 AND NOT EXISTS (SELECT 1 FROM json_each(tools_off) WHERE value = ?)
             ORDER BY updated_at DESC, id DESC LIMIT ?",
        )
        .bind(scope.user)
        .bind(scope.current)
        .bind(scope.server)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .context("reading the latest conversations")
    }

    /// A conversation by the beginning of its id, with everything in it.
    pub(crate) async fn recall(
        &self,
        scope: Scope<'_>,
        start: &str,
    ) -> Result<Option<(Found, Vec<Value>)>> {
        let found: Option<(String, String, String)> = sqlx::query_as(
            "SELECT id, title, date(updated_at / 1000, 'unixepoch') FROM conversations
             WHERE user_id = ? AND substr(id, 1, 8) = ? AND id <> ?
                 AND NOT EXISTS (SELECT 1 FROM json_each(tools_off) WHERE value = ?)
             LIMIT 1",
        )
        .bind(scope.user)
        .bind(start)
        .bind(scope.current)
        .bind(scope.server)
        .fetch_optional(&self.pool)
        .await
        .context("looking for a conversation")?;
        let Some((id, title, day)) = found else {
            return Ok(None);
        };
        let items = self.items(scope.user, &id).await?;
        let found = Found {
            conversation: start.to_owned(),
            title,
            day,
            part: String::new(),
        };
        Ok(Some((found, items)))
    }

    /// The day of now, like those of conversations.
    pub(crate) async fn today(&self) -> Result<String> {
        sqlx::query_scalar("SELECT date('now')")
            .fetch_one(&self.pool)
            .await
            .context("reading the date")
    }

    pub(crate) async fn day_ago(&self, days: u32) -> Result<String> {
        sqlx::query_scalar("SELECT date('now', ?)")
            .bind(format!("-{days} days"))
            .fetch_one(&self.pool)
            .await
            .context("reading an earlier date")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::{SqlitePool, migrate::Migrate as _};
    use tempfile::TempDir;

    use super::*;

    const SERVER: &str = "memory";

    async fn open() -> (Db, i64, i64, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        let ana = db.ensure_user(1, "ana").await.unwrap();
        let ben = db.ensure_user(2, "ben").await.unwrap();
        (db, ana, ben, dir)
    }

    fn message(text: &str) -> Value {
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]})
    }

    async fn talk(db: &Db, user: i64, title: &str, items: &[Value]) -> String {
        let added = db.add_conversation(user, title, "m".into(), &[], &[]);
        let id = added.await.unwrap().id;
        assert!(db.append_items(user, &id, items).await.unwrap());
        id
    }

    async fn titles(db: &Db, user: i64, query: &str) -> Vec<String> {
        let scope = Scope {
            user,
            current: "",
            server: SERVER,
        };
        let found = db.search(scope, query).await.unwrap();
        found.into_iter().map(|found| found.title).collect()
    }

    /// The index fits what is stored.
    async fn check(db: &Db) {
        sqlx::query("INSERT INTO said (said, rank) VALUES ('integrity-check', 1)")
            .execute(&db.pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn notes_belong_to_one_user() {
        let (db, ana, ben, _dir) = open().await;
        let Saved::Note(note) = db.add_note(ana, "Likes tea").await.unwrap() else {
            panic!("not saved");
        };
        let again = db.add_note(ana, "Likes tea").await.unwrap();
        assert_eq!(again, Saved::Note(note.clone()));
        assert_eq!(db.notes(ben).await.unwrap(), []);
        let taken = db.replace_note(ben, note.id, "Likes rum").await.unwrap();
        assert_eq!(taken, Saved::Missing);
        assert!(!db.delete_note(ben, note.id).await.unwrap());
        db.delete_notes(ben).await.unwrap();
        assert_eq!(db.notes(ana).await.unwrap(), std::slice::from_ref(&note));

        let changed = db.replace_note(ana, note.id, "Likes coffee").await;
        assert!(matches!(changed.unwrap(), Saved::Note(new) if new.id == note.id));
        assert!(db.delete_note(ana, note.id).await.unwrap());
        let Saved::Note(next) = db.add_note(ana, "Likes tea").await.unwrap() else {
            panic!("not saved");
        };
        assert!(next.id > note.id, "a number is never used again");
    }

    #[tokio::test]
    async fn notes_have_limits() {
        let (db, ana, ben, _dir) = open().await;
        for i in 0..MAX_NOTES {
            let saved = db.add_note(ana, &format!("note {i}")).await.unwrap();
            assert!(matches!(saved, Saved::Note(_)));
        }
        assert_eq!(db.add_note(ana, "more").await.unwrap(), Saved::Full);
        let first = db.notes(ana).await.unwrap()[0].id;
        let changed = db.replace_note(ana, first, "other").await.unwrap();
        assert!(matches!(changed, Saved::Note(_)));

        let half = "č".repeat(usize::try_from(MAX_CHARS / 2).unwrap());
        db.add_note(ben, &half).await.unwrap();
        let Saved::Note(second) = db.add_note(ben, &half.replacen('č', "x", 1)).await.unwrap()
        else {
            panic!("characters count, not bytes");
        };
        assert_eq!(db.add_note(ben, "x").await.unwrap(), Saved::Full);
        let longer = half.clone() + "x";
        let changed = db.replace_note(ben, second.id, &longer).await.unwrap();
        assert_eq!(changed, Saved::Full);
    }

    #[tokio::test]
    async fn finds_what_was_said() {
        let (db, ana, ben, _dir) = open().await;
        let hose = [
            message("Akú záhradnú hadicu mám kúpiť?"),
            json!({"type": "reasoning", "content": [{"type": "reasoning_text", "text": "secret"}]}),
            json!({"type": "function_call_output", "call_id": "1", "output": "secret"}),
            json!({"type": "message", "role": "assistant", "content": [
                {"type": "output_text", "text": "The green one."},
                {"type": "output_text", "text": "It is 20 m long."}]}),
        ];
        let garden = talk(&db, ana, "garden", &hose).await;
        talk(&db, ana, "tea", &[message("Which tea?"), message("Green")]).await;
        talk(&db, ben, "of ben", &[message("hadica")]).await;
        // What an engine may send, too.
        let odd = json!({"type": "message", "role": "assistant", "content": "plain"});
        talk(&db, ana, "odd", &[odd, json!({"type": "message"})]).await;

        assert_eq!(titles(&db, ana, "\"ZAHRADN\"*").await, ["garden"]);
        assert_eq!(titles(&db, ana, "\"hadic\"*").await, ["garden"]);
        assert_eq!(titles(&db, ana, "\"20\"").await, ["garden"]);
        assert_eq!(titles(&db, ana, "\"green\"").await.len(), 2);
        assert_eq!(titles(&db, ana, "\"secret\"").await, [""; 0]);
        let scope = Scope {
            user: ana,
            current: "",
            server: SERVER,
        };
        let found = db.search(scope, "\"hadic\"*").await.unwrap().remove(0);
        assert_eq!(found.part, "Akú záhradnú hadicu mám kúpiť?");
        assert_eq!(found.day, db.today().await.unwrap());
        let (title, items) = db.recall(scope, &garden[..8]).await.unwrap().unwrap();
        assert_eq!((title.title.as_str(), items.len()), ("garden", 4));
        let other = Scope { user: ben, ..scope };
        assert!(db.recall(other, &garden[..8]).await.unwrap().is_none());
        assert_eq!(db.latest(other, 8).await.unwrap().len(), 1);

        // Not the one that is open, and none where it is switched off.
        let here = Scope {
            current: &garden,
            ..scope
        };
        assert_eq!(db.search(here, "\"hadic\"*").await.unwrap(), []);
        assert!(db.recall(here, &garden[..8]).await.unwrap().is_none());
        assert_eq!(db.latest(here, 8).await.unwrap().len(), 2);
        let off = super::super::Change {
            tools_off: Some(&[SERVER.to_owned()]),
            ..Default::default()
        };
        db.change_conversation(ana, &garden, off).await.unwrap();
        assert_eq!(titles(&db, ana, "\"hadic\"*").await, [""; 0]);
        assert!(db.recall(scope, &garden[..8]).await.unwrap().is_none());
        assert_eq!(db.latest(scope, 8).await.unwrap().len(), 2);
        check(&db).await;
    }

    #[tokio::test]
    async fn what_is_deleted_is_not_found() {
        let (db, ana, _, _dir) = open().await;
        let answer = json!({"type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "Mercury"}]});
        let id = talk(&db, ana, "planets", &[message("Which planet?"), answer]).await;
        assert_eq!(titles(&db, ana, "\"mercury\"").await, ["planets"]);
        db.remove_last_answer(ana, &id).await.unwrap();
        assert_eq!(titles(&db, ana, "\"mercury\"").await, [""; 0]);
        assert_eq!(titles(&db, ana, "\"planet\"").await, ["planets"]);
        check(&db).await;
        db.delete_conversation(ana, &id).await.unwrap();
        assert_eq!(titles(&db, ana, "\"planet\"").await, [""; 0]);
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM said_docsize")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(left, 0);
        check(&db).await;
    }

    #[tokio::test]
    async fn conversations_from_before_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let url = format!("sqlite://{}?mode=rwc", path.display());
        let pool = SqlitePool::connect(&url).await.unwrap();
        let migrator = sqlx::migrate!();
        let mut connection = pool.acquire().await.unwrap();
        connection
            .ensure_migrations_table(&migrator.table_name)
            .await
            .unwrap();
        for migration in migrator.iter().filter(|migration| migration.version < 13) {
            connection
                .apply(&migrator.table_name, migration)
                .await
                .unwrap();
        }
        let item = message("An old story").to_string();
        for insert in [
            "INSERT INTO users (id, llama_lb_id, username, created_at) VALUES (1, 1, 'ana', 0)",
            "INSERT INTO conversations (id, user_id, title, model, created_at, updated_at)
             VALUES ('abcdefghij', 1, 'old', 'm', 0, 0)",
        ] {
            sqlx::query(insert).execute(&mut *connection).await.unwrap();
        }
        sqlx::query("INSERT INTO items (conversation_id, item, created_at) VALUES (?, ?, 0)")
            .bind("abcdefghij")
            .bind(item)
            .execute(&mut *connection)
            .await
            .unwrap();
        drop(connection);
        pool.close().await;

        let db = Db::open(&path).await.unwrap();
        assert_eq!(titles(&db, 1, "\"story\"").await, ["old"]);
        assert!(db.user(1).await.unwrap().memory);
        check(&db).await;
    }
}
