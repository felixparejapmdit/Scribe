# Repository and AI artifact management

The GitHub repository holds only what is needed to rebuild Scribe and its training environment:
- source code;
- documentation;
- configuration;
- dependency manifests and lockfiles;
- training, dataset-preparation and evaluation scripts;
- small synthetic test fixtures;
- the app icons;
- **model manifests**.

Everything heavy or private stays local and is rebuilt, re-downloaded or restored from backup.

## Never in git

| What | Where it lives | How to get it back |
|---|---|---|
| Original letters, PDFs, scans, page images, transcripts, the database | Data folder (`C:\ScribeData` or `SCRIBE_DATA`) | Scribe backup (Settings → Backup) |
| Antigravity exchange folders (`exchange/ag-NNNN`) | Data folder | Re-export from Studio; results are recorded in the database |
| Dataset snapshots, verified line pairs | Data folder `datasets/` | Scribe backup |
| Fine-tuned models and LoRA adapters (as exported model packages) | Data folder `models/` | Scribe backup |
| Training checkpoints | Data folder `checkpoints/` | Disposable; export the best run as a model package first |
| Downloaded pretrained models (TrOCR, Qwen3-VL, PaddleOCR-VL) | Shared model cache (`SCRIBE_MODEL_CACHE`, default `training/.hf-cache`) | `python training/fetch_models.py fetch <id>` (pinned by `model-manifests/`) |
| Model staged for the installer | `third_party/trocr-base-handwritten/` | `scripts/fetch-model.ps1` (M15: the graduated package) |
| PDFium | `third_party/pdfium/` | `scripts/fetch-pdfium.ps1` |
| Python virtual environment | `training/.venv` | `training/README.md` setup |
| Rust and frontend build output, `node_modules`, test results | `target/`, `app/node_modules`, `app/dist`, `app/test-results` | `cargo build`, `npm ci`, `npm run build` |
| Installers and executables | `target/release/bundle` | `npm run production:build` |
| API keys, credentials, `.env` files | Windows Credential Manager or environment variables | Re-enter |

`.gitignore` covers all of these. **Git LFS is not used** for model weights or datasets unless the owner explicitly approves it.

## Commit and push guard

`.githooks/guard.sh` runs on every commit (`pre-commit`, staged changes) and every push (`pre-push`, every new object, including commits made before the hooks were enabled). It blocks:
- any file over 1 MB (`SCRIBE_GUARD_MAX_KB`);
- model weights and adapters (`.safetensors`, `.bin`, `.pt`, `.ckpt`, `.onnx`, `.gguf`, …);
- datasets and databases (`.jsonl`, `.parquet`, `.sqlite`, …);
- documents and images, except the app icons (`.pdf`, `.jpg`, `.png`, `.tif`, `.docx`, …);
- archives, executables, key files and `.env` files;
- private and build folders (`ScribeData`, `datasets`, `checkpoints`, `exchange`, `originals`, `.hf-cache`, `.venv`, `node_modules`, `target`, `third_party`);
- secret patterns in added lines (Google API keys, private keys, GitHub and other tokens, quoted `api_key = "…"` values).

Enable it once per clone:

```
git config core.hooksPath .githooks
```

Hooks are local and can be skipped, so they are a safety net, not a guarantee. Never bypass them for real data. A reviewed false positive is fixed by changing the rule in `guard.sh`. Tested on 2026-11-29 in a throwaway clone:
- **Blocked:** model weights, a 1.5 MB file, a PDF, an exchange folder, a Google-style API key, and a push containing a model committed before the hooks were enabled.
- **Allowed:** normal files and code that merely mentions keys.

## Shared model cache and manifests

- **The cache.** `training/scribe_train/model_cache.py` points every training tool (Studio-launched or command line) at one cache: `SCRIBE_MODEL_CACHE`, default `training/.hf-cache`. It can live on another drive and be shared by several checkouts. Training tools run **offline**: a model must be fetched first.
- **Manifests.** `model-manifests/<id>.json` pins each model's repository, exact commit, licence (read from the model card), role, approval, and every file's size and checksum (SHA-256 for large files, git blob SHA-1 for small ones). Only listed files are downloaded, so repository Python code is never fetched or run.
- **Fetching.** `fetch_models.py fetch` downloads exactly those files and verifies them. It refuses if the cache would exceed `SCRIBE_MODEL_CACHE_BUDGET_GB` (default 15 GB) or if less than 30 GB would stay free on the drive. `fetch_models.py verify` and `list` work offline.

## Training environment vs production app

- Studio, `training/` and the model cache are the pre-production environment (directive Amendment 1).
- The production installer bundles only `models/builtin/`. Until M15 that is the unvalidated placeholder; after M15, only the graduated, approved and optimized model.
- The production build has no download, training or Studio code, and never needs Python. Until Phase 5 it keeps Gemini as its working engine (owner clarification, 2026-11-30); the Phase 5 build has no network or teacher code (`cargo test --workspace --no-default-features`, `tests/m12_production.rs`).

## Backups outside GitHub

- Scribe's backup (Settings → Backup and restore) copies, with a checksum for every file:
  - the database (transcripts, reviews, authorizations, model registry);
  - original letters;
  - dataset snapshots;
  - registered model packages.
- Fine-tuned models and LoRA adapters are backed up once exported and registered as model packages. Checkpoints and the model cache are left out because they are rebuildable.
- Keep backups on another drive. Ideally use an encrypted drive approved by the organization: Windows 11 Home has no BitLocker. Keep a second copy away from this computer. Verify each backup (Verify a backup…) after making it.

## Size and history

Audit, 2026-11-29:
- 124 tracked files, about 0.9 MB of content; 1.0 MB of git objects over 16 commits.
- Largest blob ever committed: `Cargo.lock`, 150 KB.
- The only binary ever committed is the app icon.
- No model, dataset, letter, database or secret pattern appears anywhere in the history.

The repository stays far below the 100 MB target, and history has not been rewritten. Locally, the working folder is much larger (Rust build cache about 29 GB, Python environment 3.3 GB, model cache), all ignored. `cargo clean` reclaims the build cache when space is needed.
