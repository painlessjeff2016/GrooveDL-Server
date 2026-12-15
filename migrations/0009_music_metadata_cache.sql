CREATE TABLE music_metadata_cache (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 video_id TEXT NOT NULL,
 metadata TEXT NOT NULL,
 expires_at INTEGER NOT NULL,
 PRIMARY KEY(user_id,video_id)
);
