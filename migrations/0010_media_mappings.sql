CREATE TABLE media_mapping_changes (
 revision INTEGER PRIMARY KEY AUTOINCREMENT,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 source_id TEXT NOT NULL,
 target_id TEXT
);
CREATE INDEX media_mapping_changes_user_rev ON media_mapping_changes(user_id,revision);
CREATE TABLE media_mappings (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 source_id TEXT NOT NULL,
 target_id TEXT,
 revision INTEGER NOT NULL,
 PRIMARY KEY(user_id,source_id)
);
