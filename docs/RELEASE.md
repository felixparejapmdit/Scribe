# Release procedure and gates

A release is production-ready only when every gate below passes (directive §15). Status as of 2026-11-28 is recorded in TASKS.md.

## Build

From the repository root, in PowerShell (one command per line; Windows PowerShell 5.1 has no `&&`):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1   # checksum-pinned PDFium chromium/8125 + licences
python scripts/notices.py                         # regenerate THIRD_PARTY_NOTICES.md (review flagged licences)
cargo test --workspace
cargo clippy --workspace --all-targets
python -m unittest discover -s training/tests
cd app
npm ci
npx tauri build                                   # -> target\release\bundle\nsis\Scribe_<version>_x64-setup.exe
```

The installer is per-user NSIS. It contains `scribe-app.exe`, `pdfium.dll`, `licenses/` and `THIRD_PARTY_NOTICES.md`, and nothing else: no model weights, test data, credentials or Python. Release builds contain no project, data or letter paths, and the dev-checkout fallbacks exist only in debug builds. Like any Rust binary, the executable does contain the source locations of third-party crates and the standard library, under the build account's `.cargo\registry` and `.rustup` folders. That means the build account's user name appears in it, so build from a neutral account if that matters. (2026-11-29 check: 478 such strings, all under `.cargo\registry` or `.rustup`, and none from the project.)

## Gates

| # | Gate | How to check |
|---|---|---|
| 1 | Automated tests | `cargo test --workspace` (Rust, including the end-to-end test `m10_e2e`) and the Python metric tests all pass |
| 2 | Offline operation | Local transcription runs with cloud transcription disabled and no network (asserted in `m10_e2e`; repeat by hand with the network off) |
| 3 | Clean-machine install | On a Windows 11 machine or VM that has never had Rust, Node or Python: install, import a PDF, view pages, back up, restore, uninstall. Confirm the data folder is kept on uninstall |
| 4 | Graduated model | A model package with a **passing** graduation report on human-verified held-out letters, including the Gemini baseline, approved by an administrator |
| 5 | Runtime parity | `training/parity.py` on the release candidate model: disagreement CER ≤ 1% |
| 6 | Backup and restore | Back up to another drive, restore into an empty folder, open it, compare letters and transcripts |
| 7 | Licences | `THIRD_PARTY_NOTICES.md` regenerated and reviewed; PDFium licences bundled |
| 8 | Owner sign-off | Recorded in TASKS.md with date and name |

## Distributing a model

Models are not in the installer. Copy the exported package folder (`model.json` + files) to the workstation and use **Models → Register model package**. Every file is checked against `model.json`. The model then needs graduation and approval before it transcribes anything by default.

## Rollback

- **Model:** use **Models → Roll back to previous model**. Earlier approved models stay in the registry.
- **Application:** reinstall the previous installer. The database migrates forward only, so restore the backup taken before the upgrade if needed.
