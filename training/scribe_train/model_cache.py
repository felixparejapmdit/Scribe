"""The shared, configurable local model cache (Hugging Face layout). Import before transformers.

SCRIBE_MODEL_CACHE selects the folder (for example one on another drive, shared by several checkouts);
the default is training/.hf-cache. Unless SCRIBE_ALLOW_DOWNLOADS=1, Hugging Face is put in offline
mode, so models come only from `python training/fetch_models.py fetch`, which downloads exactly what
model-manifests/ pins and verifies every file. Model weights are never committed (see .gitignore).
"""

import os
import pathlib

TRAINING = pathlib.Path(__file__).resolve().parent.parent
REPO = TRAINING.parent
MANIFESTS = REPO / "model-manifests"
CACHE = pathlib.Path(os.environ.get("SCRIBE_MODEL_CACHE") or TRAINING / ".hf-cache").resolve()
HUB = CACHE / "hub"

os.environ["HF_HOME"] = str(CACHE)
if os.environ.get("SCRIBE_ALLOW_DOWNLOADS") != "1":
    os.environ["HF_HUB_OFFLINE"] = "1"
