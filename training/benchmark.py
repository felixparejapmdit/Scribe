"""M13 benchmark: score every candidate on the same split of one snapshot and write a side-by-side table.

Each model runs in its own evaluate.py process, so peak RAM and VRAM are per model. Accuracy numbers mean
something only on human-verified lines; on a synthetic snapshot the table says so and shows only that the
pipeline runs and what it costs. Rust parity is measured separately (parity.py, layer-by-layer for VLMs).

Example:
  training/.venv/Scripts/python training/benchmark.py --snapshot C:/ScribeData/datasets/v0003 --out C:/ScribeData/benchmarks/b-001
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
CANDIDATES = ["trocr-base-handwritten", "qwen3-vl-2b-instruct", "paddleocr-vl-1.6"]


def evaluate(model: str, args, out: pathlib.Path, device: str, limit: int) -> dict | None:
    cmd = [sys.executable, "-I", str(HERE / "evaluate.py"), "--model", model, "--snapshot", args.snapshot,
           "--split", args.split, "--device", device, "--out", str(out)]
    if limit:
        cmd += ["--limit", str(limit)]
    if args.split == "test":
        cmd.append("--release-gate")
    print(">", model, device, flush=True)
    if subprocess.run(cmd).returncode != 0:
        return None
    return json.loads(out.read_text(encoding="utf-8"))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--snapshot", required=True)
    ap.add_argument("--out", required=True, help="new directory for the reports")
    ap.add_argument("--models", nargs="+", default=CANDIDATES, help="manifest IDs or checkpoint directories")
    ap.add_argument("--split", choices=("val", "test"), default="val", help="test is for the release gate only")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--cpu-lines", type=int, default=10, help="lines for the CPU latency measurement (0 skips it)")
    args = ap.parse_args()
    out = pathlib.Path(args.out)
    if out.exists():
        print(f"{out} exists; benchmark reports are never overwritten", file=sys.stderr)
        return 2
    out.mkdir(parents=True)

    rows, synthetic = [], False
    for model in args.models:
        name = pathlib.Path(model).name if pathlib.Path(model).is_dir() else model
        gpu = evaluate(model, args, out / f"{name}.json", "auto", args.limit)
        cpu = evaluate(model, args, out / f"{name}.cpu.json", "cpu", args.cpu_lines) if args.cpu_lines else None
        if gpu is None:
            rows.append({"model": model, "error": "evaluation failed; see the console output"})
            continue
        synthetic |= gpu["synthetic_data"]
        o = gpu["lines"]["overall"]
        rows.append({
            "model": model,
            "family": gpu["family"],
            "license": gpu["license"],
            "parameters_b": gpu["parameters_b"],
            "disk_gb": gpu["disk_gb"],
            "cer_strict": o["strict"]["cer"],
            "cer_normalized": o["normalized"]["cer"],
            "wer_strict": o["strict"]["wer"],
            "page_cer_strict": gpu["pages"]["overall"]["strict"]["cer"],
            "fidelity": gpu["fidelity"],
            "device": gpu["device"],
            "s_per_line": gpu["seconds_per_line"],
            "peak_vram_gb": round(gpu["peak_vram_gb"], 2) if gpu["peak_vram_gb"] is not None else None,
            "peak_ram_gb": gpu["peak_ram_gb"],
            "cpu_s_per_line": cpu["seconds_per_line"] if cpu else None,
            "cpu_peak_ram_gb": cpu["peak_ram_gb"] if cpu else None,
        })

    summary = {"snapshot": args.snapshot, "split": args.split, "synthetic_data": synthetic, "models": rows}
    (out / "benchmark.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")
    md = []
    if synthetic:
        md.append("**SYNTHETIC DATA: these accuracy numbers say nothing about real handwriting. Only cost and pipeline figures count.**\n")
    md.append("| Model | Licence | Params (B) | Disk GB | CER strict | CER norm. | WER strict | Page CER | Multi-line / overlong / empty | GPU s/line | VRAM GB | RAM GB | CPU s/line | CPU RAM GB |")
    md.append("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    pct = lambda v: f"{100 * v:.2f}%"  # noqa: E731
    na = lambda v: "n/a" if v is None else v  # noqa: E731
    for r in rows:
        if "error" in r:
            md.append(f"| {r['model']} | {r['error']} |" + " |" * 12)
            continue
        f = r["fidelity"]
        md.append(f"| {r['model']} | {r['license']} | {r['parameters_b']} | {r['disk_gb']} | {pct(r['cer_strict'])} | {pct(r['cer_normalized'])} | "
                  f"{pct(r['wer_strict'])} | {pct(r['page_cer_strict'])} | {f['multi_line_outputs']} / {f['overlong_outputs']} / {f['empty_outputs']} | "
                  f"{r['s_per_line']} | {na(r['peak_vram_gb'])} | {r['peak_ram_gb']} | {na(r['cpu_s_per_line'])} | {na(r['cpu_peak_ram_gb'])} |")
    (out / "benchmark.md").write_text("\n".join(md) + "\n", encoding="utf-8")
    print("\n".join(md))
    return 0 if all("error" not in r for r in rows) else 1


if __name__ == "__main__":
    sys.exit(main())
