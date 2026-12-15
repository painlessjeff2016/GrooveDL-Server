# GrooveDL Server

Optional self-hosted multi-user music metadata synchronization. No audio streaming or storage.

## Local development

Set GROOVEDL_PORT (default 8787) and GROOVEDL_SETUP_TOKEN (random secret, at least 32 characters) in the ignored .env file. Run docker compose up --build -d. Check /health.

## Authentication API v1

POST /api/v1/setup with X-Setup-Token header and JSON username, password (12–256 bytes), device. Only succeeds before any user exists. Remove setup token after setup.
POST /api/v1/login with same JSON credentials.
POST /api/v1/register with same credentials plus invitation.
Responses contain token, device_id, user_id. Store token securely. Send Authorization: Bearer TOKEN on authenticated requests.
GET /api/v1/me
POST /api/v1/invitations (admin only, single use, expires in 24 hours)
GET /api/v1/devices
DELETE /api/v1/devices/{id} (own devices only)
POST /api/v1/logout

Keep bound to localhost. This development milestone requires testing, rate limiting and security review before remote exposure. Web UI and metadata sync are not implemented yet.

## Web dashboard (0.2.1)
Open http://localhost:8787/ (or your configured port). Sign in or register with an invitation. Admins can list users and generate invitations. All users can list and revoke their own devices. Browser tokens are held in memory; reloading requires signing in again and creates a new device session. Use Sign out to revoke the current session. Library features are placeholders until synchronization is implemented. Keep local until rate limiting and security testing are complete.

## v0.3.0 security foundation
Persistent five-minute fixed windows limit login to five attempts per normalized username and 60 globally; registration to 20 globally; setup to 10 globally. All valid login attempts count, including successful ones. Limits are shared behind proxies intentionally; forwarded IP headers are not trusted. Global limits can temporarily affect legitimate users. Password work is limited to two concurrent operations. Automated tests cover throttling, login, invitations, account isolation and revocation. Run cargo test. Continue using localhost or SSH forwarding until further deployment security review; sync is not implemented yet.

## v0.4.0 favourites sync (API v1)
All endpoints require a device bearer token; user identity comes from the token, never the request body.
- GET /api/v1/favourites?after=0: active records, count, cursor, has_more (200 per page; dashboard browsing).
- GET /api/v1/favourites/changes?after=0: ordered journal including tombstones, cursor, has_more (200 per page). Persist the cursor only after applying each page locally. A fresh install starts at 0 and pulls before uploading.
- POST /api/v1/favourites/sync: {"changes":[{"key":"isrc:USABC1234567","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Example","artist":"Artist","isrc":"USABC1234567"}}]}
Each mutation returns applied, unchanged or conflict with the current record (or null). Use base_revision=0 only for new keys. Updates/deletes require the last observed revision. Explicitly restore a tombstone using its revision. Empty batches are no-ops. Identical retries are unchanged. Conflict resolution is client-driven; never blindly retry a stale write with a newer revision. Do not use a push response as a pull cursor. Revision gaps are normal. Max 100 mutations per batch, 1 MiB request, 8 KiB metadata per item. Journal and tombstones are retained indefinitely for now.
Keys must be stable across clients; recommended track ISRC uppercase when available, otherwise metadata hash or a stable provider-qualified ID. Dashboard fallback hashes the UTF-8 JSON array [kind, NFKC lowercased title, NFKC lowercased artist] with SHA-256. This heuristic is not guaranteed to identify the same recording; cross-provider reconciliation is deferred until client data models are reviewed. The dashboard supports listing, adding, removing and explicit restoring. Crypto API requires localhost or HTTPS. No audio stored or streamed. Android/Desktop integration and deployment security review remain pending.

## v0.4.1
The favourites form adapts to track, artist and album types. Artist names and album titles use the existing metadata.title field; irrelevant inputs are hidden and disabled. No database or API changes.

## v0.5.0 taste profiles
GET /api/v1/profiles (active profiles, count, pagination and selection), GET /api/v1/profiles/changes?after=0 (journal), POST /api/v1/profiles/sync (same envelope and optimistic revision semantics as favourites; independent cursor). Profile mutation example: {"changes":[{"key":"profile:uuid","kind":"profile","base_revision":0,"deleted":false,"metadata":{"name":"Grunge","genres":["Grunge"],"artists":[],"notes":""}}]}. Metadata is a flexible JSON object with required name for nondeleted profiles, max 32 KiB. Use stable UUIDs. Selection is a special record key "active", kind "selection", metadata {"profile_key":"profile:uuid"} or {"profile_key":null}; never delete selection. Selection targets must exist in the authenticated user's library; deletion of the active profile automatically journals a cleared selection. Pull journal after writes, including implicit selection changes. Max 25 mutations per batch, 50 records per page, 1 MiB request. Restore deleted profiles with their tombstone revision. Dashboard supports create, edit, duplicate, delete and active selection. Player-specific preference schema and integration remain provisional; no player changes. Keep localhost until deployment security review.

## v0.5.1 browser sessions
Browser login/register use /api/v1/web/login and /api/v1/web/register; HttpOnly SameSite=Strict cookies with seven-day absolute expiry, Secure by default. Browser API calls require X-GrooveDL-Web: 1 and reject cross-origin Sec-Fetch-Site when present. For localhost HTTP via SSH only, if your browser rejects Secure cookies, set GROOVEDL_COOKIE_SECURE=false; restore true before any HTTPS deployment. Existing sessions named Web dashboard are expired by migration; other bearer tokens remain unchanged. Browser refresh restores the existing session. Device list includes type, activity and expiry; DELETE /api/v1/devices/inactive removes only own expired/revoked records; POST /api/v1/devices/revoke-others revokes only own other active sessions. Sign out clears cookie and revokes browser session. No library changes. Public deployment review remains outstanding.

## v0.6.0 playlists and preferences
GET /api/v1/library?after=0 lists current records, GET /api/v1/library/changes?after=0 pulls ordered changes, POST /api/v1/library/sync writes revision-checked mutations using the existing sync envelope. Independent cursor, 10 records/page, 10 mutations/batch, 3 MiB request, 256 KiB metadata per record. Playlist kind "playlist", stable key "playlist:uuid", metadata {"name":"Road trip","description":"","tracks":[{"id":"entry-uuid","title":"Example","artist":"Artist"}]}. Ordered array, up to 1000 tracks subject to size limit, unique entry IDs (same song can occur twice). Track metadata can include provider identifiers or favourite_key; removing a favourite does not remove playlist entries. Playlist is the conflict unit, not each track. Preferences kind "preferences", key "settings", flexible JSON object; dashboard uses provider (eclipsemusic/tido/empty) and quality (stereo/lossless/atmos/empty); unknown fields retained on edit. Preferences cannot be deleted; use explicit updates. No credentials or audio data should be synced. Client mapping remains provisional. Web dashboard supports playlist CRUD, duplication, track reordering, adding from favourites and preferences. Public exposure still requires security review.

## v0.7.0 backup and restoration
GET /api/v1/export returns a consistent personal JSON snapshot of active favourites, profiles (including selection), playlists and settings, without account credentials or tokens. The Backups dashboard downloads this file. Personal JSON re-import is deferred to the import milestone; this export is not a full database recovery file.
From the Compose project directory run `sh scripts/backup.sh` to make an online SQLite snapshot in ignored ./backups (private file permissions). SQLite's backup API includes committed WAL data. Schedule this command from the Docker host using cron or a systemd timer if desired; automatic scheduling/retention is not enabled by default. Copy backups to encrypted off-host storage and retain several generations.
To restore, run `sh scripts/restore.sh /path/to/backup.sqlite3 --confirm-restore` on the Docker host. It stops the service, checks integrity, foreign keys and matching migration history, preserves the old database inside the volume, replaces the database and starts the service. It deliberately rejects a different schema version; restore using a matching server version. A failure leaves the service stopped; inspect before restarting. Restore rolls back accounts, revoked sessions and sync journals; use trusted backups only, review credentials/sessions and re-bootstrap and reconcile client state before reconnecting (see docs/DATASET_GENERATION.md). Keep clients disconnected during recovery. Full backup files contain sensitive password hashes, token hashes and personal metadata. No browser endpoint exposes them. Do not publish the server until security review is complete.

## v0.8.0 YouTube Music Takeout
Import library supports up to 100 CSV files per selection (1 MiB each), with Video ID and optional Playlist Video Creation Timestamp columns. Whitespace and BOM handled; order and repeats preserved. Preview requires authentication; Google lookup is admin-only and optional. Set GROOVEDL_YOUTUBE_API_KEY in local .env after enabling YouTube Data API v3 in Google Cloud; restrict the key to that API and optionally server IP. Never commit the key. Lookup sends up to 50 video IDs per request and obtains video title and channel name, not verified artist or album. No API key or failed lookup leaves explicit ID placeholders. Save creates playlists or favourite tracks; stable import keys skip identical or conflicting existing records (no overwrite, no automatic merge with manually created favourites). Repeated imports of modified CSV content create a separate playlist. Unresolved entries retain IDs; later metadata enrichment is not yet implemented. Maximum 10000 tracks and 8 MiB record, 10 MiB request; library pages now two records. Other import providers and native JSON restore remain deferred. Google quota applies; no audio is downloaded. Keep local until security review.

## v0.8.1 music library
Import music library songs.csv first using the dedicated preview and confirm controls. Video ID, Song Title, Album Title and all Artist Name columns are parsed. Missing titles get explicit placeholders. Songs are separate from favourites; duplicate IDs and existing records are skipped (no overwrite). GET /api/v1/songs?after=0&q= searches current songs, GET /api/v1/songs/changes?after=0 pulls journal; POST /api/v1/songs/sync accepts the existing mutation envelope with kind track, key youtube:VIDEO_ID, metadata including youtube_id and title. 100 mutations/batch, 200 items/page, 16 KiB metadata. Local per-user lookup POST /api/v1/import/youtube/local accepts up to 500 ids. Playlist preview checks local metadata before optional Google API lookup. Enrich playlists fills missing metadata and ID placeholder titles without replacing existing nonempty titles/artists/albums. Existing playlist revisions protect concurrent edits. Personal exports now include songs, full SQLite snapshots include both tables. No native personal JSON restore yet. Keep localhost until security review.

## v0.8.2 metadata enrichment
Import library → Enrich music metadata scans existing favourites and playlists, matches by YouTube ID against the authenticated user's music library, and fills missing titles, artists, artist credits and albums without replacing existing populated fields. Optional admin-only Google fallback resolves missing video titles/channel names, not verified artists or albums. Records without IDs and unmatched records are reported separately. Updates use existing revision checks; conflicts are skipped. No new records are created. Repeated playlist entries and ordering are preserved. No database migration.

## v0.8.3 experimental YouTube Music resolver
Opt in under Import library → Enrich music metadata. Local library is preferred, then the unofficial public YouTube Music next endpoint, then optional official API for missing titles. No Google credentials or cookies supplied. Only exact-video playlistPanelVideoRenderer with explicit structured artist/album browse credits is accepted; plain channel names are not artists. Administrator-only, up to five IDs per request, one concurrent lookup batch, at least 1.1 seconds between network calls, stops on upstream error. Per-user SQLite cache: positive results 30 days, no structured match one hour. UI network budgets 25/100/500 per run; cache hits don't consume budget. Metadata is written through existing revision-checked enrichment, preserving existing nonempty fields. Unmatched entries are included in still-missing count. Experimental client version and response structure may fail; no bypass of authentication or upstream restrictions. Tests use synthetic response fixtures; live behavior not yet validated. Full database backups include cache; personal exports exclude it.

## v0.8.4 shared mobile contract (draft)
See [integration status](docs/INTEGRATION_STATUS.md), [sync protocol](docs/SYNC_PROTOCOL.md), [Android requirements](docs/ANDROID_INTEGRATION.md) and [OpenAPI](docs/openapi.yaml) (JSON syntax is valid YAML). GET /api/v1/capabilities advertises actual limits and mobile_sync_ready=false. No database migration or live client authorization. Server contract regression tests added; compile/deploy and Codex review pending.

## v0.8.5 provider identity foundation
See [media identity](docs/MEDIA_IDENTITY.md). Adds per-user reversible YouTube-to-Tido mapping API and separate journal. No automatic matches or changes to imported favourites/playlist records. Migration 0010. Back up before upgrading. Mobile integration remains gated.

## v0.8.7 dataset identity
See [restore protection](docs/DATASET_GENERATION.md). All sync requests now require deployment/generation headers. Reload dashboard after update. Supported restore rotates generation outside SQLite. No database migration. Live sync remains gated.
