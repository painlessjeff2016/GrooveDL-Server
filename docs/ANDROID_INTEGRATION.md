# Android integration — draft
Read SYNC_PROTOCOL.md, openapi.yaml and capabilities.json. Server is source of truth for transport; Android owns playback, local persistence and Daily Mix scoring. Keep local data usable offline. Do not modify Android from server work or server from Android work.
Current Android Row(kind,id) uses canonical Tido IDs; YouTube IDs are not playable IDs. Do not map using title alone, do not upload provider tokens or expiring stream URLs. Provider identity #2 is pending. /songs currently YouTube-only.
Android LibraryStore and SavedPlaylists cap collections/playlist tracks at 500; remove truncation safely before sync, migrate existing data with tests. Server supports 10,000 occurrences subject to bytes. Distinguish occurrence ID from recording ID.
Listening history #3: stable event IDs and durable outbox will be required; never fabricate measured events from legacy recents. Named server profiles are not derived Daily Mix taste; #5 pending. Quality enum mismatch is unresolved. Keep audio routing, queue, updater and credentials local.
Independent Keystore server secret, origin-scoped client, HTTPS, no authorization redirects, no trust-all. Re-login or account switch must preserve data without cross-account uploads. #4/#6 pending. Gate all live sync on capabilities and explicit owner approval.

## 0.8.5
See MEDIA_IDENTITY.md. Explicit mapping overlay available; never interpret imported ID as Tido ID or user-confirmed mapping as verified availability. Candidate selection and live sync remain gated.

## 0.8.8 proposal
See TASTE_PREFERENCES.md and taste-preferences-v1.schema.json for proposed named-profile and portable preference metadata. Not active wire validation; review issue #5 before implementation.

## 0.9.0 handoff (current)
The historical notes above describe earlier milestones. For current scope, accepted server baseline, staged implementation and gates, use [ANDROID_INTEGRATION_0.9.0.md](ANDROID_INTEGRATION_0.9.0.md). Contract 0.4.5-draft / alpha.6 runtime independently accepted; no live sync or production deployment.
