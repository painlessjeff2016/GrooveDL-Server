ALTER TABLE devices ADD COLUMN session_kind TEXT NOT NULL DEFAULT 'app' CHECK(session_kind IN ('app','browser'));
ALTER TABLE devices ADD COLUMN last_seen_at TEXT;
ALTER TABLE devices ADD COLUMN expires_at INTEGER;
UPDATE devices SET session_kind='browser', expires_at=unixepoch() WHERE name='Web dashboard';
CREATE INDEX devices_expiry_idx ON devices(user_id,expires_at);
