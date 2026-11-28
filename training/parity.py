"""Check that the Rust (candle) runtime reads line images the same way as the Python model.

Runs both on the same images (Python on CPU in float32, like the Rust runtime), then reports
how often the outputs agree exactly and the CER between them. Exits with status 1 when the
disagreement CER exceeds --max-cer, so it can gate a release.

Example:
  python training/parity.py --model <model dir> --snapshot <snapshot> --split val --limit 40 \
      --rust-bin target/release/examples/recognize.exe --out parity.json
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import torch  # noqa: E402

from scribe_train import metrics  # noqa: E402
from scribe_train.data import Snapshot  # noqa: E402
from train import load, predict  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--model", required=True, help="model directory in Hugging Face format")
    ap.add_argument("--snapshot", required=True)
    ap.add_argument("--split", choices=("train", "val"), default="val")
    ap.add_argument("--limit", type=int, default=40)
    ap.add_argument("--rust-bin", required=True)
    ap.add_argument("--max-cer", type=float, default=0.01)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    snap = Snapshot(args.snapshot)
    rows = snap.rows(args.split)[: args.limit]
    images = [str(snap.dir / r["image"]) for r in rows]

    processor, model = load(args.model, None)
    t = time.time()
    py = predict(model, processor, [snap.image(r) for r in rows], torch.device("cpu"))
    py_seconds = time.time() - t

    t = time.time()
    rust_bin = str(pathlib.Path(args.rust_bin).resolve())
    out = subprocess.run([rust_bin, args.model, *images], capture_output=True, text=True, encoding="utf-8")
    rust_seconds = time.time() - t
    if out.returncode != 0:
        print(out.stderr, file=sys.stderr)
        return 2
    rust = [json.loads(line)["text"] for line in out.stdout.splitlines() if line.strip()]
    if len(rust) != len(rows):
        print(f"Rust returned {len(rust)} results for {len(rows)} images", file=sys.stderr)
        return 2

    agreement, vs_ref_py, vs_ref_rust = metrics.Report(), metrics.Report(), metrics.Report()
    diffs = []
    for r, p, q in zip(rows, py, rust):
        agreement.add(p, q)
        vs_ref_py.add(r["text"], p)
        vs_ref_rust.add(r["text"], q)
        if p != q:
            diffs.append({"image": r["image"], "python": p, "rust": q})
    a = agreement.as_dict()["overall"]["strict"]
    report = {
        "model": args.model,
        "snapshot": str(snap.dir),
        "synthetic_data": snap.synthetic,
        "lines": len(rows),
        "exact_agreement": a["exact"],
        "disagreement_cer": a["cer"],
        "python_vs_reference": vs_ref_py.as_dict()["overall"],
        "rust_vs_reference": vs_ref_rust.as_dict()["overall"],
        "python_cpu_seconds": round(py_seconds, 2),
        "rust_cpu_seconds_including_load": round(rust_seconds, 2),
        "differences": diffs,
        "passed": a["cer"] <= args.max_cer,
    }
    pathlib.Path(args.out).write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"{len(rows)} lines: exact agreement {a['exact']:.3f}, disagreement CER {a['cer']:.4f} "
          f"(limit {args.max_cer}); Python {py_seconds:.1f}s, Rust {rust_seconds:.1f}s")
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
