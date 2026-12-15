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
    # Deployment identity is outside the SQLite snapshot. Rotate generation BEFORE replacement.
    # If interrupted after rotation, a conservative extra reset is safe.
    identity=/data/groovedl.dataset
    [ -s "$identity" ] || { echo "Dataset identity missing; start 0.8.7 once before restoring" >&2; exit 1; }
    read -r deployment previous extra < "$identity"
    [ -z "$extra" ] && [ -n "$previous" ]
    valid_uuid() { printf "%s\\n" "$1" | grep -Eq "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"; }
    valid_uuid "$deployment" && valid_uuid "$previous"
    generation=$(cat /proc/sys/kernel/random/uuid)
    valid_uuid "$generation"
    [ "$generation" != "$previous" ]
    identity_tmp=$(mktemp /data/.dataset.XXXXXX)
    printf "%s %s\\n" "$deployment" "$generation" > "$identity_tmp"
    mv -f "$identity_tmp" "$identity"
    sync
    rm -f "$db-wal" "$db-shm"
    mv -f "$replacement" "$db"
' < "$source"
docker compose up -d
echo "Restored. Verify /health. Dataset generation rotated. Clients must re-bootstrap and reconcile local changes before reconnecting."
