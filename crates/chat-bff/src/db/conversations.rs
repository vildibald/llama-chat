//! Conversations and what was said in them. Every query names the user, so nobody reaches the
//! conversations of someone else.

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, types::Json};

use super::{Db, Upload, files, now_ms, random_id};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
pub struct Conversation {
    pub id: String,
    /// Empty until the user or the first message sets one.
    pub title: String,
    pub model: String,
    /// How much it should think. Empty: the default of the model.
    pub effort: String,
    /// The one that the tools for pictures should use. Empty: the chat model chooses.
    pub image_model: String,
    /// The same for videos.
    pub video_model: String,
    /// The names of the servers and tools that the user has switched off.
    #[sqlx(json)]
    pub tools_off: Vec<String>,
    /// The names of the skills that the user wants in every answer.
    #[sqlx(json)]
    pub skills: Vec<String>,
    pub created_at: i64,
    /// Unix milliseconds of the last message.
    pub updated_at: i64,
}

/// Those of a conversation, by what they are for, and the effort of the one for the chat.
#[derive(Debug, Clone, Copy, Default)]
pub struct Models<'a> {
    pub chat: &'a str,
    pub effort: &'a str,
    pub image: &'a str,
    pub video: &'a str,
}

/// Only one for the chat.
impl<'a> From<&'a str> for Models<'a> {
    fn from(chat: &'a str) -> Self {
        Self {
            chat,
            ..Self::default()
        }
    }
}

impl Conversation {
    pub(crate) fn models(&self) -> Models<'_> {
        Models {
            chat: &self.model,
            effort: &self.effort,
            image: &self.image_model,
            video: &self.video_model,
        }
    }
}

/// What is new in a conversation. None: as before.
#[derive(Debug, Default)]
pub struct Change<'a> {
    pub title: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub image_model: Option<&'a str>,
    pub video_model: Option<&'a str>,
    pub tools_off: Option<&'a [String]>,
    pub skills: Option<&'a [String]>,
}

/// The place in the list after which a page begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub updated_at: i64,
    pub id: String,
}

impl Db {
    pub(crate) async fn add_conversation(
        &self,
        user: i64,
        title: &str,
        models: Models<'_>,
        tools_off: &[String],
        skills: &[String],
    ) -> Result<Conversation> {
        sqlx::query_as(
            "INSERT INTO conversations (id, user_id, title, model, effort, image_model, video_model, tools_off, skills,
             created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
             RETURNING id, title, model, effort, image_model, video_model, tools_off, skills, created_at,
                 updated_at",
        )
        .bind(random_id())
        .bind(user)
        .bind(title)
        .bind(models.chat)
        .bind(models.effort)
        .bind(models.image)
        .bind(models.video)
        .bind(Json(tools_off))
        .bind(Json(skills))
        .bind(now_ms())
        .fetch_one(&self.pool)
        .await
        .context("saving a conversation")
    }

    /// The conversations of a user, the most recently active first.
    pub(crate) async fn conversations(
        &self,
        user: i64,
        after: Option<&Cursor>,
        limit: u32,
    ) -> Result<Vec<Conversation>> {
        let first = Cursor {
            updated_at: i64::MAX,
            id: String::new(),
        };
        let after = after.unwrap_or(&first);
        sqlx::query_as(
            "SELECT id, title, model, effort, image_model, video_model, tools_off, skills, created_at, updated_at
             FROM conversations
             WHERE user_id = ? AND (updated_at, id) < (?, ?)
             ORDER BY updated_at DESC, id DESC LIMIT ?",
        )
        .bind(user)
        .bind(after.updated_at)
        .bind(&after.id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .context("reading conversations")
    }

    pub(crate) async fn conversation(&self, user: i64, id: &str) -> Result<Option<Conversation>> {
        sqlx::query_as(
            "SELECT id, title, model, effort, image_model, video_model, tools_off, skills, created_at, updated_at
             FROM conversations
             WHERE user_id = ? AND id = ?",
        )
        .bind(user)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("reading a conversation")
    }

    /// Everything that was said, in order.
    pub(crate) async fn items(&self, user: i64, id: &str) -> Result<Vec<Value>> {
        let items: Vec<String> = sqlx::query_scalar(
            "SELECT item FROM items JOIN conversations ON conversations.id = conversation_id
             WHERE user_id = ? AND conversation_id = ? ORDER BY items.id",
        )
        .bind(user)
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .context("reading the items of a conversation")?;
        let items = items.iter().map(|item| serde_json::from_str(item));
        items
            .collect::<Result<_, _>>()
            .context("an item of the conversation is not valid JSON")
    }

    /// Changes what is given. None when there is no such conversation.
    pub(crate) async fn change_conversation(
        &self,
        user: i64,
        id: &str,
        change: Change<'_>,
    ) -> Result<Option<Conversation>> {
        sqlx::query_as(
            "UPDATE conversations SET title = coalesce(?, title), model = coalesce(?, model),
             effort = coalesce(?, effort),
             image_model = coalesce(?, image_model), video_model = coalesce(?, video_model),
             tools_off = coalesce(?, tools_off), skills = coalesce(?, skills)
             WHERE user_id = ? AND id = ?
             RETURNING id, title, model, effort, image_model, video_model, tools_off, skills, created_at,
                 updated_at",
        )
        .bind(change.title)
        .bind(change.model)
        .bind(change.effort)
        .bind(change.image_model)
        .bind(change.video_model)
        .bind(change.tools_off.map(Json))
        .bind(change.skills.map(Json))
        .bind(user)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("changing a conversation")
    }

    /// Sets the title of a conversation, but only if it still has the one from before.
    pub(crate) async fn replace_title(
        &self,
        user: i64,
        id: &str,
        before: &str,
        title: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE conversations SET title = ? WHERE user_id = ? AND id = ? AND title = ?",
        )
        .bind(title)
        .bind(user)
        .bind(id)
        .bind(before)
        .execute(&self.pool)
        .await
        .context("saving the title of a conversation")?;
        Ok(())
    }

    /// Removes everything after the last message of the user, also what was made for it.
    pub(crate) async fn remove_last_answer(&self, user: i64, id: &str) -> Result<()> {
        let mut tx = self.pool.begin().await.context("removing an answer")?;
        for made in [
            "DELETE FROM videos WHERE",
            "DELETE FROM files WHERE NOT uploaded AND",
        ] {
            let delete = format!(
                "{made} message_id =
                     (SELECT max(items.id) FROM items
                      JOIN conversations ON conversations.id = conversation_id
                      WHERE user_id = ? AND conversation_id = ? AND item ->> 'role' = 'user')"
            );
            sqlx::query(AssertSqlSafe(delete))
                .bind(user)
                .bind(id)
                .execute(&mut *tx)
                .await
                .context("removing the files of an answer")?;
        }
        sqlx::query(
            "DELETE FROM items
             WHERE conversation_id = (SELECT id FROM conversations WHERE user_id = ?1 AND id = ?2)
             AND id > (SELECT max(id) FROM items
                       WHERE conversation_id = ?2 AND item ->> 'role' = 'user')",
        )
        .bind(user)
        .bind(id)
        .execute(&mut *tx)
        .await
        .context("removing an answer")?;
        tx.commit().await.context("removing an answer")
    }

    /// Whether there was such a conversation. Its items go with it.
    pub(crate) async fn delete_conversation(&self, user: i64, id: &str) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM conversations WHERE user_id = ? AND id = ?")
            .bind(user)
            .bind(id)
            .execute(&self.pool)
            .await
            .context("deleting a conversation")?;
        Ok(deleted.rows_affected() > 0)
    }

    /// Adds items at the end, all or none. False when the conversation is gone, for example because
    /// the user deleted it during an answer.
    pub(crate) async fn append_items(&self, user: i64, id: &str, items: &[Value]) -> Result<bool> {
        self.append(user, id, items, &[]).await
    }

    /// Adds a message of the user with the files that came with it. False as above.
    pub(crate) async fn add_message(
        &self,
        user: i64,
        id: &str,
        item: &Value,
        files: &[Upload],
    ) -> Result<bool> {
        self.append(user, id, std::slice::from_ref(item), files)
            .await
    }

    /// The files belong to the last item.
    async fn append(&self, user: i64, id: &str, items: &[Value], files: &[Upload]) -> Result<bool> {
        let now = now_ms();
        let mut tx = self.pool.begin().await.context("saving items")?;
        // First, so that the transaction begins with a write and waits for others.
        let touched =
            sqlx::query("UPDATE conversations SET updated_at = ? WHERE user_id = ? AND id = ?")
                .bind(now)
                .bind(user)
                .bind(id)
                .execute(&mut *tx)
                .await
                .context("saving items")?;
        if touched.rows_affected() == 0 {
            return Ok(false);
        }
        let mut last = 0;
        for item in items {
            let added = sqlx::query(
                "INSERT INTO items (conversation_id, item, created_at) VALUES (?, ?, ?)",
            )
            .bind(id)
            .bind(item.to_string())
            .bind(now)
            .execute(&mut *tx)
            .await
            .context("saving an item")?;
            last = added.last_insert_rowid();
        }
        for upload in files {
            files::insert_upload(&mut tx, last, upload).await?;
        }
        tx.commit().await.context("saving items")?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use sqlx::SqlitePool;
    use tempfile::TempDir;

    use super::*;

    async fn open() -> (Db, i64, i64, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
        let ana = db.ensure_user(1, "ana").await.unwrap();
        let ben = db.ensure_user(2, "ben").await.unwrap();
        (db, ana, ben, dir)
    }

    #[tokio::test]
    async fn items_keep_their_order_and_go_with_the_conversation() {
        let (db, ana, ben, _dir) = open().await;
        let chat = db
            .add_conversation(ana, "", "m".into(), &[], &[])
            .await
            .unwrap();
        let other = db
            .add_conversation(ana, "", "m".into(), &[], &[])
            .await
            .unwrap();
        let item = |n: i32| json!({"type": "message", "role": "user", "content": n});
        assert!(
            db.append_items(ana, &chat.id, &[item(1), item(2)])
                .await
                .unwrap()
        );
        assert!(db.append_items(ana, &other.id, &[item(9)]).await.unwrap());
        assert!(db.append_items(ana, &chat.id, &[item(3)]).await.unwrap());
        assert!(!db.append_items(ben, &chat.id, &[item(4)]).await.unwrap());
        let items = db.items(ana, &chat.id).await.unwrap();
        assert_eq!(items, [item(1), item(2), item(3)]);
        assert_eq!(db.items(ben, &chat.id).await.unwrap(), Vec::<Value>::new());

        assert!(db.delete_conversation(ana, &chat.id).await.unwrap());
        assert!(!db.append_items(ana, &chat.id, &[item(4)]).await.unwrap());
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(left, 1, "only that of the other conversation");
    }

    #[tokio::test]
    async fn only_the_last_answer_is_removed() {
        let (db, ana, ben, _dir) = open().await;
        let chat = db
            .add_conversation(ana, "", "m".into(), &[], &[])
            .await
            .unwrap();
        let other = db
            .add_conversation(ana, "", "m".into(), &[], &[])
            .await
            .unwrap();
        let says = |role: &str| json!({"type": "message", "role": role, "content": "user"});
        let call = json!({"type": "function_call", "name": "user"});
        let turn = [says("user"), call, says("assistant")];
        for id in [&chat.id, &other.id] {
            db.append_items(ana, id, &turn).await.unwrap();
            db.append_items(ana, id, &turn).await.unwrap();
        }
        db.remove_last_answer(ben, &chat.id).await.unwrap();
        assert_eq!(db.items(ana, &chat.id).await.unwrap().len(), 6);
        for _ in 0..2 {
            db.remove_last_answer(ana, &chat.id).await.unwrap();
            let left = db.items(ana, &chat.id).await.unwrap();
            assert_eq!(left, [&turn[..], &turn[..1]].concat());
        }
        assert_eq!(db.items(ana, &other.id).await.unwrap().len(), 6);
    }

    #[tokio::test]
    async fn pages_have_no_gaps_and_no_repeats() {
        let (db, ana, ben, _dir) = open().await;
        for updated_at in [5, 1, 3, 3, 3, 3, 9] {
            let chat = db
                .add_conversation(ana, "", "m".into(), &[], &[])
                .await
                .unwrap();
            sqlx::query("UPDATE conversations SET updated_at = ? WHERE id = ?")
                .bind(updated_at)
                .bind(chat.id)
                .execute(&db.pool)
                .await
                .unwrap();
        }
        db.add_conversation(ben, "", "m".into(), &[], &[])
            .await
            .unwrap();
        let all = db.conversations(ana, None, 100).await.unwrap();
        let times: Vec<_> = all.iter().map(|chat| chat.updated_at).collect();
        assert_eq!(times, [9, 5, 3, 3, 3, 3, 1]);

        let (mut paged, mut after) = (Vec::new(), None);
        loop {
            let page = db.conversations(ana, after.as_ref(), 2).await.unwrap();
            let Some(last) = page.last() else { break };
            after = Some(Cursor {
                updated_at: last.updated_at,
                id: last.id.clone(),
            });
            paged.extend(page);
        }
        assert_eq!(paged, all);
    }

    #[tokio::test]
    async fn a_message_moves_a_conversation_up_and_a_new_title_does_not() {
        let (db, ana, _, _dir) = open().await;
        let old = db
            .add_conversation(ana, "old", "m".into(), &[], &[])
            .await
            .unwrap();
        let new = db
            .add_conversation(ana, "new", "m".into(), &[], &[])
            .await
            .unwrap();
        sqlx::query("UPDATE conversations SET updated_at = 1 + (title = 'new')")
            .execute(&db.pool)
            .await
            .unwrap();
        let first = async || {
            let mut list = db.conversations(ana, None, 1).await.unwrap();
            list.remove(0).id
        };
        let changed = db
            .change_conversation(
                ana,
                &old.id,
                Change {
                    title: Some("x"),
                    ..Change::default()
                },
            )
            .await;
        assert_eq!(changed.unwrap().unwrap().updated_at, 1);
        assert_eq!(first().await, new.id);
        db.append_items(ana, &old.id, &[json!({})]).await.unwrap();
        assert_eq!(first().await, old.id);
    }

    #[tokio::test]
    async fn the_migration_keeps_users_and_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        let pool = SqlitePool::connect(&format!("sqlite:{}?mode=rwc", path.display()))
            .await
            .unwrap();
        sqlx::migrate!().run_to(2, &pool).await.unwrap();
        let before = Db { pool };
        let ana = before.ensure_user(1, "ana").await.unwrap();
        let later = now_ms() + 60_000;
        before.add_session("s", ana, later).await.unwrap();
        before.close().await;

        let db = Db::open(&path).await.unwrap();
        let user = db.session_user("s").await.unwrap().unwrap();
        assert_eq!((user.id, user.is_admin), (ana, false));
        db.add_conversation(ana, "", "m".into(), &[], &[])
            .await
            .unwrap();
    }
}
