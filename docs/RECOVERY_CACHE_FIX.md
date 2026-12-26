# Phase G recovery cache correction candidate (historical evidence)

**Adoption update:** the exact candidate was independently accepted in [review 8092299981](https://github.com/painlessjeff2016/GrooveDL-Server/issues/1#issuecomment-8092299981) and adopted for isolated Phase G by Android commit [`9230cfb`](https://github.com/painlessjeff2016/groovedl-mobile/commit/9230cfb7259131444be6edd97ca36de41dbd309c). The text below preserves the original pre-adoption instructions/evidence. For new runs use the normal tracked Android Phase G staging harness against immutable server `fe5ed58d7b0b38e69e45e6a6bfd42eaeb43c11bb`; do not rerun this historical candidate adapter to infer normal staging acceptance. Staging and physical/real-data gates remain separate.

Accepted server pin remains `24ba7894049c2684775121bd0989be40372f3b49`.
This branch is a separately reviewed candidate, not pin adoption or deployment.
Package/contract versions and `mobile_sync_ready=false` are unchanged.

The runtime change is a response layer on the existing recovery route only. It
sets exactly one `Cache-Control: no-store` after GET/HEAD success, 401, 409,
storage failure 500 and method fallback 405. Existing credentials, precedence,
empty error bodies, cookie/session policy and dataset-header exemptions remain
unchanged. Other routes keep their own cache policy. No caching proxy repair,
new authentication envelope, migration or capability is introduced.

`tests/fixtures/recovery-cache.json` drives real loopback HTTP over the same
merged recovery/auth routers as production. Tests include bearer/browser kinds,
expiry/revocation, duplicate/mixed credentials, account mismatch/duplicates,
conditional cache validators, HEAD, unsupported methods and closed storage.
A separate test covers non-UTF8 account assertions and unrelated-route policy.
Contract CI requires each actual capture and validates its no-store header,
status-specific schema or intentionally empty body. Negative schema checks reject
missing/unsafe cache values. No new libraries or dependency upgrades are needed.

For an isolated candidate-only Docker/HTTPS/browser rehearsal, use accepted
Android G preparation at `4a181ea91a9bb68a40d3ee15359ae26a14948989` and its
existing workspace-local browser/NSS prerequisites:

```sh
python3 tools/rehearse_recovery_cache.py --android-source /path/to/groovedl-mobile --candidate-commit FULL_CANDIDATE_SHA --certutil /path/to/local/certutil --playwright-root /path/to/local/playwright --confirm-local-candidate-not-adopted
```

The adapter verifies both clean source SHAs and a local Unix Docker context. It
makes private copies of the accepted Android image/rehearsal tools with explicit
candidate-test pins and records their hashes, accepted pin and candidate SHA.
**Tracked Android files/pins are never edited.** It builds the candidate with the
accepted lock and immutable image bases, then requires backend no-store without
header injection. The TLS preflight matrix exercises 200/401/409/405/500 and
HEAD. A synthetic devices-table rename injects storage failure before browser
work begins; it is restored immediately and identity/session recovery checked.
The existing nine real Firefox cases, backup/restore and privacy/cleanup checks
then run, plus default-cache repeated-recovery and cross-account cache rejection
cases. Backend request counters prove these browser fetches make actual round trips
and cannot reuse an earlier account response. Empty recovery error/HEAD bodies are checked separately, not parsed as
JSON. All other accepted response-schema checks remain in place.

Receipts explicitly say candidate-only/not-adopted. Local fixture CA remains
confined to disposable browser profiles; Android/system trust is unchanged.
Independent review must explicitly accept and adopt a new runtime pin before the
normal accepted-pin staging flow can become green. Real-data recovery limitations,
physical device/private-TLS approval and all live/deployment gates remain.
