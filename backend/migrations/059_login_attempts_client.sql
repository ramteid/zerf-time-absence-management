-- Record where each sign-in attempt came from.
--
-- Five wrong passwords used to lock an email address for 15 minutes for
-- everybody, wherever the attempts came from. Anyone who knew an address could
-- repeat that every 15 minutes and keep its owner out for good. The lock now
-- applies to the origin of the failed attempts, with a much higher limit across
-- all origins, so each attempt carries that origin: the client's IP address, or
-- its /64 network for IPv6.
--
-- Rows written before this column existed have no origin. They still count
-- towards the limit across all origins and are deleted within a day.
ALTER TABLE login_attempts ADD COLUMN IF NOT EXISTS client_key TEXT;

CREATE INDEX IF NOT EXISTS idx_login_attempts_email_client
    ON login_attempts(email, client_key, attempted_at);
