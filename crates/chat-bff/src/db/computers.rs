//! The computers of users, and what their tools may do without asking.

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::FromRow;

use super::{Db, hash, now_ms, random_id};

const MAX_COMPUTERS: i64 = 5;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Computer {
    pub id: i64,
    #[serde(skip)]
    pub user_id: i64,
    pub name: String,
    /// Unix milliseconds. None before it has connected.
    pub seen_at: Option<i64>,
}

/// Why a code did not add a computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotPaired {
    /// It does not exist, was used or is too old.
    WrongCode,
    NameTaken,
    TooMany,
}

impl Db {
    /// A new code to add a computer. The one before does not work any more.
    pub(crate) async fn add_pairing_code(&self, user: i64, expires_at: i64) -> Result<String> {
        let code = random_id();
        sqlx::query(
            "INSERT OR REPLACE INTO pairing_codes (user_id, code_sha256, expires_at)
             VALUES (?, ?, ?)",
        )
        .bind(user)
        .bind(hash(&code))
        .bind(expires_at)
        .execute(&self.pool)
        .await
        .context("saving a code for a computer")?;
        Ok(code)
    }

    /// Adds a computer to the user of the code, and returns its token. The code stays valid if that
    /// does not work.
    pub(crate) async fn pair(&self, code: &str, name: &str) -> Result<Result<String, NotPaired>> {
        let paired = async {
            // Takes the lock for writing at once, so that no code works twice.
            let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let user: Option<i64> = sqlx::query_scalar(
                "DELETE FROM pairing_codes WHERE code_sha256 = ? AND expires_at > ?
                 RETURNING user_id",
            )
            .bind(hash(code))
            .bind(now_ms())
            .fetch_optional(&mut *transaction)
            .await?;
            let Some(user) = user else {
                return Ok(Err(NotPaired::WrongCode));
            };
            let names: Vec<String> =
                sqlx::query_scalar("SELECT name FROM computers WHERE user_id = ?")
                    .bind(user)
                    .fetch_all(&mut *transaction)
                    .await?;
            if names.iter().any(|known| known == name) {
                return Ok(Err(NotPaired::NameTaken));
            }
            if i64::try_from(names.len()).unwrap_or(i64::MAX) >= MAX_COMPUTERS {
                return Ok(Err(NotPaired::TooMany));
            }
            let token = random_id();
            sqlx::query(
                "INSERT INTO computers (user_id, name, token_sha256, created_at)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(user)
            .bind(name)
            .bind(hash(&token))
            .bind(now_ms())
            .execute(&mut *transaction)
            .await?;
            transaction.commit().await?;
            Ok::<_, sqlx::Error>(Ok(token))
        };
        paired.await.context("adding a computer")
    }

    /// The computer with a token, which is seen now.
    pub(crate) async fn computer_of(&self, token: &str) -> Result<Option<Computer>> {
        sqlx::query_as(
            "UPDATE computers SET seen_at = ? WHERE token_sha256 = ?
             RETURNING id, user_id, name, seen_at",
        )
        .bind(now_ms())
        .bind(hash(token))
        .fetch_optional(&self.pool)
        .await
        .context("reading a computer")
    }

    pub(crate) async fn computers(&self, user: i64) -> Result<Vec<Computer>> {
        sqlx::query_as(
            "SELECT id, user_id, name, seen_at FROM computers WHERE user_id = ? ORDER BY name",
        )
        .bind(user)
        .fetch_all(&self.pool)
        .await
        .context("reading the computers of a user")
    }

    /// Whether there was one.
    pub(crate) async fn delete_computer(&self, user: i64, id: i64) -> Result<bool> {
        let deleted = sqlx::query("DELETE FROM computers WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user)
            .execute(&self.pool)
            .await
            .context("deleting a computer")?;
        Ok(deleted.rows_affected() > 0)
    }

    /// Whether the user always allows a tool as it is now.
    pub(crate) async fn is_tool_allowed(
        &self,
        computer: i64,
        tool: &str,
        definition: &[u8],
    ) -> Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM allowed_tools
             WHERE computer_id = ? AND tool = ? AND definition_sha256 = ?)",
        )
        .bind(computer)
        .bind(tool)
        .bind(definition)
        .fetch_one(&self.pool)
        .await
        .context("reading a permission")
    }

    pub(crate) async fn allow_tool(
        &self,
        computer: i64,
        tool: &str,
        definition: &[u8],
    ) -> Result<()> {
        // The computer can be gone by now.
        sqlx::query(
            "INSERT OR REPLACE INTO allowed_tools (computer_id, tool, definition_sha256)
             SELECT id, ?, ? FROM computers WHERE id = ?",
        )
        .bind(tool)
        .bind(definition)
        .bind(computer)
        .execute(&self.pool)
        .await
        .context("saving a permission")?;
        Ok(())
    }

    /// The names of the tools that the user always allows on a computer.
    pub(crate) async fn allowed_tools(&self, computer: i64) -> Result<Vec<String>> {
        sqlx::query_scalar("SELECT tool FROM allowed_tools WHERE computer_id = ? ORDER BY tool")
            .bind(computer)
            .fetch_all(&self.pool)
            .await
            .context("reading the permissions of a computer")
    }

    pub(crate) async fn forget_allowed_tools(&self, user: i64, computer: i64) -> Result<()> {
        sqlx::query(
            "DELETE FROM allowed_tools WHERE computer_id IN
                 (SELECT id FROM computers WHERE id = ? AND user_id = ?)",
        )
        .bind(computer)
        .bind(user)
        .execute(&self.pool)
        .await
        .context("removing permissions")?;
        Ok(())
    }

    pub(crate) async fn runs_without_asking(&self, user: i64) -> Result<bool> {
        sqlx::query_scalar("SELECT run_without_asking FROM users WHERE id = ?")
            .bind(user)
            .fetch_one(&self.pool)
            .await
            .context("reading whether tools ask")
    }

    pub(crate) async fn run_without_asking(&self, user: i64, on: bool) -> Result<()> {
        sqlx::query("UPDATE users SET run_without_asking = ? WHERE id = ?")
            .bind(on)
            .bind(user)
            .execute(&self.pool)
            .await
            .context("saving whether tools ask")?;
        Ok(())
    }
}
