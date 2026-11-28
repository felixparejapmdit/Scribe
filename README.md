# Scribe

Desktop application for faithful transcription of handwritten Tagalog letters. Scribe imports scanned PDFs and images, separates individual letters, builds a human-verified reference dataset (with Gemini as an optional, authorized "teacher"), trains a specialized handwriting model, and transcribes offline with that model in Rust.

**Status (2026-11-28):** all ten milestones are implemented and tested on synthetic data. Gates that need real letters, a Gemini key and authorization, or a second machine are still open; see [TASKS.md](TASKS.md). **No accuracy on real handwriting has been measured yet.**

## What it does

- **Import.** Folder preview (new files, duplicates, rejected files), validated non-destructive import (SHA-256, read-only originals), automatic letter-boundary proposals with reasons, and an editor to split, merge, move, reorder, rotate and crop, with undo.
- **Gemini reference (cloud, off by default).** Each batch needs explicit authorization and shows the destination, model, pages and estimated tokens. Raw output is stored as received; human corrections are separate revisions.
- **Review.** Side-by-side handwriting and transcript, highlighting of uncertain words and `[illegible]`, line bands synchronized with the text, manual (blind) transcription, and verified / corrected / rejected / ambiguous statuses.
- **Dataset.** Writer groups, labels and training permission per letter; permanent grouped train/val/test splits; immutable snapshots.
- **Models.** A checksum-verified registry. Graduation compares a candidate with Gemini and with the active model on identical held-out letters. Promotion needs an approver, and rollback is always available.
- **Local transcription.** A pure-Rust TrOCR runtime (candle), offline, with progress and cancellation.
- **Operations.** Exports (DOCX, PDF, TXT, JSON, library CSV), verified backup and restore, storage guardrails, search, and an access-restricted data folder.

## Repository

| Path | Contents |
|---|---|
| `crates/scribe-core` | Domain library: store, ingest, render, segment, edit, teacher, transcript, lines, dataset, metrics, models, infer, training, storage, export, backup |
| `app/` | Tauri 2 shell (`src-tauri/`) and React UI (`src/`) |
| `training/` | Python training, evaluation, parity and packaging tools ([training/README.md](training/README.md)) |
| `scripts/` | `fetch-pdfium.ps1` (checksum-pinned PDFium), `notices.py` (third-party notices) |
| `docs/` | Specifications; [ARCHITECTURE](docs/ARCHITECTURE.md), [RUST_INFERENCE](docs/RUST_INFERENCE.md), [RELEASE](docs/RELEASE.md) |

## Develop

Requirements: Rust (MSVC), Node 20+, Windows 11 with WebView2.

```
powershell -File scripts/fetch-pdfium.ps1
cd app && npm install && npm run tauri dev       # data folder: C:\ScribeData (set SCRIBE_DATA to override)
cargo test --workspace                           # 44 Rust tests, all on synthetic fixtures
python -m unittest discover -s training/tests    # metric definitions shared with Rust
```

Letters, databases, model weights, datasets and keys are never committed (see `.gitignore`). Never put private letters in issues or test fixtures.

Project documents: [PROJECT_DIRECTIVE.md](PROJECT_DIRECTIVE.md) (authoritative), [PROJECT_PLAN.md](PROJECT_PLAN.md), [TASKS.md](TASKS.md), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
