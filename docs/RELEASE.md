# Release procedure and gates

A release is production-ready only when every gate below passes (directive §15 and Amendment 1). Status is recorded in TASKS.md.

**Amendment 1 (2026-11-29):** the production application is deployed only after its embedded model passes the accuracy, performance, reliability and integration gates. The separate production build exists (M12), but until M15 (embedding the validated model) is done, every installer built from this repository embeds Microsoft's base model as an unvalidated placeholder and must not be deployed to end users.

## Build

From the repository root, in PowerShell (one command per line; Windows PowerShell 5.1 has no `&&`):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1   # checksum-pinned PDFium chromium/8125 + licences
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-model.ps1    # embedded model placeholder (~1.3 GB); M15 stages the graduated model instead
python scripts/notices.py                         # regenerate THIRD_PARTY_NOTICES.md (review flagged licences)
cargo test --workspace                            # Studio build
cargo test --workspace --no-default-features --features gemini   # production build until Phase 5 (Gemini is its working engine)
cargo test --workspace --no-default-features      # Phase 5 target (m12_production: no network code, offline workflow)
cargo clippy --workspace --all-targets
python -m unittest discover -s training/tests
cd app
npm ci
npm run production:build                          # Scribe (production) -> target\release\bundle\nsis\Scribe_<version>_x64-setup.exe
npx tauri build                                   # Scribe Studio (pre-production tools; never distributed to end users)
```

The production build is `scribe-app` without its default `studio` feature, with the UI built in `production-app` mode and `tauri.production.conf.json` merged over the base config. Both builds write `target\release\scribe-app.exe`, so build the one you distribute last, or copy each installer away before building the other.

The installer is per-user NSIS. It contains `scribe-app.exe`, `pdfium.dll`, `licenses/`, `THIRD_PARTY_NOTICES.md` and the embedded model in `models/builtin/` (weights plus `model.json` checksums). It contains nothing else: no test data, credentials or Python. A production installer embeds only the graduated, approved model, never a model trained on letters that its recipients may not see. Release builds contain no project, data or letter paths, and the dev-checkout fallbacks exist only in debug builds. Like any Rust binary, the executable does contain the source locations of third-party crates and the standard library, under the build account's `.cargo\registry` and `.rustup` folders. That means the build account's user name appears in it, so build from a neutral account if that matters. (2026-11-29 check: 478 such strings, all under `.cargo\registry` or `.rustup`, and none from the project.)

## Gates

| # | Gate | How to check |
|---|---|---|
| 1 | Automated tests | `cargo test --workspace` (Rust, including the end-to-end test `m10_e2e`), `cargo test --workspace --no-default-features`, the Python metric tests, and `npm run e2e` in `app` (Playwright, both apps' real executables) all pass |
| 2 | Offline operation | Local transcription runs with cloud transcription disabled and no network (asserted in `m10_e2e`; repeat by hand with the network off) |
| 3 | Clean-machine install | On a Windows 11 machine or VM that has never had Rust, Node or Python: install, import a PDF, view pages, back up, restore, uninstall. Confirm the data folder is kept on uninstall |
| 4 | Graduated embedded model | The model embedded in the installer has a **passing** graduation report on independent, previously unseen, human-verified documents against the owner-set thresholds (near-100% target), is approved by an administrator, and its embedded files match the report's checksums |
| 4a | Production separation | Until Phase 5 the production build keeps Gemini by owner decision (Option B, 2026-11-30), and has no Antigravity, dataset or training code. For the Phase 5 release: `cargo test --workspace --no-default-features` passes (m12_production: no HTTP, TLS or credential crate in the dependency graph; offline production workflow), the released `scribe-app.exe` contains no `generativelanguage.googleapis.com`, `x-goog-api-key`, `gemini-api-key`, `train.py` or Studio command names (`exchange_export`, `start_training`), and it transcribes with networking disabled |
| 4b | Performance and reliability | Latency per page, peak RAM and disk within the agreed budget on the target machine; batch transcription of the test set completes without errors |
| 5 | Runtime parity | `training/parity.py` on the release candidate model: disagreement CER ≤ 1% |
| 6 | Backup and restore | Back up to another drive, restore into an empty folder, open it, compare letters and transcripts |
| 7 | Licences | `THIRD_PARTY_NOTICES.md` regenerated and reviewed; PDFium licences bundled |
| 8 | Owner sign-off | Recorded in TASKS.md with date and name |

## Embedding and distributing a model

The installer embeds the model staged in `third_party/trocr-base-handwritten/`. For a production release, M15 replaces the placeholder there with the graduated model package and re-verifies its checksums. In Scribe Studio, a candidate under evaluation can be added without reinstalling: copy the exported package folder (`model.json` + files) to the workstation and use **Models → Register model package**. Every file is checked against `model.json`. The model then needs graduation and approval before it transcribes anything by default.

## Rollback

- **Model:** use **Models → Roll back to previous model**. Earlier approved models stay in the registry.
- **Application:** reinstall the previous installer. The database migrates forward only, so restore the backup taken before the upgrade if needed.
