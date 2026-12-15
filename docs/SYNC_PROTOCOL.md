# Sync protocol — draft 0.1.0
Verified against server baseline 5da209378eec7ae4c0b54effbe963d8dc1fddbf3, with capability discovery added in 0.8.4. Android baseline c010628. This describes existing wire behavior, not agreement on future semantics. **No live Android synchronization until mobile_sync_ready is true and both sides approve.**

## Transport and discovery
GET /api/v1/capabilities is public, no credentials, no-store. Use HTTPS with normal certificate validation for mobile; current deployment remains localhost/SSH only. GET /health is not a compatibility handshake. Use Authorization: Bearer <server-token>, never playback credentials. App sessions currently do not expire unless revoked; login creates a new device session. No refresh/rotation contract yet (#6). Scope local state to server/account; stable deployment identity and generation not implemented (#4).

## Limits
All numbers below are bytes of UTF-8, not Unicode characters; metadata limit is compact serde_json serialization, request limit is raw request body. Batch by both count and bytes including envelope. Keys ASCII [A-Za-z0-9:._-], 1–256 bytes. No total collection limit in these endpoints.
| Resource | Mutations | Page | Metadata bytes | Request bytes |
|---|---:|---:|---:|---:|
| favourites | 100 | 200 | 8192 | 1048576 |
| profiles | 25 | 50 | 32768 | 1048576 |
| library | 10 | 2 | 8388608 | 10485760 |
| songs | 100 | 200 | 16384 | 2097152 |
Songs request limit is actually 2 MiB (corrects issue #1's preliminary 1 MiB). Library may return two 8 MiB records plus envelope; no enforced response byte ceiling. Push conflicts can return up to ten existing library records, roughly 80 MiB plus envelope even for a small request; clients should send one large playlist mutation at a time. These are planning estimates, not a hard guarantee. Response budgeting and streaming remain open. No 500-item truncation. Playlist max 10,000 occurrences and metadata byte limit; same song may repeat with distinct occurrence IDs.

## Records
GET /api/v1/{resource}/changes?after=0 returns changes, cursor, has_more. Each record contains key, kind, metadata object, deleted boolean, revision positive signed int64. Revisions are global within each resource journal, not contiguous per user. Cursor is last returned revision or unchanged after on empty page. Never infer gaps as missing items. Keep 64-bit integers without floating point conversion. List endpoint returns items,count,cursor,has_more; profiles list also returns selection (record or null) and excludes selection from items/count. Songs q is optional trimmed search of serialized metadata, max 512 bytes, not a journal filter. Lists can change while paging and are not deletion-aware bootstrap. Export is not a sync feed.
POST /api/v1/{resource}/sync requires changes array; each mutation key,kind,base_revision,deleted,metadata. All required, no null metadata, no duplicate keys. base_revision=0 only for new records. Unknown fields inside metadata are stored, not merged automatically. Deletion stores {} and retains tombstone; deleting absent key conflicts. Restore explicitly using tombstone revision. Kind immutable for existing key.
Validate entire batch before DB writes; invalid entry rejects whole request. Valid batch may mix applied/unchanged/conflict in input order; successful entries commit transactionally. Identical current content returns unchanged even with stale base revision; not an operation-ID replay guarantee if another edit intervenes. Conflict includes current record or null; keep both versions, never blindly overwrite. Empty batch succeeds. HTTP 200 does not mean every mutation applied.
Profiles: profile name nonblank <=256 bytes; selection key active, kind selection, never deleted, metadata.profile_key string (existing own active profile) or null. Deleting active profile journals implicit cleared selection. Favourites kind track/artist/album, live title nonblank <=512 bytes. Library kind playlist (name <=256 bytes, tracks array, unique nonempty id <=256 bytes per occurrence, title nonblank <=512 bytes), or preferences key settings, never deleted. Songs only youtube:VIDEO_ID, kind track; live youtube_id equals key suffix, title nonblank <=2048 bytes. Eleven ASCII video-ID chars [A-Za-z0-9_-]. These are current storage rules, not a provider identity contract.

## Client state machine (required for future integration)
1. Discover capabilities and verify account with /me. Stop if unsupported or not ready.
2. Keep durable local data, outbox, per-resource cursor and last known server revision. First pull all pages from zero BEFORE proposing uploads; reconcile existing local records without interpreting absence as deletion.
3. Apply each journal page and its cursor atomically in local storage. Replay of a page is safe by revision. Do not advance cursor on failed page; continue until has_more=false. Repeat later for concurrent writes.
4. Send pending mutations with known base revision; keep until durable acknowledgement. Lost response: retry exact mutation; conflicts require reconciliation, not automatic last-writer-wins. Never replace pull cursor with a push revision.
5. Pull after writes, including implicit selection changes. Whole-playlist CAS, preserve both conflicting versions; unknown metadata fields must survive edits.
6. Restore/reset protection pending #4: current server cannot detect stale generation. Journals/tombstones currently retained indefinitely, no automatic cursor expiry. Do not enable production client sync until generation is implemented.
7. 401: pause sync, reauthenticate without deleting local data; 403: stop prohibited operation; 413: reduce batch or report oversized individual item; 429: honor Retry-After if present, otherwise exponential backoff with jitter (auth throttle window 300 seconds); 400/415/422: fix input, no blind retry; 5xx/network: bounded retry, preserve outbox. Errors may be bare status or framework text; no stable JSON envelope or guaranteed Retry-After yet. 409 currently account conflict, not per-record sync conflict.

## Fixtures and testing
tests/fixtures/sync-example.json is a synthetic wire example, not a real account. Contract tests cover 601 favourites, paging, repeats, stale updates, replay and interrupted page replay. Durable client-side atomic cursor application, restore-generation tests, token-origin tests and actual end-to-end Android tests remain future work.
