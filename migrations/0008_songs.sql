CREATE TABLE song_changes (
 revision INTEGER PRIMARY KEY AUTOINCREMENT,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 song_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind='track'),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1))
);
CREATE INDEX song_changes_user_revision ON song_changes(user_id,revision);
CREATE TABLE songs (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 song_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind='track'),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
 revision INTEGER NOT NULL,
 PRIMARY KEY(user_id,song_key)
);
CREATE INDEX songs_user_revision ON songs(user_id,deleted,revision);
