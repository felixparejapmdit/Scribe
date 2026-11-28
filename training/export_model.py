"""Package a training checkpoint as a Scribe model (format scribe-model/1) for registration.

Standard library only. Copies the Hugging Face files the Rust runtime reads, records each file's
SHA-256 and the training provenance from run.json. Never modifies the checkpoint.

Example:
  python training/export_model.py --run C:/ScribeData/checkpoints/run-001 --out C:/ScribeData/exports/student-2026-12-01
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import pathlib
import shutil
import sys

# transformers < 5 writes preprocessor_config.json + vocab.json; 5.x writes processor_config.json + tokenizer.json.
REQUIRED = ["config.json", "model.safetensors"]
OPTIONAL = ["preprocessor_config.json", "processor_config.json", "vocab.json", "merges.txt", "tokenizer.json",
            "tokenizer_config.json", "special_tokens_map.json", "generation_config.json"]
TRAINING_KEYS = [
    "status", "base", "base_revision", "snapshot", "snapshot_sha256", "synthetic_data", "args", "versions", "normalization",
    "best_epoch", "best_val_cer_strict", "best_val_report", "train_examples", "val_examples", "skipped_long_labels",
    "trainable_parameters", "peak_vram_gb", "duration_s", "best_weights_sha256",
]


def sha256(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--run", required=True, help="training run directory (contains run.json and best/)")
    ap.add_argument("--out", required=True)
    ap.add_argument("--id", help="model ID (default: student-<UTC timestamp>)")
    ap.add_argument("--max-new-tokens", type=int, default=128)
    args = ap.parse_args()

    run_dir = pathlib.Path(args.run)
    run = json.loads((run_dir / "run.json").read_text(encoding="utf-8"))
    if run.get("status") != "completed":
        print(f"training run status is {run.get('status')!r}; only completed runs can be exported", file=sys.stderr)
        return 2
    best = run_dir / "best"
    missing = [f for f in REQUIRED if not (best / f).exists()]
    if not any((best / f).exists() for f in ("preprocessor_config.json", "processor_config.json")):
        missing.append("image processor configuration")
    if not any((best / f).exists() for f in ("vocab.json", "tokenizer.json")):
        missing.append("tokenizer vocabulary")
    if missing:
        print(f"checkpoint is incomplete: missing {missing}", file=sys.stderr)
        return 2
    if sha256(best / "model.safetensors") != run.get("best_weights_sha256"):
        print("best/model.safetensors does not match the hash recorded at the end of training", file=sys.stderr)
        return 2

    out = pathlib.Path(args.out)
    if out.exists():
        print(f"{out} exists; exports are never overwritten", file=sys.stderr)
        return 2
    out.mkdir(parents=True)
    files = {}
    for name in REQUIRED + [t for t in OPTIONAL if (best / t).exists()]:
        shutil.copy2(best / name, out / name)
        files[name] = sha256(out / name)
    model_id = args.id or "student-" + datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%d-%H%M%S")
    package = {
        "format": "scribe-model/1",
        "id": model_id,
        "architecture": "trocr-vision-encoder-decoder",
        "base": run["base"],
        "base_revision": run["base_revision"],
        "snapshot_sha256": run["snapshot_sha256"],
        "synthetic_data": bool(run.get("synthetic_data")),
        "training": {k: run[k] for k in TRAINING_KEYS if k in run},
        "runtime": {"engine": "candle", "max_new_tokens": args.max_new_tokens, "decoding": "greedy"},
        "files": files,
    }
    (out / "model.json").write_text(json.dumps(package, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"exported {model_id} to {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
