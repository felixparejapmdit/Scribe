# Storage budget and guardrails
Reported 160 GB available; verify actual free space per volume. Initial development target ≤30 GB; initial training cumulative ≤50 GB; reserve at least 30 GB free system headroom. These are budgets, not measured sizes. Initial allocation: originals 1 GB, processed cache 1 GB, dataset 2 GB, checkpoints 5–10 GB, DB/logs 0.5 GB, models 2–3 GB, dependencies 5–8 GB, source 0.1 GB; no Docker initially. Actual downloads and temporary extraction can exceed installed size; estimate peak before approval.
Keep source under 100 MB excluding Git history/dependencies. Separate private storage root: originals, processed-cache, datasets/manifests, models, checkpoints, database, logs, backups, temp. Single model cache and one environment where compatible. No model weights or data in Git or image layers. Use hashes for duplicates, on-demand crops, bounded cache and logs, retain best/latest recovery/active/previous approved models as needed. Never delete originals, verified labels, active or rollback models, DB volumes or backups automatically. Preview cleanup and require confirmation; only explicitly disposable cache eligible for automated eviction. Measure actual usage, warn at 80% budget, block new heavy jobs at budget or projected free space below reserve. Account for concurrent writes and checkpoint peak. If insufficient, stop and propose smaller experiment or approved external storage. Backup storage is separate from working budget; do not treat same-drive copy as disaster recovery.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Gemini is the required reference teacher integration; transfers require approval. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
