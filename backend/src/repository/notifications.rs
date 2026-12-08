use crate::db::DatabasePool;
use crate::error::AppResult;
use jiff::Timestamp;
use serde::Serialize;
use sqlx::FromRow;
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub struct NotificationSignal {
    pub user_id: i64,
}

pub type NotificationBroadcaster = broadcast::Sender<NotificationSignal>;

pub fn new_broadcaster() -> NotificationBroadcaster {
    let (tx, _) = broadcast::channel(256);
    tx
}

#[derive(FromRow, Serialize)]
pub struct Notification {
    pub id: i64,
    pub user_id: i64,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub reference_type: Option<String>,
    pub reference_id: Option<i64>,
    pub is_read: bool,
    pub pinned: bool,
    #[sqlx(try_from = "jiff_sqlx::Timestamp")]
    pub created_at: Timestamp,
}

#[derive(Clone)]
pub struct NotificationDb {
    pool: DatabasePool,
    broadcaster: NotificationBroadcaster,
}

impl NotificationDb {
    pub fn new(pool: DatabasePool, broadcaster: NotificationBroadcaster) -> Self {
        Self { pool, broadcaster }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NotificationSignal> {
        self.broadcaster.subscribe()
    }

    pub fn broadcast(&self, user_id: i64) {
        let _ = self.broadcaster.send(NotificationSignal { user_id });
    }

    /// Insert a notification and broadcast to the user's SSE stream.
    pub async fn insert(
        &self,
        user_id: i64,
        kind: &str,
        title: &str,
        body: &str,
        reference_type: Option<&str>,
        reference_id: Option<i64>,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO notifications(user_id,kind,title,body,reference_type,reference_id) \
             VALUES ($1,$2,$3,$4,$5,$6)",
        )
        .bind(user_id)
        .bind(kind)
        .bind(title)
        .bind(body)
        .bind(reference_type)
        .bind(reference_id)
        .execute(&self.pool)
        .await?;
        self.broadcast(user_id);
        Ok(())
    }

    /// Insert with ON CONFLICT DO NOTHING; returns `true` when the row was
    /// actually inserted, so reminder jobs can tell a fresh notification from a
    /// suppressed duplicate and only send the email sidecar for the former.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_idempotent_with_dedupe_key(
        &self,
        user_id: i64,
        kind: &str,
        title: &str,
        body: &str,
        reference_type: Option<&str>,
        reference_id: Option<i64>,
        dedupe_key: Option<&str>,
    ) -> AppResult<bool> {
        // When dedupe_key is None, the unique index WHERE dedupe_key IS NOT NULL
        // never matches, so ON CONFLICT DO NOTHING would never trigger. We ensure
        // a key is always present – caller without key goes through insert_idempotent
        // which generates one.
        let effective_key = dedupe_key.unwrap_or("");
        let result = if effective_key.is_empty() {
            // Fallback: plain insert (no dedupe) – used only if caller explicitly passes empty.
            sqlx::query(
                "INSERT INTO notifications(user_id,kind,title,body,reference_type,reference_id) \
                 VALUES ($1,$2,$3,$4,$5,$6)",
            )
            .bind(user_id)
            .bind(kind)
            .bind(title)
            .bind(body)
            .bind(reference_type)
            .bind(reference_id)
            .execute(&self.pool)
            .await?
        } else {
            sqlx::query(
                "INSERT INTO notifications(user_id,kind,title,body,reference_type,reference_id,dedupe_key) \
                 VALUES ($1,$2,$3,$4,$5,$6,$7) \
                 ON CONFLICT (user_id, kind, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
            )
            .bind(user_id)
            .bind(kind)
            .bind(title)
            .bind(body)
            .bind(reference_type)
            .bind(reference_id)
            .bind(effective_key)
            .execute(&self.pool)
            .await?
        };
        Ok(result.rows_affected() > 0)
    }

    /// Record a deduplicated notification the user chose not to see in the
    /// app. The row is hidden and read, and exists only so a reminder sent by
    /// email alone is not repeated on the next run. Returns `true` when the
    /// marker is new. No broadcast: nothing visible changed.
    pub async fn insert_hidden_dedupe_marker(
        &self,
        user_id: i64,
        kind: &str,
        title: &str,
        dedupe_key: &str,
    ) -> AppResult<bool> {
        let result = sqlx::query(
            "INSERT INTO notifications(user_id,kind,title,body,dedupe_key,is_read,hidden) \
             VALUES ($1,$2,$3,'',$4,TRUE,TRUE) \
             ON CONFLICT (user_id, kind, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
        )
        .bind(user_id)
        .bind(kind)
        .bind(title)
        .bind(dedupe_key)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// The channels a user chose per notification type. Types without a row
    /// are delivered on both channels and are not returned.
    pub async fn list_preferences(&self, user_id: i64) -> AppResult<Vec<(String, bool, bool)>> {
        Ok(sqlx::query_as::<_, (String, bool, bool)>(
            "SELECT notification_type, in_app, email FROM user_notification_preferences \
             WHERE user_id=$1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// The channels for one type, `None` when the user never changed them.
    pub async fn find_preference(
        &self,
        user_id: i64,
        notification_type: &str,
    ) -> AppResult<Option<(bool, bool)>> {
        Ok(sqlx::query_as::<_, (bool, bool)>(
            "SELECT in_app, email FROM user_notification_preferences \
             WHERE user_id=$1 AND notification_type=$2",
        )
        .bind(user_id)
        .bind(notification_type)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn save_preference(
        &self,
        user_id: i64,
        notification_type: &str,
        in_app: bool,
        email: bool,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO user_notification_preferences(user_id,notification_type,in_app,email) \
             VALUES ($1,$2,$3,$4) \
             ON CONFLICT (user_id, notification_type) \
             DO UPDATE SET in_app=EXCLUDED.in_app, email=EXCLUDED.email",
        )
        .bind(user_id)
        .bind(notification_type)
        .bind(in_app)
        .bind(email)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_for_user(&self, user_id: i64) -> AppResult<Vec<Notification>> {
        Ok(sqlx::query_as::<_, Notification>(
            "SELECT id, user_id, kind, title, body, reference_type, reference_id, is_read, \
             pinned, created_at FROM notifications WHERE user_id=$1 AND NOT hidden \
             ORDER BY (pinned AND NOT is_read) DESC, created_at DESC LIMIT 100",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Upsert a pinned system-error notification for one user, deduplicated by
    /// (user_id, kind, dedupe_key).
    ///
    /// Behaviour:
    ///  - Not exists → INSERT (unread, pinned).
    ///  - Exists, unread, same title and body -> DO NOTHING (no re-alert).
    ///  - Exists, read or with a changed title/body -> UPDATE: mark unread and
    ///    refresh created_at so it floats back to the top.
    ///
    /// `title` is a short, fixed summary (shown bold in the UI); `body` holds
    /// the failure-specific detail (shown as secondary text below the title).
    ///
    /// Returns `true` when a row was inserted or re-alerted (caller may want to
    /// send an email); `false` when the notification was already unread.
    pub async fn upsert_system_error(
        &self,
        user_id: i64,
        kind: &str,
        dedupe_key: &str,
        title: &str,
        body: &str,
    ) -> AppResult<bool> {
        let result = sqlx::query(
            "INSERT INTO notifications \
               (user_id, kind, title, body, dedupe_key, pinned, is_read) \
             VALUES ($1, $2, $3, $4, $5, TRUE, FALSE) \
             ON CONFLICT (user_id, kind, dedupe_key) \
             WHERE dedupe_key IS NOT NULL \
             DO UPDATE SET \
               title      = EXCLUDED.title, \
               body       = EXCLUDED.body, \
               pinned     = TRUE, \
               is_read    = FALSE, \
               created_at = NOW() \
             WHERE notifications.is_read = TRUE \
                OR notifications.title IS DISTINCT FROM EXCLUDED.title \
                OR notifications.body IS DISTINCT FROM EXCLUDED.body",
        )
        .bind(user_id)
        .bind(kind)
        .bind(title)
        .bind(body)
        .bind(dedupe_key)
        .execute(&self.pool)
        .await?;

        let changed = result.rows_affected() > 0;
        if changed {
            self.broadcast(user_id);
        }
        Ok(changed)
    }

    pub async fn count_unread(&self, user_id: i64) -> AppResult<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM notifications             WHERE user_id=$1 AND is_read=FALSE AND NOT hidden",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Returns rows affected (0 if not found).
    pub async fn mark_read(&self, id: i64, user_id: i64) -> AppResult<u64> {
        Ok(
            sqlx::query("UPDATE notifications SET is_read=TRUE WHERE id=$1 AND user_id=$2")
                .bind(id)
                .bind(user_id)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }

    /// Mark every unread notification that references the same item as read
    /// (across all recipients). Used after a request has been approved,
    /// rejected, revoked, or otherwise resolved so the item drops out of every
    /// remaining approver's pending queue without deleting the audit trail.
    /// Recipients are then broadcast a refresh signal so SSE-connected clients
    /// update their badge counts in real time.
    pub async fn mark_read_by_reference(
        &self,
        reference_type: &str,
        reference_id: i64,
    ) -> AppResult<()> {
        // Capture which users had unread rows so we can broadcast just to them.
        let affected: Vec<i64> = sqlx::query_scalar(
            "UPDATE notifications SET is_read=TRUE \
             WHERE reference_type=$1 AND reference_id=$2 AND is_read=FALSE \
             RETURNING user_id",
        )
        .bind(reference_type)
        .bind(reference_id)
        .fetch_all(&self.pool)
        .await?;
        for user_id in affected {
            self.broadcast(user_id);
        }
        Ok(())
    }

    pub async fn mark_all_read(&self, user_id: i64) -> AppResult<u64> {
        Ok(
            sqlx::query("UPDATE notifications SET is_read=TRUE WHERE user_id=$1 AND is_read=FALSE")
                .bind(user_id)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }

    pub async fn delete_all(&self, user_id: i64) -> AppResult<u64> {
        Ok(sqlx::query("DELETE FROM notifications WHERE user_id=$1")
            .bind(user_id)
            .execute(&self.pool)
            .await?
            .rows_affected())
    }

    /// Trim notifications older than 90 days (background cleanup).
    /// Pinned unread notifications are excluded — they represent active system
    /// alerts that must not disappear silently until an admin acknowledges them.
    pub async fn cleanup_old(&self) {
        let _ = sqlx::query(
            "DELETE FROM notifications \
             WHERE created_at < CURRENT_TIMESTAMP - INTERVAL '90 days' \
             AND NOT (pinned = TRUE AND is_read = FALSE)",
        )
        .execute(&self.pool)
        .await;
    }

    /// Fetch the email and display name of an active user (used to send
    /// notification emails). Returns `(email, first_name, last_name)`.
    pub async fn get_user_email(&self, user_id: i64) -> Option<(String, String, String)> {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT email, first_name, last_name FROM users WHERE id=$1 AND active=TRUE",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
    }
}
