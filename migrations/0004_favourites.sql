CREATE TABLE favourite_changes (
    revision INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    favourite_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('track','artist','album')),
    metadata TEXT NOT NULL,
    deleted INTEGER NOT NULL CHECK(deleted IN (0,1))
);
CREATE INDEX favourite_changes_user_revision ON favourite_changes(user_id,revision);
CREATE TABLE favourites (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    favourite_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('track','artist','album')),
    metadata TEXT NOT NULL,
    deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
    revision INTEGER NOT NULL,
    PRIMARY KEY(user_id,favourite_key)
);
CREATE INDEX favourites_user_active ON favourites(user_id,deleted,revision);
