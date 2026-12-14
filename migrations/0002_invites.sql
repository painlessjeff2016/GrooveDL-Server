CREATE TABLE invitations (
 token_hash TEXT PRIMARY KEY NOT NULL,
 created_by TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 expires_at INTEGER NOT NULL,
 used_at INTEGER
);
