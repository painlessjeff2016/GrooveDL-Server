CREATE TABLE library_changes (
 revision INTEGER PRIMARY KEY AUTOINCREMENT,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 library_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('playlist','preferences')),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1))
);
CREATE INDEX library_changes_user_revision ON library_changes(user_id,revision);
CREATE TABLE library (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 library_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('playlist','preferences')),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
 revision INTEGER NOT NULL,
 PRIMARY KEY(user_id,library_key)
);
CREATE INDEX library_user_active ON library(user_id,deleted,revision);
