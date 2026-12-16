# Integration status
Server 0.8.9-alpha.6 / draft contract 0.4.5. Android initial baseline c010628; 0.9.0 handoff baseline 2ff5863. Live synchronization blocked.
| Issue | Status | Target |
|---|---|---|
| #1 | Draft API, discovery, server fixtures/tests committed; sync budget/rollback/errors verified in hardening.3; error schema CI and consolidated protocol added in hardening.4; awaiting re-review; overall acceptance pending | 0.8.4 |
| #2 | Server alpha.1 corrections independently verified; client candidate UI and playback guards pending | 0.8.5 |
| #3 | Initial history journal, deduplication, deletion, export and contract tests committed; Android v2 qualification independently verified; alpha.2 independently accepted; client migration/outbox pending | 0.8.6 |
| #4 | Restore and alpha.3 browser races independently verified; client reconciliation and overall approval pending | 0.8.7 |
| #5 | Proposal 4.1 independently accepted; Rust foundation and server route integration staged; dashboard quarantine and portable editors staged; lossless browser transport, reconciliation and explicit legacy conversion staged; OpenAPI/discovery and initial production-route tests committed; alpha.5 correction set independently accepted, 40 Rust tests and CI green; final automated coverage independently accepted at 729ea7b (42 Rust tests, CI 49866439815); real-browser smoke and separately approved deployment outstanding | 0.8.8 |
| #6 | Authentication/security proposal 2.1 independently accepted (31fec99, CI 49875641449); stage 1 independently verified at 060f99a (42 Rust tests and 3 CI jobs); alpha.6 API/discovery and legacy identity clarification staged; actual HTTP fixture/capture and lifecycle regressions committed; reviewed runtime accepted at 24ba789 (45 Rust, 96 boundary, 29 auth capture cases, CI 49929209767); deployment and client gates remain open | 0.8.9 |
No issue is closed merely by documenting it. Update this file and issue comments with commit, acceptance tests and deployment evidence. 0.9.0 isolated Android implementation authorized by user; see ANDROID_INTEGRATION_0.9.0.md. No real credentials, installed-server access or live data upload. No production exposure authorized.

Hardening.4: no production sync logic changes. Sync response cap and structured resource errors implemented and independently verified in hardening.3; automated error schema coverage now added. Auth errors/lifecycle, client crash recovery and other integration gates remain open.

Alpha.6 review 464892d: 45 Rust tests and opaque-ID correction verified; four overflow fixtures and three registration capture gaps corrected in follow-up. Follow-up 24ba789 independently accepted; exact-commit schema, Rust capture and Docker CI all green (49929209767). Operational and Android integration gates remain distinct.
