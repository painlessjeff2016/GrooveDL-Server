# Controlled local deployment checklist — 0.8.8-alpha.5

**Status: not authorization to deploy.** Review final regression commit and obtain green exact-commit CI first. Keep issue #5 open, Android unchanged, mobile_sync_ready false. No remote/public exposure. This checklist assumes existing localhost Docker Compose installation on port 8788; verify actual configuration.

## Before changing anything
- Confirm exact approved commit and review, clean working tree, current running image/version and compose configuration. Record database and dataset identity paths. Do not print secrets or export raw sensitive metadata.
- Back up with the documented scripts/backup.sh procedure and verify the SQLite snapshot integrity in a private location. Save deployment configuration and the prior image/commit separately. Treat snapshots as confidential, including historical quarantined values.
- Stop writes during backup and upgrade; use isolated disposable synthetic data for acceptance tests. Do not sanitize real records as a smoke test.
- Confirm service remains bound to loopback, setup token removed, no unexpected published port or reverse proxy. Remote exposure awaits #6.

## After explicit operator approval
1. Pull the approved commit, verify its SHA, rebuild and start using docker compose up --build -d. No Android deployment.
2. Check docker compose ps, bounded logs (do not share secrets), and curl http://localhost:8788/health. Expect 0.8.8-alpha.5.
3. Check /api/v1/capabilities: draft 0.4.4, mobile_sync_ready=false, all blocking issues retained. Check dataset identity unchanged for ordinary upgrade.
4. Use two disposable test accounts in an isolated instance: verify login, new v1 profiles/settings, legacy conversion preview/confirmation, conflicting edits, logout and account switching. Verify no cross-account results.
5. Synthetic quarantine scenario: verify all list/journal/conflict markers; sanitize only synthetic eligible records; export v2; check revision/cursor continuity, no reserved values or raw metadata, no ordinary overwrite. Confirm blocked draft export retains draft and stale account download never starts.
6. Record results, exact image/commit and date on #5. Review failures before any further rollout.

## Rollback
Stop writes. If no data migration or incompatible writes occurred, return to prior pinned image/commit after reviewing compatibility. Otherwise restore verified snapshot using documented offline restore script, which rotates dataset generation; never manually preserve old generation across restore. Confirm health, capabilities and dataset fencing before reconnecting. A pre-quarantine server could expose historical metadata: keep it local and do not export from it. Do not treat rollback as credential deletion. No live sync approval follows from successful smoke tests.
