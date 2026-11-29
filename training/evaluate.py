"""Score a model on one split of a Scribe snapshot (line level, plus pages assembled from lines).

The test split needs --release-gate: it is for graduation decisions, not for tuning.
--model is a manifest ID from model-manifests/ (trocr-base-handwritten, qwen3-vl-2b-instruct, paddleocr-vl-1.6:
zero-shot baselines), a TrOCR checkpoint directory, or a train_vlm.py checkpoint (LoRA adapter).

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

from scribe_train import metrics, vlm  # noqa: E402
from scribe_train.data import Snapshot  # noqa: E402
from train import load, predict  # noqa: E402


def peak_ram_gb() -> float:
    """Peak resident memory of this process."""
    if sys.platform != "win32":
        import resource
        return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1e6
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):  # PROCESS_MEMORY_COUNTERS
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD), ("peak", ctypes.c_size_t)] + [(f"x{i}", ctypes.c_size_t) for i in range(7)]

    c = Counters()
    c.cb = ctypes.sizeof(c)
    k32, psapi = ctypes.windll.kernel32, ctypes.windll.psapi
    k32.GetCurrentProcess.restype = wintypes.HANDLE
    psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
    psapi.GetProcessMemoryInfo(k32.GetCurrentProcess(), ctypes.byref(c), c.cb)
    return c.peak / 1e9


def load_model(name: str, device, num_beams: int = 1):
    """(predict(images) -> texts, model facts) for a manifest ID, a TrOCR checkpoint or a VLM adapter checkpoint."""
    m = vlm.manifest(name)
    if vlm.is_vlm(name):
        if num_beams != 1:
            raise SystemExit("--num-beams applies to TrOCR only")
        processor, model, family = vlm.load(name, device)
        run = lambda imgs: vlm.predict(model, processor, family, imgs, device)  # noqa: E731
        base, adapter = vlm.resolve(name)
        files = [f for d in (base, adapter) if d for f in d.iterdir() if f.is_file()]
    else:
        repo, rev = (m["repo"], m["revision"]) if m else (name, None)
        processor, model = load(repo, rev)
        model.to(device)
        run = lambda imgs: predict(model, processor, imgs, device, num_beams=num_beams)  # noqa: E731
        files = [f for f in pathlib.Path(name).iterdir() if f.is_file()] if pathlib.Path(name).is_dir() else []
        family = "trocr"
    facts = {
        "family": family,
        "license": m["license"] if m else None,
        "disk_gb": round((m["total_bytes"] if m else sum(f.stat().st_size for f in files)) / 1e9, 2),
        "parameters_b": round(sum(p.numel() for p in model.parameters()) / 1e9, 3),
    }
    return run, facts


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--model", required=True, help="checkpoint directory or the base model ID")
    ap.add_argument("--snapshot", required=True)
    ap.add_argument("--split", choices=("train", "val", "test"), default="val")
    ap.add_argument("--release-gate", action="store_true", help="required to evaluate on the locked test split")
    ap.add_argument("--out", required=True, help="report JSON path; predictions go next to it")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--num-beams", type=int, default=1, help="TrOCR only")
    ap.add_argument("--device", choices=("auto", "cuda", "cpu"), default="auto", help="cpu measures CPU latency")
    args = ap.parse_args()

    snap = Snapshot(args.snapshot)
    rows = snap.rows(args.split, allow_test=args.release_gate)
    if args.limit:
        rows = rows[: args.limit]
    if not rows:
        print(f"split {args.split} is empty", file=sys.stderr)
        return 2
    device = torch.device(args.device if args.device != "auto" else "cuda" if torch.cuda.is_available() else "cpu")
    run, facts = load_model(args.model, device, args.num_beams)
    images = [snap.image(r) for r in rows]
    run(images[:1])  # warm-up, not timed
    if device.type == "cuda":
        torch.cuda.reset_peak_memory_stats()
    started = time.time()
    preds = run(images)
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
        **facts,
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
        "peak_ram_gb": round(peak_ram_gb(), 2),
        # Line fidelity: one line in must give one line out, with nothing invented.
        "fidelity": {
            "multi_line_outputs": sum("\n" in p for p in preds),
            "overlong_outputs": sum(len(p) > 1.5 * len(r["text"]) + 5 for r, p in zip(rows, preds)),
            "empty_outputs": sum(not p.strip() for p in preds),
        },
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
