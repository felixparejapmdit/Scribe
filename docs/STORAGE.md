# Storage budget and guardrails

**Model storage (2026-11-29, docs/REPOSITORY.md).**
- **One shared model cache** (`SCRIBE_MODEL_CACHE`, default `training/.hf-cache`) holds every downloaded model, pinned by `model-manifests/`.
- **Budget:** 15 GB (`SCRIBE_MODEL_CACHE_BUDGET_GB`). `fetch_models.py` refuses any download that would exceed it, or that would leave less than 30 GB free on the drive.
- **Approved contents:** TrOCR-base 1.33 GB, Qwen3-VL-2B-Instruct 4.27 GB, PaddleOCR-VL-1.6 1.93 GB, about 7.5 GB in total.
- **Measured on this machine:** Rust build cache `target/` 29 GB (rebuildable; `cargo clean`), Python environment 3.3 GB, `node_modules` 0.1 GB. The installer's staged model is a hard link into the cache, so it uses no extra disk.
- **Git** holds none of this (repository about 1 MB).
Reported 160 GB available; verify actual free space per volume. Initial development target ≤30 GB; initial training cumulative ≤50 GB; reserve at least 30 GB free system headroom. These are budgets, not measured sizes. Initial allocation: originals 1 GB, processed cache 1 GB, dataset 2 GB, checkpoints 5–10 GB, DB/logs 0.5 GB, models 2–3 GB, dependencies 5–8 GB, source 0.1 GB; no Docker initially. Actual downloads and temporary extraction can exceed installed size; estimate peak before approval.
Keep source under 100 MB excluding Git history/dependencies. Separate private storage root: originals, processed-cache, datasets/manifests, models, checkpoints, database, logs, backups, temp. Single model cache and one environment where compatible. No model weights or data in Git or image layers. Use hashes for duplicates, on-demand crops, bounded cache and logs, retain best/latest recovery/active/previous approved models as needed. Never delete originals, verified labels, active or rollback models, DB volumes or backups automatically. Preview cleanup and require confirmation; only explicitly disposable cache eligible for automated eviction. Measure actual usage, warn at 80% budget, block new heavy jobs at budget or projected free space below reserve. Account for concurrent writes and checkpoint peak. If insufficient, stop and propose smaller experiment or approved external storage. Backup storage is separate from working budget; do not treat same-drive copy as disaster recovery.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine. Preserve the existing Rust application; audit before selecting frameworks.

Antigravity Desktop drafts reference transcriptions in pre-production (Amendment 1); the Gemini API teacher remains an optional pre-production tool. Every transfer of letters requires approval, and neither is used by the production app. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
