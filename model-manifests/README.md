# Model manifests

One JSON file per approved model (format `scribe-model-manifest/1`). It records:
- the Hugging Face repository and **exact commit**;
- the licence as read from the model card;
- the model's role and who approved it, and when;
- every file to download, with its size and checksum (SHA-256 for large files, git blob SHA-1 for small ones).

Weights are never committed. They live in the shared model cache (docs/REPOSITORY.md):

```
training/.venv/Scripts/python training/fetch_models.py list
training/.venv/Scripts/python training/fetch_models.py fetch qwen3-vl-2b-instruct
training/.venv/Scripts/python training/fetch_models.py verify
```

`fetch_models.py pin` writes a manifest from the official repository metadata. Adding a model needs the owner's approval: download, storage and licence (directive, Amendment 1).

| Manifest | Role |
|---|---|
| `trocr-base-handwritten.json` | Baseline candidate; the unvalidated placeholder in pre-production builds |
| `qwen3-vl-2b-instruct.json` | M13 benchmark candidate (approved 2026-11-29) |
| `paddleocr-vl-1.6.json` | M13 benchmark candidate (approved 2026-11-29) |
