# Integration status
Server 0.8.7-alpha.2 / draft contract 0.4.2. Android baseline c010628. Live synchronization blocked.
| Issue | Status | Target |
|---|---|---|
| #1 | Draft API, discovery, server fixtures/tests committed; sync budget/rollback/errors verified in hardening.3; error schema CI and consolidated protocol added in hardening.4; awaiting re-review; overall acceptance pending | 0.8.4 |
| #2 | Server alpha.1 corrections independently verified; client candidate UI and playback guards pending | 0.8.5 |
| #3 | Initial history journal, deduplication, deletion, export and contract tests committed; Android v2 qualification independently verified; alpha.2 independently accepted; client migration/outbox pending | 0.8.6 |
| #4 | Restore independently verified; browser draft export/reset handling and guarded header matrix added; CI/re-review and client reconciliation pending | 0.8.7 |
| #5 | Open, taste/portable preferences | 0.8.8 |
| #6 | Open, mobile auth/security | 0.8.9 |
No issue is closed merely by documenting it. Update this file and issue comments with commit, acceptance tests and deployment evidence. Android may prepare isolated test adapters against fixtures, not upload live data. No production exposure authorized.

Hardening.4: no production sync logic changes. Sync response cap and structured resource errors implemented and independently verified in hardening.3; automated error schema coverage now added. Auth errors/lifecycle, client crash recovery and other integration gates remain open.
