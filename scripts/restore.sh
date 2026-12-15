#!/bin/sh
set -eu
if [ "$#" -ne 2 ] || [ "$2" != "--confirm-restore" ]; then
    echo "Usage: sh scripts/restore.sh /path/to/backup.sqlite3 --confirm-restore" >&2
    exit 2
fi
case "$1" in /*) source=$1;; *) source="$(pwd)/$1";; esac
[ -s "$source" ] || { echo "Backup missing or empty" >&2; exit 1; }
cd "$(dirname "$0")/.."
# Stop the only application writer before touching database files.
docker compose stop server
echo "Server stopped. On failure it remains stopped for inspection."
docker compose run --rm --no-deps -T --entrypoint sh server -ec '
    umask 077
    incoming=$(mktemp /data/.restore.XXXXXX)
    trap '\''rm -f "$incoming" "$incoming-wal" "$incoming-shm" "$incoming-journal"'\'' EXIT
    cat > "$incoming"
    [ "$(sqlite3 -batch -bail -readonly "$incoming" "PRAGMA integrity_check;")" = ok ]
    [ -z "$(sqlite3 -batch -bail -readonly "$incoming" "PRAGMA foreign_key_check;")" ]
    # Require exactly the same migration history as the current database.
    db=/data/groovedl.db
    [ -s "$db" ]
    old=$(sqlite3 -batch -bail -readonly "$db" "SELECT version||hex(checksum) FROM _sqlx_migrations WHERE success=1 ORDER BY version;")
    new=$(sqlite3 -batch -bail -readonly "$incoming" "SELECT version||hex(checksum) FROM _sqlx_migrations WHERE success=1 ORDER BY version;")
    [ -n "$old" ] && [ "$old" = "$new" ]
    for table in users devices favourites profiles library favourite_changes profile_changes library_changes songs song_changes; do
        sqlite3 -batch -bail -readonly "$incoming" "SELECT count(*) FROM $table;" >/dev/null
    done
    safety=$(mktemp /data/pre-restore.XXXXXX)
    sqlite3 -batch -bail "$db" ".timeout 10000" ".backup '\''$safety'\''"
    [ "$(sqlite3 -batch -bail -readonly "$safety" "PRAGMA integrity_check;")" = ok ]
    echo "Previous database preserved at $safety inside the data volume"
    # Checkpoint and close all connections before swapping a standalone file.
    checkpoint=$(sqlite3 -batch -bail "$db" "PRAGMA wal_checkpoint(TRUNCATE);")
    [ "${checkpoint%%|*}" = 0 ]
    # Use SQLite to produce a standalone replacement, not raw WAL-dependent input.
    replacement=$(mktemp /data/.replacement.XXXXXX)
    sqlite3 -batch -bail -readonly "$incoming" ".backup '\''$replacement'\''"
    [ "$(sqlite3 -batch -bail -readonly "$replacement" "PRAGMA integrity_check;")" = ok ]
    rm -f "$db-wal" "$db-shm"
    mv -f "$replacement" "$db"
' < "$source"
docker compose up -d
echo "Restored. Verify /health. Clients must reset sync cursors and reconcile local changes before reconnecting."
