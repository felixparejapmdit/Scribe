# Scribe

Desktop application for faithful transcription of handwritten Tagalog letters. Scribe imports scanned PDFs and images, separates individual letters, builds a human-verified reference dataset (with Gemini as an optional, authorized "teacher"), trains a specialized handwriting model, and transcribes offline with that model in Rust.

**Status (2026-11-29):** milestones 1–10 are implemented and tested on synthetic data. The owner's [directive Amendment 1](PROJECT_DIRECTIVE.md) adds a pre-production training phase before any production deployment:

1. **Dataset preparation:** Antigravity Desktop drafts transcriptions and humans verify them.
2. **Model training:** a lightweight vision-language model is selected and fine-tuned until it reaches the near-100% target on unseen documents.
3. **Integration:** that validated model is embedded in an offline production build, kept separate from all training tools.

Milestones 11–15 cover this; see [PROJECT_PLAN.md](PROJECT_PLAN.md) and [TASKS.md](TASKS.md). M11 (Antigravity exchange) and M12 (separate production build) are built and tested on synthetic data. Every installer still embeds an unvalidated placeholder model, so none may be deployed yet. **No accuracy on real handwriting has been measured yet.**

**Owner clarification (2026-11-30):** the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation (PROJECT_DIRECTIVE.md, PROJECT_PLAN.md). Gemini is in both apps again (Option B, approved 2026-11-30), and the experimental English base model is offered only after opting in under **Settings**.

Two products come from this repository: **Scribe Studio** (pre-production: dataset, Antigravity and Gemini drafts, training, graduation) and **Scribe** (production: import, review, offline transcription with the embedded model, exports, backup; no cloud, dataset or training code).

## What it does

- **Import.** Folder preview (new files, duplicates, rejected files), validated non-destructive import (SHA-256, read-only originals), automatic letter-boundary proposals with reasons, automatic straightening of tilted or angled photos, and an editor to split, merge, move, reorder, rotate, crop and straighten, with undo.
- **Antigravity exchange (Studio, cloud, off by default).** After a recorded authorization, approved letters are exported to a private folder (page and line images, manifest, instructions) for Antigravity Desktop. The `transcripts.json` it writes is imported as raw drafts with provenance.
- **Gemini transcription (both apps until Phase 5, cloud, off by default).** The working transcription engine until a trained model passes evaluation. Each batch needs explicit authorization and shows the destination, model, pages and estimated tokens. Gemini is offered on every approved letter, also when drafts exist. Raw output is stored as received; human corrections are separate revisions.
- **Review.** Side-by-side handwriting and transcript, highlighting of uncertain words and `[illegible]`, line bands synchronized with the text, manual (blind) transcription, and verified / corrected / rejected / ambiguous statuses.
- **Dataset.** Writer groups, labels and training permission per letter; permanent grouped train/val/test splits; immutable snapshots.
- **Models.** A checksum-verified registry. Graduation compares a candidate with Gemini and with the active model on identical held-out letters. Promotion needs an approver, and rollback is always available.
- **Local transcription (experimental, opt-in under Settings).** A pure-Rust TrOCR runtime (candle), offline, with progress and cancellation. The installer embeds the model it transcribes with. In pre-production builds that is a placeholder, Microsoft's unmodified `trocr-base-handwritten` (MIT, about 1.3 GB). It is not trained on your letters, runs only in experimental mode, and has no measured accuracy on Tagalog handwriting. A production build will embed only a fine-tuned model that has passed graduation (M15).
- **Operations.** Exports (DOCX, PDF, TXT, JSON, library CSV), verified backup and restore, storage guardrails, search, and an access-restricted data folder.

## Repository

| Path | Contents |
|---|---|
| `crates/scribe-core` | Domain library: store, ingest, render, segment, edit, teacher, exchange, transcript, lines, dataset, metrics, models, infer, training, storage, export, backup |
| `app/` | Tauri 2 shell (`src-tauri/`) and React UI (`src/`) |
| `training/` | Python training, evaluation, parity and packaging tools, and `fetch_models.py` ([training/README.md](training/README.md)) |
| `model-manifests/` | Pinned model sources: exact commit, licence and per-file checksums ([README](model-manifests/README.md)) |
| `.githooks/` | Commit and push guard ([docs/REPOSITORY.md](docs/REPOSITORY.md)) |
| `scripts/` | `fetch-pdfium.ps1` (checksum-pinned PDFium), `notices.py` (third-party notices) |
| `docs/` | Specifications; [ARCHITECTURE](docs/ARCHITECTURE.md), [RUST_INFERENCE](docs/RUST_INFERENCE.md), [RELEASE](docs/RELEASE.md) |

## Develop

Requirements (Windows 11, which includes WebView2):

- Rust 1.90 or newer with the MSVC toolchain (Visual Studio Build Tools, "Desktop development with C++")
- Node.js 20.19+ or 22.12+ (required by Vite 8)
- Git; Python 3.11 only for the metric tests and for training

Run the app, starting in the repository root (PowerShell; the commands are on separate lines because Windows PowerShell 5.1 does not support `&&`):

```powershell
git config core.hooksPath .githooks                                            # once: guard against committing models, letters or secrets
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-pdfium.ps1   # once: checksum-pinned PDFium
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-model.ps1    # once: built-in model, ~1.3 GB, checksum-pinned
cd app
npm ci
npm run tauri dev     # opens Scribe Studio; data folder C:\ScribeData (set SCRIBE_DATA to use another)
npm run production:dev   # or: the production app (Gemini and offline review; no Antigravity, dataset or training tools)
```

Tests, from the repository root (in a second terminal while the app runs):

```powershell
cargo test --workspace                           # 64 Rust tests (Studio build), all on synthetic fixtures
cargo test --workspace --no-default-features --features gemini   # the production build until Phase 5 (45 tests)
cargo test --workspace --no-default-features     # the Phase 5 offline target (37 tests, incl. its no-network check)
cargo clippy --workspace --all-targets
python -m unittest discover -s training/tests    # metric definitions shared with Rust (LoRA tests run in training/.venv)
cd app
npm run e2e          # Playwright end-to-end tests of both apps (6 production + 10 Studio), synthetic letters only
```

The end-to-end tests build each app in debug mode, start it with its own temporary data folder, APPDATA and WebView2 profile (your library and a running Scribe are never touched), and drive its window over the WebView2 DevTools protocol. Native file dialogs are answered by the test, and Gemini is a local stand-in, so nothing leaves the computer. No browser download is needed.

- **Installers:** see [docs/RELEASE.md](docs/RELEASE.md). In `app`, `npm run production:build` produces `target\release\bundle\nsis\Scribe_<version>_x64-setup.exe` (production) and `npx tauri build` produces `Scribe Studio_<version>_x64-setup.exe`.
- **Gemini (optional, pre-production only):** Scribe works without a key. To get Gemini reference drafts, paste an API key under **Settings**. It is stored in Windows Credential Manager. The `GEMINI_API_KEY` environment variable also works. Every batch still needs explicit authorization. Antigravity Desktop is the primary dataset tool under Amendment 1 (exchange planned in M11).
- **Models, data and secrets stay out of git** ([docs/REPOSITORY.md](docs/REPOSITORY.md)). `fetch-model.ps1` stages the embedded model in `third_party/` (ignored) for the installer. Training models come from the shared model cache via `training/fetch_models.py` and `model-manifests/`. Trained models, datasets and letters are backed up with Scribe's backup, never committed, and Git LFS is not used.
- **Training (optional, NVIDIA GPU):** see [training/README.md](training/README.md).

Letters, databases, model weights, datasets and keys are never committed (see `.gitignore`). Never put private letters in issues or test fixtures.

Project documents: [PROJECT_DIRECTIVE.md](PROJECT_DIRECTIVE.md) (authoritative), [PROJECT_PLAN.md](PROJECT_PLAN.md), [TASKS.md](TASKS.md), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
