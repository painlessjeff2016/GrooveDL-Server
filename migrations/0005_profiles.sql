CREATE TABLE profile_changes (
 revision INTEGER PRIMARY KEY AUTOINCREMENT,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 profile_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('profile','selection')),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1))
);
CREATE INDEX profile_changes_user_revision ON profile_changes(user_id,revision);
CREATE TABLE profiles (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 profile_key TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('profile','selection')),
 metadata TEXT NOT NULL,
 deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
 revision INTEGER NOT NULL,
 PRIMARY KEY(user_id,profile_key)
);
CREATE INDEX profiles_user_active ON profiles(user_id,deleted,revision);
