# Release procedure and gates

A release is production-ready only when every gate below passes (directive §15 and Amendment 1). Status is recorded in TASKS.md.

**Amendment 1 (2026-11-29):** the production application is deployed only after its embedded model passes the accuracy, performance, reliability and integration gates. Until M12 (separate production build) and M15 (embedding the validated model) are done, every installer built from this repository is a **pre-production build**. It embeds Microsoft's base model as an unvalidated placeholder and must not be deployed to end users.

## Build

From the repository root, in PowerShell (one command per line; Windows PowerShell 5.1 has no `&&`):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1   # checksum-pinned PDFium chromium/8125 + licences
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-model.ps1    # embedded model placeholder (~1.3 GB); M15 stages the graduated model instead
python scripts/notices.py                         # regenerate THIRD_PARTY_NOTICES.md (review flagged licences)
cargo test --workspace
cargo clippy --workspace --all-targets
python -m unittest discover -s training/tests
cd app
npm ci
npx tauri build                                   # -> target\release\bundle\nsis\Scribe_<version>_x64-setup.exe
```

The installer is per-user NSIS. It contains `scribe-app.exe`, `pdfium.dll`, `licenses/`, `THIRD_PARTY_NOTICES.md` and the embedded model in `models/builtin/` (weights plus `model.json` checksums). It contains nothing else: no test data, credentials or Python. A production installer embeds only the graduated, approved model, never a model trained on letters that its recipients may not see. Release builds contain no project, data or letter paths, and the dev-checkout fallbacks exist only in debug builds. Like any Rust binary, the executable does contain the source locations of third-party crates and the standard library, under the build account's `.cargo\registry` and `.rustup` folders. That means the build account's user name appears in it, so build from a neutral account if that matters. (2026-11-29 check: 478 such strings, all under `.cargo\registry` or `.rustup`, and none from the project.)

## Gates

| # | Gate | How to check |
|---|---|---|
| 1 | Automated tests | `cargo test --workspace` (Rust, including the end-to-end test `m10_e2e`) and the Python metric tests all pass |
| 2 | Offline operation | Local transcription runs with cloud transcription disabled and no network (asserted in `m10_e2e`; repeat by hand with the network off) |
| 3 | Clean-machine install | On a Windows 11 machine or VM that has never had Rust, Node or Python: install, import a PDF, view pages, back up, restore, uninstall. Confirm the data folder is kept on uninstall |
| 4 | Graduated embedded model | The model embedded in the installer has a **passing** graduation report on independent, previously unseen, human-verified documents against the owner-set thresholds (near-100% target), is approved by an administrator, and its embedded files match the report's checksums |
| 4a | Production separation | The production build contains no teacher, Antigravity exchange, training or network code (M12), and transcribes with networking disabled |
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
