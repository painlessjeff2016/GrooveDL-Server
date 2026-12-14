CREATE TABLE auth_limits (
    scope TEXT PRIMARY KEY NOT NULL,
    attempts INTEGER NOT NULL CHECK(attempts > 0),
    expires_at INTEGER NOT NULL
);
CREATE INDEX auth_limits_expiry_idx ON auth_limits(expires_at);
