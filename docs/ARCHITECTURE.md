# Desktop architecture

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine. Milestone 1 found no existing Rust application, so Scribe is built fresh (see PROJECT_PLAN.md).

Scribe is a Tauri 2 desktop application. The Rust backend owns all data, PDF handling and local inference (candle; see RUST_INFERENCE.md). The React UI talks to it only through typed Tauri commands and a read-only `scribe://` image protocol. There is no HTTP server. Ordinary operation is offline; only explicitly authorized teacher requests (M3), in the pre-production build, use the network.

## Pre-production and production builds (directive Amendment 1)

The AI training environment and the production application are separate. Both are built from this one codebase. The production build leaves out the pre-production modules at compile time (M12), so the code does not exist there, rather than being hidden.

How (M12, built; Option B 2026-11-30): the `gemini` cargo feature of `scribe-core` and `scribe-app` compiles in `teacher` and `gemini_cmds` plus the `ureq`, `base64` and `keyring` crates. The `studio` feature (on by default) adds `exchange`, `dataset`, `training`, `models::registry` and `studio_cmds`. Until Phase 5 the production build is `--no-default-features --features gemini`: Gemini is its working engine (owner clarification, 2026-11-30), its `models::verify` and `models::active` accept only the embedded model, and the experimental base model is offered only after opting in. In Phase 5 it becomes `--no-default-features`, with no network or credential code, which `tests/m12_production.rs` checks today. The production UI is built with `vite --mode production-app` (`__STUDIO__` false, `__GEMINI__` true; Phase 5 uses `--mode production-offline`), so the Dataset and Models views and the Antigravity dialogs are dropped from the bundle. `app/src-tauri/tauri.production.conf.json` names it "Scribe" with its own identifier; the default config is "Scribe Studio".

| | **Scribe Studio** (pre-production, development workstation) | **Scribe** (production, end users) |
|---|---|---|
| Import, segmentation, review, exports, backup | yes | yes |
| Antigravity exchange: export letters, import transcription drafts (M11) | yes | no |
| Gemini transcription, cost and transfer gate (M3) | yes | **yes until Phase 5** (the working engine; owner clarification, 2026-11-30), then no |
| Dataset snapshots, training runs, graduation, model registry | yes | no |
| Offline transcription | embedded base model (experimental, opt-in) or registered candidates | experimental base model (opt-in) until Phase 5, then **embedded validated model only** |
| Network access | only authorized Gemini requests | only authorized Gemini requests until Phase 5, then none |
| Python / training dependencies | separate `training/` venv | none |

```
Antigravity Desktop (owner, cloud) ⇄ Studio exchange folder ─▶ drafts ─▶ human review ─▶ verified line pairs ─▶ snapshot
snapshot ─▶ training/ (Python, GPU) ─▶ model package ─▶ graduation on locked unseen letters ─▶ approval
approved package ─▶ staged into the production installer (models/builtin, checksummed) ─▶ offline transcription
production corrections ─▶ exported to Studio as verified candidates ─▶ next training round (never trained in production)
```

**Owner clarification (2026-11-30):** Gemini stays the working transcription engine until a trained model passes Phase 4. The owner chose Option B: Gemini is back in the production build as its interim engine and leaves it only in Phase 5 (PROJECT_PLAN.md).

The embedded model sits beside the executable in `models/builtin/` with its `model.json` checksums. `models::verify` re-hashes it before every load. Today that folder holds the development placeholder, Microsoft's unmodified `trocr-base-handwritten` fetched by `scripts/fetch-model.ps1`. It is recorded as a registry candidate on first use, so it runs only in experimental mode. A production installer must instead embed a model that passed graduation (M15).

## Repository layout

```
Cargo.toml                 workspace
crates/scribe-core/        domain library, no UI dependency, fully unit-tested
  src/store.rs             data root, SQLite schema (5 migrations), access restriction
  src/ingest.rs            folder scan preview, validation, hashing, original copy, import
  src/render.rs            PDFium worker (render, PDF writing), image decoding, capped cache
  src/segment.rs           page features and letter-boundary proposals
  src/edit.rs              revisioned segmentation edits, approval, undo
  src/library.rs           library view and search
  src/teacher.rs           Gemini adapter and privacy gate (M3; Studio only)
  src/exchange.rs          Antigravity Desktop file exchange (M11; Studio only)
  src/transcript.rs        append-only teacher/student/human revisions
  src/lines.rs             line detection, reviewer layouts, line crops (M4)
  src/dataset.rs           metadata, grouped splits, immutable snapshots (M4; Studio only)
  src/metrics.rs           scribe-norm-1 CER/WER (twin of training/scribe_train/metrics.py)
  src/models.rs            model packages, integrity, embedded and active model
  src/models/registry.rs   registration, graduation, approval, rollback (M6; Studio only)
  src/infer.rs             candle TrOCR local inference (M7); Pillow-exact image resize
  src/trocr.rs             TrOCR model, corrected from candle 0.11.1 (loads all biases and the embedding layer norm)
  src/training.rs          separate training runs, export and registration (M8; Studio only)
  src/storage.rs, export.rs, backup.rs   guardrails, exports, backup and restore (M9)
app/                       Vite + React + TypeScript UI
app/src-tauri/             Tauri shell: commands (main.rs, review.rs, model_cmds.rs; studio_cmds.rs Studio only), scribe:// protocol
third_party/pdfium/        fetched PDFium DLL and licences (checksum-pinned, not committed)
third_party/trocr-base-handwritten/   embedded model staged for the installer (fetch-model.ps1; not committed)
training/                  Python training, evaluation, parity, export, fetch_models.py; VLM benchmark and LoRA fine-tuning (separate venv; shared model cache)
model-manifests/           pinned model sources: commit, licence, per-file checksums (weights never committed)
.githooks/                 commit and push guard against models, letters, datasets and secrets (docs/REPOSITORY.md)
```

All planned modules live in `scribe-core`; they would be split into separate crates only if compile times or dependency weight justify it. The Python training CLI exchanges versioned manifests and checksummed artifacts with Rust, never arbitrary commands.

## Data root (`C:\ScribeData`, override `SCRIBE_DATA`)

```
originals/   <sha256>.<ext>, read-only copies, never modified or auto-deleted
cache/       thumbnails and renders; disposable
db/          scribe.sqlite (WAL)
datasets/ models/ checkpoints/ logs/ backups/   (later milestones)
```

## Identifiers

| Entity | ID | Stability |
|---|---|---|
| Source file | full SHA-256 of the original bytes | Content-derived; duplicate imports are rejected |
| Page | `<first 16 hex of sha256>-p<0001>` | Deterministic from source and page order |
| Letter | `L-<first page id>` (suffix `-r<n>` if reused) | Assigned once at creation, never changed by later edits |

## Segmentation model

- A letter has immutable, numbered versions. Each version is an ordered list of `{page_id, rotation, crop}`.
- Edits (split, merge, move pages, reorder, rotate, crop) create new versions or new letters and record lineage (`split_from`, `merged_into`). Nothing is deleted.
- Every edit is logged with the before and after state of each affected letter. Undo applies the before state as a new version.
- Approval stores the approved version number. Any edit creates a new version and so invalidates approval automatically.
- Invariant: every imported page belongs to exactly one active letter.
- Automatic proposals use image-only signals (blank pages, page-size change, paper tone, ink tone). Each boundary decision records its score and reasons. Every proposed letter starts unapproved; low-confidence letters are flagged for priority review. Proposals are signals, not proof.

## Persistence and concurrency

SQLite in WAL mode on a single workstation. Large binaries stay outside the database and are referenced by hash. SQLite must not be placed on a network share; a shared 6–20 user deployment needs a separate design, to be decided by M9.

## Security boundaries

- Only page IDs, never file paths, cross the `scribe://` protocol; IDs are validated against the database.
- Imports validate magic bytes, file size, page count and image dimensions before copying. Original files are only read.
- PDFium runs in-process (isolation planned for M9).
- Credentials (M3) live in Windows Credential Manager or an environment variable, never in logs or Git.
