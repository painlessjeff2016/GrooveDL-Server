# Integration status
Server 0.8.9-alpha.6 / draft contract 0.4.5. Android baseline c010628. Live synchronization blocked.
| Issue | Status | Target |
|---|---|---|
| #1 | Draft API, discovery, server fixtures/tests committed; sync budget/rollback/errors verified in hardening.3; error schema CI and consolidated protocol added in hardening.4; awaiting re-review; overall acceptance pending | 0.8.4 |
| #2 | Server alpha.1 corrections independently verified; client candidate UI and playback guards pending | 0.8.5 |
| #3 | Initial history journal, deduplication, deletion, export and contract tests committed; Android v2 qualification independently verified; alpha.2 independently accepted; client migration/outbox pending | 0.8.6 |
| #4 | Restore and alpha.3 browser races independently verified; client reconciliation and overall approval pending | 0.8.7 |
| #5 | Proposal 4.1 independently accepted; Rust foundation and server route integration staged; dashboard quarantine and portable editors staged; lossless browser transport, reconciliation and explicit legacy conversion staged; OpenAPI/discovery and initial production-route tests committed; alpha.5 correction set independently accepted, 40 Rust tests and CI green; final automated coverage independently accepted at 729ea7b (42 Rust tests, CI 49866439815); real-browser smoke and separately approved deployment outstanding | 0.8.8 |
| #6 | Authentication/security proposal 2.1 independently accepted (31fec99, CI 49875641449); stage 1 independently verified at 060f99a (42 Rust tests and 3 CI jobs); alpha.6 API/discovery and legacy identity clarification staged; actual HTTP fixture/capture and lifecycle regressions committed; exact-commit CI and independent review pending | 0.8.9 |
No issue is closed merely by documenting it. Update this file and issue comments with commit, acceptance tests and deployment evidence. Android may prepare isolated test adapters against fixtures, not upload live data. No production exposure authorized.

Hardening.4: no production sync logic changes. Sync response cap and structured resource errors implemented and independently verified in hardening.3; automated error schema coverage now added. Auth errors/lifecycle, client crash recovery and other integration gates remain open.

Alpha.6 review 464892d: 45 Rust tests and opaque-ID correction verified; four overflow fixtures and three registration capture gaps corrected in follow-up. Exact-commit schema, Rust capture and Docker CI plus independent review remain required.

Phase G candidate: route-scoped recovery no-store correction, actual HTTP status/header capture matrix and regression tests prepared separately from accepted pin 24ba789. Awaiting exact-commit CI, staging evidence and independent review. No runtime pin adoption, deployment or readiness change.


## Phase G accepted pin adoption (isolated only)

Independent [review 8092299981](https://github.com/painlessjeff2016/GrooveDL-Server/issues/1#issuecomment-8092299981) accepted the exact runtime/evidence candidate `fe5ed58d7b0b38e69e45e6a6bfd42eaeb43c11bb` for controlled adoption. The Android Phase G branch adopts that exact server SHA at [`9230cfb`](https://github.com/painlessjeff2016/groovedl-mobile/commit/9230cfb7259131444be6edd97ca36de41dbd309c), integrates the active-cache checks into its normal staging source, and retains historical A–F fixture/capture provenance at 24ba789. The immutable runtime pin is `fe5ed58d7b0b38e69e45e6a6bfd42eaeb43c11bb`, not the head of this documentation-only follow-up. Existing version, contract, dependencies, readiness and resource gates are unchanged. Candidate-only receipts remain historical; normal accepted-pin staging and affected regression results must be independently reviewed before moving to physical plan approval. No installed-host access, deployment, main merge, release, physical installation, real data or live sync is authorized.
