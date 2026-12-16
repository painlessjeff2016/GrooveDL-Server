# Sync protocol — draft 0.4.3
Current server contract, incorporating hardening.1–4. Android baseline c010628. This describes existing wire behavior, not agreement on future semantics. **No live Android synchronization until mobile_sync_ready is true and both sides approve.**

## Transport and discovery
GET /api/v1/capabilities is public, no credentials, no-store. Use HTTPS with normal certificate validation for mobile; current deployment remains localhost/SSH only. GET /health is not a compatibility handshake. Use Authorization: Bearer <server-token>, never playback credentials. App sessions currently do not expire unless revoked; login creates a new device session. No refresh/rotation contract yet (#6). Scope local state to server/account; deployment and generation headers required on all sync requests; see DATASET_GENERATION.md.

## Limits
All numbers below are bytes of UTF-8, not Unicode characters; metadata limit is compact serde_json serialization, request limit is raw request body. Batch by both count and bytes including envelope. Keys ASCII [A-Za-z0-9:._-], 1–256 bytes. No total collection limit in these endpoints.
| Resource | Mutations | Page | Metadata bytes | Request bytes |
|---|---:|---:|---:|---:|
| favourites | 100 | 200 | 8192 | 1048576 |
| profiles | 25 | 50 | 32768 | 1048576 |
| library | 10 | 2 | 8388608 | 10485760 |
| songs | 100 | 200 | 16384 | 2097152 |
All four synchronization resources enforce a 20 MiB (20,971,520 bytes) serialized JSON response ceiling including envelope. Valid record pages fit under this ceiling; no records or conflict acknowledgements are truncated. Push responses are serialized and checked before committing; a budget failure returns HTTP 507 and rolls back the entire batch. Large conflict batches may be split and retried with the same base revisions. A single mutation that still receives 507, or any pull/list 507, requires operator intervention; keep the outbox and cursor unchanged and do not loop or skip the record. This is a response-byte bound, not a process-memory ceiling. No 500-item truncation. Playlist max 10,000 occurrences and metadata byte limit; same song may repeat with distinct occurrence IDs.

## Records
GET /api/v1/{resource}/changes?after=0 returns changes, cursor, has_more. Each record contains key, kind, metadata object, deleted boolean, revision positive signed int64. Revisions are global within each resource journal, not contiguous per user. Cursor is last returned revision or unchanged after on empty page. Never infer gaps as missing items. Keep signed 64-bit integers without floating point conversion. Revision, base_revision, cursor, and count use exact integer tokens, nonnegative and at most 9223372036854775807 (revision positive). Standard format:int64 and x-int64 are documented; use lossless decoding, Android Long. Metadata remains opaque. Nonblank fields follow Rust Unicode White_Space, including U+0085 but excluding U+FEFF. List endpoint returns items,count,cursor,has_more; profiles list also returns selection (record or null) and excludes selection from items/count. Songs q is optional trimmed search of serialized metadata, max 512 bytes, not a journal filter. Lists can change while paging and are not deletion-aware bootstrap. Export is not a sync feed.
POST /api/v1/{resource}/sync requires changes array; each mutation key,kind,base_revision,deleted,metadata. All required, no null metadata, no duplicate keys. base_revision=0 only for new records. Unknown fields inside metadata are stored, not merged automatically. Deletion stores {} and retains tombstone; deleting absent key conflicts. Restore explicitly using tombstone revision. Kind immutable for existing key.
Validate entire batch before DB writes; invalid entry rejects whole request. Valid batch may mix applied/unchanged/conflict in input order; successful entries commit transactionally. Identical current content returns unchanged even with stale base revision; not an operation-ID replay guarantee if another edit intervenes. Conflict includes current record or null; keep both versions, never blindly overwrite. Empty batch succeeds. HTTP 200 does not mean every mutation applied.
Profiles: profile name nonblank <=256 bytes; selection key active, kind selection, never deleted, metadata.profile_key string (existing own active profile) or null. Deleting active profile journals implicit cleared selection. Favourites kind track/artist/album, live title nonblank <=512 bytes. Library kind playlist (name <=256 bytes, tracks array, unique nonempty id <=256 bytes per occurrence, title nonblank <=512 bytes), or preferences key settings, never deleted. Songs only youtube:VIDEO_ID, kind track; live youtube_id equals key suffix, title nonblank <=2048 bytes. Eleven ASCII video-ID chars [A-Za-z0-9_-]. These are current storage rules, not a provider identity contract.

## Client state machine (required for future integration)
1. Discover capabilities and verify account with /me. Stop if unsupported or not ready.
2. Keep durable local data, outbox, per-resource cursor and last known server revision. First pull all pages from zero BEFORE proposing uploads; reconcile existing local records without interpreting absence as deletion.
3. Apply each journal page and its cursor atomically in local storage. Replay of a page is safe by revision. Do not advance cursor on failed page; continue until has_more=false. Repeat later for concurrent writes.
4. Send pending mutations with known base revision; keep until durable acknowledgement. Lost response: retry exact mutation; conflicts require reconciliation, not automatic last-writer-wins. Never replace pull cursor with a push revision.
5. Pull after writes, including implicit selection changes. Whole-playlist CAS, preserve both conflicting versions; unknown metadata fields must survive edits.
6. Restore/reset protection: pin dataset identity and stop on reset_required; follow staged re-bootstrap and reconciliation in DATASET_GENERATION.md. Journals/tombstones retained indefinitely within generation; no automatic cursor expiry. Live sync remains gated.
7. Handle errors according to the following section; never advance cursor or discard pending writes on failure.

## Errors and retry
The four sync resources return JSON {error:{code,message}} on errors, including extractor failures. This does not apply to auth/import/backup routes; those may still return bare status or framework text. The discovery field structured_error_scope is sync_resources_only.
- 400/415/422: fix request; no blind retry.
- 401: pause synchronization and reauthenticate; preserve local data.
- 403: stop forbidden operation.
- 413: reduce batch size; if one item is too large, report it.
- 429: honor Retry-After when present; otherwise bounded exponential backoff with jitter. Auth throttle window is 300 seconds; no guaranteed header.
- 507 on push: all mutations rolled back before commit; split batch and retry with same base revisions. If a single mutation still fails, stop and request operator assistance. 507 on list/pull: stop and seek operator assistance; do not advance cursor or skip data.
- Other 5xx/network: bounded retry and preserve outbox; response loss after commit remains possible and must be reconciled using normal retry/conflict rules.
- 409 reset_required freezes sync; see DATASET_GENERATION.md. 409 is not a per-item sync conflict. Successful sync requests report conflicts in the HTTP 200 results array.

## Fixtures and testing
tests/fixtures/sync-example.json is a synthetic wire example, not a real account. Contract tests cover large collections, paging, repeats, stale updates, replay, rollback and executable auth fixtures. CI validates captured synthetic success and error responses against status-specific OpenAPI schemas, checks response content type and byte limits for sync resources, and checks raw i64 tokens before schema validation. Auth errors are excluded from structured-error schema validation. Durable client-side atomic cursor application, full restore-script and client reconciliation tests, token-origin tests and actual end-to-end Android tests remain future work.

## Mobile authentication baseline
App auth requests use Axum's default 2 MiB JSON limit. Username is ASCII 3–64 bytes, matched exactly (no trim or lowercase normalization); login throttle groups ASCII-lowercase names. Password 12–256 UTF-8 bytes, device nonblank <=128 bytes. Device list includes own app and browser sessions; expires_at Unix seconds or null, timestamps SQLite UTC text. DELETE /devices/{id} returns 404 for absent, already revoked or foreign IDs. POST /logout returns 401 on repeated use of revoked token. Revoke-others and inactive cleanup are supported own-account operations. 429 may also indicate password worker saturation. No new token lifecycle policy or deployment approval yet (#6).

## Media identity extension
See MEDIA_IDENTITY.md for independent mapping journal and structured mapping errors. The existing structured_error_scope describes the four original sync resources; mapping routes also use the same envelope and response budget. No live sync authorization.

## Listening history extension
See LISTENING_HISTORY.md for independent journal, immutable events, deduplication and deletion. History endpoints use structured sync errors and the 20 MiB response budget. Live sync remains gated.

## Proposed taste and preferences extension
TASTE_PREFERENCES.md describes the pending #5 proposal, not current API behavior. Existing flexible metadata storage and discovery remain unchanged pending agreement.

## 0.4.4 draft / 0.8.8-alpha.4
Taste preferences proposal 4.1 is implemented in a gated alpha candidate. See TASTE_PREFERENCES.md and TASTE_IMPLEMENTATION.md. Read unions include quarantined markers with null metadata; writes never accept markers. POST /api/v1/taste/sanitize and GET /api/v1/export require exact stable account assertion for both bearer and cookie, plus pinned dataset headers. Export format v2 is active-only and incomplete for quarantined records. Profile/settings conversion uses explicit convert_legacy:true with exact revision and preservation checks. No live sync or deployment approval. The previous 0.4.3 contract is superseded only for isolated alpha testing.

Alpha.5 correction: new profile/preferences records require schema_version:1 and full authoring validation. Existing legacy records remain editable/convertible, but cannot be duplicated as new legacy records. Opaque literal objects, including keys resembling internal serde number tags, must retain their JSON type; exact numeric parsing applies only to lexical number tokens.

0.8.9-alpha.6 / 0.4.5-draft: AUTH_SECURITY.md proposal 2.1 defines structured auth, request precedence, session kind and expiry, retry guidance and client fencing. Login preserves opaque existing user ID, registration creates UUIDv4, each new device session UUIDv4. No migration. mobile_sync_ready=false. No deployment approved.
