use crate::db::DatabasePool;
use crate::error::AppResult;
use crate::repository::{from_sql, ToSql};
use jiff::Timestamp;

/// Minimal session info returned by `get_session_info`.
pub struct SessionInfo {
    pub user_id: i64,
    pub created_at: Timestamp,
    pub last_active_at: Timestamp,
    pub csrf_token: String,
}

/// Class key of the advisory lock `start_login_attempt` takes per address.
const LOGIN_ATTEMPT_LOCK_CLASS: i32 = 7301;

/// Which limit stopped a login attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginLockout {
    /// Too many failures for the address from this client.
    ThisClient,
    /// Too many failures for the address from all clients together.
    AllClients,
}

#[derive(Clone)]
pub struct SessionDb {
    pool: DatabasePool,
}

impl SessionDb {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    // ── Login rate-limiting ────────────────────────────────────────────────
    //
    // Every attempt is stored with the address it was made for and the client
    // it came from (`client_key`, see `middleware::auth::client_key`). The
    // tight limit counts per address *and* client, so somebody guessing from
    // one place cannot lock the real user out everywhere else; a much higher
    // limit per address alone still stops guessing spread over many clients.

    /// Failed logins for `email` from every client since `since`.
    pub async fn count_recent_failures(&self, email: &str, since: Timestamp) -> AppResult<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM login_attempts \
             WHERE email = $1 AND success = FALSE AND attempted_at > $2",
        )
        .bind(email)
        .bind(since.to_sql())
        .fetch_one(&self.pool)
        .await?)
    }

    /// Check the lockout and, unless it applies, record the attempt as failed:
    /// both in one step, under a lock per address, before the password is
    /// checked. Returns the limit that stopped the attempt, or `None` when it
    /// may go ahead.
    ///
    /// Counting first and recording only after the slow password check let
    /// parallel requests from one client all pass the count before any of
    /// them was recorded, so a burst could try any number of passwords. Now
    /// an attempt counts the moment it is let through, and
    /// `record_successful_login` takes it back if the password was right.
    /// A locked-out attempt is deliberately not recorded (see the login
    /// handler).
    pub async fn start_login_attempt(
        &self,
        email: &str,
        client_key: &str,
        since: Timestamp,
        max_failures_from_client: i64,
        max_failures_overall: i64,
    ) -> AppResult<Option<LoginLockout>> {
        let mut tx = self.pool.begin().await?;
        // The two-key form keeps these locks apart from the single-key
        // advisory locks used elsewhere (user ids).
        sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2))")
            .bind(LOGIN_ATTEMPT_LOCK_CLASS)
            .bind(email)
            .execute(&mut *tx)
            .await?;
        let (failures_from_client, failures_overall): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE client_key = $2), COUNT(*) \
             FROM login_attempts \
             WHERE email = $1 AND success = FALSE AND attempted_at > $3",
        )
        .bind(email)
        .bind(client_key)
        .bind(since.to_sql())
        .fetch_one(&mut *tx)
        .await?;
        let lockout = if failures_from_client >= max_failures_from_client {
            Some(LoginLockout::ThisClient)
        } else if failures_overall >= max_failures_overall {
            Some(LoginLockout::AllClients)
        } else {
            None
        };
        if lockout.is_none() {
            sqlx::query(
                "INSERT INTO login_attempts(email, client_key, success) VALUES ($1, $2, FALSE)",
            )
            .bind(email)
            .bind(client_key)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(lockout)
    }

    /// The password was right: clear this client's failed attempts (the one
    /// `start_login_attempt` recorded included), so a few typos do not add
    /// up towards a lockout, and record the success. Failures from other
    /// clients stay: whoever made them did not prove anything.
    pub async fn record_successful_login(&self, email: &str, client_key: &str) -> AppResult<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "DELETE FROM login_attempts \
             WHERE email = $1 AND client_key = $2 AND success = FALSE",
        )
        .bind(email)
        .bind(client_key)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO login_attempts(email, client_key, success) VALUES ($1, $2, TRUE)")
            .bind(email)
            .bind(client_key)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    // ── Session management ─────────────────────────────────────────────────

    pub async fn create(&self, token_hash: &str, user_id: i64, csrf_token: &str) -> AppResult<()> {
        sqlx::query("INSERT INTO sessions(token, user_id, csrf_token) VALUES ($1, $2, $3)")
            .bind(token_hash)
            .bind(user_id)
            .bind(csrf_token)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_user_id(&self, token_hash: &str) -> AppResult<Option<i64>> {
        Ok(
            sqlx::query_scalar("SELECT user_id FROM sessions WHERE token = $1")
                .bind(token_hash)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    pub async fn delete_for_user(&self, user_id: i64) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_for_user_tx(tx: &mut sqlx::PgConnection, user_id: i64) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(tx)
            .await?;
        Ok(())
    }

    pub async fn get_csrf_token(&self, token_hash: &str) -> AppResult<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT csrf_token FROM sessions WHERE token = $1")
                .bind(token_hash)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    pub async fn get_session_info(&self, token_hash: &str) -> AppResult<Option<SessionInfo>> {
        let row: Option<(i64, Timestamp, Timestamp, String)> = from_sql(
            sqlx::query_as(
                "SELECT user_id, created_at, last_active_at, csrf_token \
             FROM sessions WHERE token = $1",
            )
            .bind(token_hash)
            .fetch_optional(&self.pool)
            .await?,
        );
        Ok(row.map(
            |(user_id, created_at, last_active_at, csrf_token)| SessionInfo {
                user_id,
                created_at,
                last_active_at,
                csrf_token,
            },
        ))
    }

    pub async fn delete(&self, token_hash: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE token=$1")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn touch(&self, token_hash: &str) -> AppResult<()> {
        sqlx::query("UPDATE sessions SET last_active_at=CURRENT_TIMESTAMP WHERE token=$1")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_except(&self, user_id: i64, keep_hash: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND token<>$2")
            .bind(user_id)
            .bind(keep_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete_except_tx(
        tx: &mut sqlx::PgConnection,
        user_id: i64,
        keep_hash: &str,
    ) -> AppResult<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND token<>$2")
            .bind(user_id)
            .bind(keep_hash)
            .execute(tx)
            .await?;
        Ok(())
    }

    // ── Background cleanup ─────────────────────────────────────────────────

    pub async fn cleanup_expired_sessions(&self, idle_hours: i64, absolute_hours: i64) {
        let result = sqlx::query(
            "DELETE FROM sessions \
             WHERE last_active_at < CURRENT_TIMESTAMP - ($1 * INTERVAL '1 hour') \
                OR created_at < CURRENT_TIMESTAMP - ($2 * INTERVAL '1 hour')",
        )
        .bind(idle_hours)
        .bind(absolute_hours)
        .execute(&self.pool)
        .await;
        if let Err(e) = result {
            tracing::error!(target: "zerf::cleanup", "session cleanup failed: {e}");
        }
    }

    pub async fn cleanup_login_attempts(&self) {
        if let Err(e) = sqlx::query(
            "DELETE FROM login_attempts \
             WHERE attempted_at < CURRENT_TIMESTAMP - INTERVAL '1 day'",
        )
        .execute(&self.pool)
        .await
        {
            tracing::error!(target: "zerf::cleanup", "login_attempts cleanup failed: {e}");
        }
    }

    pub async fn cleanup_reset_tokens(&self) {
        if let Err(e) =
            sqlx::query("DELETE FROM password_reset_tokens WHERE expires_at <= CURRENT_TIMESTAMP")
                .execute(&self.pool)
                .await
        {
            tracing::error!(target: "zerf::cleanup", "password_reset_tokens cleanup failed: {e}");
        }
    }

    // ── Password reset ─────────────────────────────────────────────────────

    pub async fn count_reset_attempts(&self, rate_limit_key: &str, since: Timestamp) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM login_attempts \
             WHERE email = $1 AND success = FALSE AND attempted_at > $2",
        )
        .bind(rate_limit_key)
        .bind(since.to_sql())
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0)
    }

    pub async fn record_reset_attempt(&self, rate_limit_key: &str) {
        let _ = sqlx::query("INSERT INTO login_attempts(email, success) VALUES ($1, FALSE)")
            .bind(rate_limit_key)
            .execute(&self.pool)
            .await;
    }

    /// Look up an active user by email for the password-reset flow.
    /// Returns `(id, email, first_name, last_name)`.
    pub async fn get_active_user_by_email(
        &self,
        email: &str,
    ) -> AppResult<Option<(i64, String, String, String)>> {
        Ok(sqlx::query_as::<_, (i64, String, String, String)>(
            "SELECT id, email, first_name, last_name FROM users WHERE lower(email)=$1 AND active=TRUE",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Create a new reset token row. Multiple active tokens per user are allowed,
    /// so triggering a new reset does not invalidate a previously issued link (preventing DoS).
    /// Expired tokens are cleaned up by the background loop.
    pub async fn upsert_reset_token(
        &self,
        token_hash: &str,
        user_id: i64,
        expires_at: Timestamp,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO password_reset_tokens(token_hash, user_id, expires_at) \
             VALUES ($1, $2, $3)",
        )
        .bind(token_hash)
        .bind(user_id)
        .bind(expires_at.to_sql())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Atomically validate and consume a reset token, then update the user's
    /// password and revoke all their sessions.  Returns a descriptive error
    /// string on failure (`"reset_token_expired"` / `"reset_token_invalid"`).
    ///
    /// `new_hash` is the already-hashed new password; the caller is
    /// responsible for strength validation before calling this method.
    pub async fn consume_reset_token_and_update_password(
        &self,
        token_hash: &str,
        new_hash: &str,
    ) -> AppResult<()> {
        self.consume_reset_token_and_update_password_checked(token_hash, new_hash, None)
            .await
    }

    /// Remove every password-reset link still open for one user. A link is
    /// a second way to set the password, so it has to go whenever the
    /// password is set by another route: otherwise a link issued earlier
    /// could replace the new password for as long as it has not expired.
    pub async fn delete_reset_tokens_for_user_tx(
        tx: &mut sqlx::PgConnection,
        user_id: i64,
    ) -> AppResult<()> {
        sqlx::query("DELETE FROM password_reset_tokens WHERE user_id = $1")
            .bind(user_id)
            .execute(tx)
            .await?;
        Ok(())
    }

    /// Remove a user's open password-reset links when `new_email` differs
    /// from the address on file. The links were mailed to the old address;
    /// once it is replaced, whoever still reads that mailbox must not be able
    /// to set the password. Must run before the address is updated, because
    /// it compares against the stored one. An unchanged address keeps its
    /// links, so saving the user form does not undo a reset somebody has just
    /// asked for.
    pub async fn delete_reset_tokens_if_email_changes_tx(
        tx: &mut sqlx::PgConnection,
        user_id: i64,
        new_email: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM password_reset_tokens AS reset_link \
             USING users AS account \
             WHERE reset_link.user_id = $1 AND account.id = reset_link.user_id \
               AND lower(account.email) <> lower($2)",
        )
        .bind(user_id)
        .bind(new_email)
        .execute(tx)
        .await?;
        Ok(())
    }

    /// Whether `token_hash` names a reset token that has not expired yet.
    /// Asked before the new password is hashed, so a made-up token costs the
    /// server no hashing work. Consuming the token checks it again, atomically.
    pub async fn reset_token_is_valid(&self, token_hash: &str) -> AppResult<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM password_reset_tokens \
             WHERE token_hash=$1 AND expires_at > CURRENT_TIMESTAMP)",
        )
        .bind(token_hash)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Delete an expired reset token matching `token_hash` and return
    /// `AppError::bad_request("reset_token_expired")` if one was found.
    /// Returns `Ok(())` when no expired token matched (the token may be valid
    /// or non-existent — that is determined by the subsequent call to
    /// `consume_reset_token_and_update_password_checked`).
    pub async fn check_and_consume_expired_token(&self, token_hash: &str) -> AppResult<()> {
        let expired: Option<i64> = sqlx::query_scalar(
            "DELETE FROM password_reset_tokens \
             WHERE token_hash=$1 AND expires_at <= CURRENT_TIMESTAMP \
             RETURNING user_id",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        if expired.is_some() {
            return Err(crate::error::AppError::bad_request("reset_token_expired"));
        }
        Ok(())
    }

    /// Like `consume_reset_token_and_update_password` but also checks that the
    /// new password doesn't match the current hash. If `verify_not_reused` is
    /// provided, it is called with the current password_hash to check reuse.
    /// Returns a bad-request application error if reuse is detected.
    pub async fn consume_reset_token_and_update_password_checked(
        &self,
        token_hash: &str,
        new_hash: &str,
        verify_not_reused: Option<&(dyn Fn(&str) -> bool + Send + Sync)>,
    ) -> AppResult<()> {
        let mut tx = self.pool.begin().await?;

        // Try to delete an expired token first (gives a meaningful error).
        let expired: Option<i64> = sqlx::query_scalar(
            "DELETE FROM password_reset_tokens \
             WHERE token_hash=$1 AND expires_at <= CURRENT_TIMESTAMP \
             RETURNING user_id",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await?;
        if expired.is_some() {
            tx.commit().await?;
            return Err(crate::error::AppError::bad_request("reset_token_expired"));
        }

        let user_id: Option<i64> = sqlx::query_scalar(
            "DELETE FROM password_reset_tokens \
             WHERE token_hash=$1 AND expires_at > CURRENT_TIMESTAMP \
             RETURNING user_id",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await?;
        let user_id = match user_id {
            Some(id) => id,
            None => return Err(crate::error::AppError::bad_request("reset_token_invalid")),
        };

        // Lock the user row and fetch current hash for reuse check.
        let current_hash: Option<String> = sqlx::query_scalar(
            "SELECT password_hash FROM users WHERE id=$1 AND active=TRUE FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(current_hash) = current_hash else {
            tx.commit().await?;
            return Err(crate::error::AppError::bad_request("reset_token_invalid"));
        };

        // Check password reuse if a verifier is provided.
        if let Some(check_reuse) = verify_not_reused {
            if check_reuse(&current_hash) {
                tx.rollback().await?;
                return Err(crate::error::AppError::bad_request(
                    "New password must differ from the current one.",
                ));
            }
        }

        let rows = sqlx::query(
            "UPDATE users SET password_hash=$1, must_change_password=FALSE \
             WHERE id=$2 AND active=TRUE",
        )
        .bind(new_hash)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if rows != 1 {
            tx.commit().await?;
            return Err(crate::error::AppError::bad_request("reset_token_invalid"));
        }

        sqlx::query("DELETE FROM sessions WHERE user_id=$1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;

        // Multiple reset tokens can exist for one user (migration 041, to
        // stop a second "forgot password" request from invalidating the
        // first link). Once any one of them is used, all the rest must die
        // with it — otherwise an old, still-valid link can reset the
        // password again later, silently undoing this change.
        sqlx::query("DELETE FROM password_reset_tokens WHERE user_id=$1")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }
}
