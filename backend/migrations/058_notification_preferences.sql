-- Per-user choice of channels for each notification type. A missing row means
-- the type is delivered in the app and by email (the default).
CREATE TABLE IF NOT EXISTS user_notification_preferences (
    user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    notification_type TEXT NOT NULL,
    in_app BOOLEAN NOT NULL DEFAULT TRUE,
    email BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (user_id, notification_type)
);

-- A reminder deduplicates through its stored notification row. When somebody
-- wants such a reminder by email only, the row is still written as a hidden
-- marker so the email is not repeated on every run.
ALTER TABLE notifications ADD COLUMN IF NOT EXISTS hidden BOOLEAN NOT NULL DEFAULT FALSE;
