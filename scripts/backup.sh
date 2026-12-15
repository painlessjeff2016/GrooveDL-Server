#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
umask 077
mkdir -p backups
stamp=$(date -u +%Y%m%dT%H%M%SZ)
out="backups/groovedl-$stamp-$$.sqlite3"
tmp=$(mktemp backups/.backup.XXXXXX)
remote="/tmp/groovedl-backup-$stamp-$$.sqlite3"
cleanup() { rm -f "$tmp"; docker compose exec -T server rm -f "$remote" >/dev/null 2>&1 || true; }
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
docker compose exec -T server sqlite3 -batch -bail /data/groovedl.db ".timeout 10000" ".backup '$remote'"
check=$(docker compose exec -T server sqlite3 -batch -bail -readonly "$remote" 'PRAGMA integrity_check;')
[ "$check" = ok ] || { echo "Backup integrity check failed" >&2; exit 1; }
docker compose exec -T server cat "$remote" > "$tmp"
[ -s "$tmp" ]
mv "$tmp" "$out"
printf 'Backup saved: %s\n' "$out"
