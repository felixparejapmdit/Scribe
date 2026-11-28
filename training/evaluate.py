"""Score a model on one split of a Scribe snapshot (line level, plus pages assembled from lines).

The test split needs --release-gate: it is for graduation decisions, not for tuning.
With --model microsoft/trocr-base-handwritten this measures the zero-shot baseline.

Example:
  training/.venv/Scripts/python training/evaluate.py --model C:/ScribeData/checkpoints/run-001/best --snapshot C:/ScribeData/datasets/v0003 --split val --out val-report.json
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import torch  # noqa: E402

from scribe_train import metrics  # noqa: E402
from scribe_train.data import Snapshot  # noqa: E402
from train import BASE, BASE_REVISION, load, predict  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--model", required=True, help="checkpoint directory or the base model ID")
    ap.add_argument("--snapshot", required=True)
    ap.add_argument("--split", choices=("train", "val", "test"), default="val")
    ap.add_argument("--release-gate", action="store_true", help="required to evaluate on the locked test split")
    ap.add_argument("--out", required=True, help="report JSON path; predictions go next to it")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--num-beams", type=int, default=1)
    args = ap.parse_args()

    snap = Snapshot(args.snapshot)
    rows = snap.rows(args.split, allow_test=args.release_gate)
    if args.limit:
        rows = rows[: args.limit]
    if not rows:
        print(f"split {args.split} is empty", file=sys.stderr)
        return 2
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    processor, model = load(args.model, BASE_REVISION if args.model == BASE else None)
    model.to(device)
    if device.type == "cuda":
        torch.cuda.reset_peak_memory_stats()
    started = time.time()
    preds = predict(model, processor, [snap.image(r) for r in rows], device, num_beams=args.num_beams)
    seconds = time.time() - started

    lines = metrics.Report()
    pages: dict[tuple, list] = {}
    for r, p in zip(rows, preds):
        lines.add(r["text"], p, [f"letter:{r['letter_id']}"] + [f"{k}:{v}" for k, v in sorted(r.get("categories", {}).items())])
        pages.setdefault((r["letter_id"], r["page_id"]), []).append((r["line"], r["text"], p))
    page_report = metrics.Report()
    for (letter, _), items in sorted(pages.items()):
        items.sort()
        page_report.add("\n".join(t for _, t, _ in items), "\n".join(p for _, _, p in items), [f"letter:{letter}"])

    out = pathlib.Path(args.out)
    report = {
        "model": args.model,
        "snapshot": str(snap.dir),
        "snapshot_sha256": snap.content_sha256,
        "synthetic_data": snap.synthetic,
        "split": args.split,
        "lines": lines.as_dict(),
        "pages": page_report.as_dict(),
        "seconds": round(seconds, 2),
        "seconds_per_line": round(seconds / len(rows), 4),
        "device": torch.cuda.get_device_name(0) if device.type == "cuda" else "cpu",
        "peak_vram_gb": torch.cuda.max_memory_allocated() / 1e9 if device.type == "cuda" else None,
    }
    out.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    with open(out.with_suffix(".predictions.jsonl"), "w", encoding="utf-8") as f:
        for r, p in zip(rows, preds):
            f.write(json.dumps({"id": r["id"], "reference": r["text"], "prediction": p}, ensure_ascii=False) + "\n")
    o = report["lines"]["overall"]
    print(f"{args.split}: {len(rows)} lines, CER strict {o['strict']['cer']:.4f} normalized {o['normalized']['cer']:.4f}, "
          f"WER strict {o['strict']['wer']:.4f}, {report['seconds_per_line']} s/line")
    return 0


if __name__ == "__main__":
    sys.exit(main())
