CREATE TABLE listening_changes(
 revision INTEGER PRIMARY KEY AUTOINCREMENT,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 event_id TEXT NOT NULL,
 event_json TEXT
);
CREATE INDEX listening_changes_user_rev ON listening_changes(user_id,revision);
CREATE INDEX listening_changes_user_event ON listening_changes(user_id,event_id);
CREATE TABLE listening_events(
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 event_id TEXT NOT NULL,
 event_json TEXT,
 revision INTEGER NOT NULL,
 PRIMARY KEY(user_id,event_id)
);
