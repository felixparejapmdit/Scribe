"""LoRA fine-tuning of a vision-language candidate (M14) on a Scribe dataset snapshot, within 8 GB of VRAM.

Reads only train.jsonl and val.jsonl; the test split is never opened here. The base model stays frozen and
unchanged in the model cache: only LoRA adapters on its language model are trained (tens of MB). Writes
<out>/best (lowest strict validation CER), <out>/latest and <out>/run.json with full provenance.
--export merges the best adapter into a complete model folder with model.json, for the Rust port (Stage D)
and graduation. Graduation must evaluate that merged export, not the adapter.

Examples:
  training/.venv/Scripts/python training/train_vlm.py --base paddleocr-vl-1.6 --snapshot C:/ScribeData/datasets/v0003 --out C:/ScribeData/checkpoints/vlm-001
  training/.venv/Scripts/python training/train_vlm.py --export C:/ScribeData/checkpoints/vlm-001 --out C:/ScribeData/exports/vlm-001
"""

from __future__ import annotations

import argparse
import datetime
import json
import math
import os
import pathlib
import platform
import random
import shutil
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from scribe_train import metrics, vlm  # noqa: E402  (vlm sets up the offline model cache first)
import torch  # noqa: E402
import transformers  # noqa: E402
from safetensors import safe_open  # noqa: E402
from safetensors.torch import load_file, save_file  # noqa: E402

from scribe_train.data import Snapshot, augment  # noqa: E402
from train import free_gb, sha256_file  # noqa: E402

WEIGHT_SUFFIXES = (".safetensors", ".bin", ".pt", ".pth")


def example(processor, family: str, image, answer: list[int]):
    """Prompt plus the reference answer; only the answer tokens (and the stop token) are learned."""
    inputs = vlm.prompt_inputs(processor, family, image)
    n = inputs["input_ids"].shape[1]
    ids = torch.cat([inputs["input_ids"], torch.tensor([answer], dtype=inputs["input_ids"].dtype)], 1)
    inputs["input_ids"], inputs["attention_mask"] = ids, torch.ones_like(ids)
    for key in ("mm_token_type_ids", "token_type_ids"):
        if key in inputs:
            inputs[key] = torch.cat([inputs[key], torch.zeros(1, len(answer), dtype=inputs[key].dtype)], 1)
    labels = ids.clone()
    labels[:, :n] = -100
    inputs["labels"] = labels
    return inputs


def evaluate(net, processor, family, snap, rows, device):
    preds = vlm.predict(net, processor, family, [snap.image(r) for r in rows], device)
    report = metrics.Report()
    for r, p in zip(rows, preds):
        report.add(r["text"], p, [f"letter:{r['letter_id']}"] + [f"{k}:{v}" for k, v in sorted(r.get("categories", {}).items())])
    return report.as_dict()


def save(net, dest: pathlib.Path, meta: dict, min_free_gb: float) -> None:
    if free_gb(dest.parent) - 0.5 < min_free_gb:
        raise RuntimeError(f"saving would leave less than the {min_free_gb} GB free-space reserve")
    tmp = dest.with_name(dest.name + ".partial")
    shutil.rmtree(tmp, ignore_errors=True)
    vlm.save_lora(net, tmp, meta)
    shutil.rmtree(dest, ignore_errors=True)
    tmp.rename(dest)


def train(args) -> int:
    out = pathlib.Path(args.out)
    if out.exists() and any(out.iterdir()):
        print(f"{out} is not empty; choose a new run directory", file=sys.stderr)
        return 2
    manifest = vlm.manifest(args.base)
    if manifest is None:
        print(f"--base must be a manifest ID in model-manifests/, got {args.base!r}", file=sys.stderr)
        return 2
    out.mkdir(parents=True, exist_ok=True)
    random.seed(args.seed)
    torch.manual_seed(args.seed)
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    snap = Snapshot(args.snapshot)
    train_rows, val_rows = snap.rows("train"), snap.rows("val")
    if not train_rows or not val_rows:
        print("snapshot needs non-empty train and val splits", file=sys.stderr)
        return 2
    if args.eval_limit:
        val_rows = val_rows[: args.eval_limit]

    processor, net, family = vlm.load(args.base, device)
    run = {
        "status": "running",
        "kind": "vlm-lora",
        "base": args.base,
        "base_repo": manifest["repo"],
        "base_revision": manifest["revision"],
        "family": family,
        "prompt": vlm.PROMPTS[family],
        "snapshot": str(snap.dir),
        "snapshot_sha256": snap.content_sha256,
        "synthetic_data": snap.synthetic,
        "args": vars(args),
        "versions": {
            "python": platform.python_version(),
            "torch": torch.__version__,
            "transformers": transformers.__version__,
            "cuda": torch.version.cuda,
            "gpu": torch.cuda.get_device_name(0) if device.type == "cuda" else None,
        },
        "normalization": metrics.NORMALIZATION,
        "history": [],
    }
    run_path = out / "run.json"
    write_run = lambda: run_path.write_text(json.dumps(run, indent=2, ensure_ascii=False), encoding="utf-8")  # noqa: E731
    meta = {"format": "scribe-lora/1", "base": args.base, "base_revision": manifest["revision"], "family": family,
            "rank": args.rank, "alpha": args.alpha, "targets": list(vlm.LORA_TARGETS),
            "snapshot_sha256": snap.content_sha256, "synthetic_data": snap.synthetic}

    run["trainable_parameters"] = vlm.add_lora(net, args.rank, args.alpha)
    if args.grad_checkpointing:
        net.gradient_checkpointing_enable()
        net.enable_input_require_grads()
    stop = vlm.stop_token_id(net)

    # Never truncate a target silently: lines whose label is too long are left out and counted.
    examples, skipped_long = [], 0
    for r in train_rows:
        answer = processor.tokenizer(r["text"], add_special_tokens=False).input_ids + [stop]
        if len(answer) > args.max_label_tokens:
            skipped_long += 1
            continue
        examples.append((r, answer))
    run["skipped_long_labels"] = skipped_long
    run["train_examples"], run["val_examples"] = len(examples), len(val_rows)

    trainable = [p for p in net.parameters() if p.requires_grad]
    opt = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.0)
    steps_per_epoch = math.ceil(len(examples) / args.accum)
    total_steps = args.max_steps or steps_per_epoch * args.epochs
    warmup = max(1, total_steps // 20)
    sched = torch.optim.lr_scheduler.LambdaLR(opt, lambda s: min(1.0, (s + 1) / warmup) * max(0.0, 1 - s / max(1, total_steps)))
    rng = random.Random(args.seed)
    started = time.time()
    if device.type == "cuda":
        torch.cuda.reset_peak_memory_stats()

    best_cer, best_epoch, step, stale = math.inf, None, 0, 0
    try:
        for epoch in range(1, args.epochs + 1):
            net.train()
            rng.shuffle(examples)
            losses = []
            for i, (r, answer) in enumerate(examples):
                inputs = example(processor, family, augment(snap.image(r), rng), answer).to(device)
                loss = net(**inputs).loss / args.accum
                loss.backward()
                losses.append(loss.item() * args.accum)
                if (i + 1) % args.accum == 0 or i + 1 == len(examples):
                    torch.nn.utils.clip_grad_norm_(trainable, 1.0)
                    opt.step()
                    sched.step()
                    opt.zero_grad(set_to_none=True)
                    step += 1
                    if step % 10 == 0:
                        print(f"epoch {epoch} step {step}/{total_steps} loss {sum(losses[-10 * args.accum:]) / len(losses[-10 * args.accum:]):.4f}", flush=True)
                    if args.max_steps and step >= args.max_steps:
                        break
            report = evaluate(net, processor, family, snap, val_rows, device)
            cer = report["overall"]["strict"]["cer"]
            run["history"].append({"epoch": epoch, "steps": step, "train_loss": sum(losses) / max(1, len(losses)), "val": report["overall"]})
            print(f"epoch {epoch}: val CER strict {cer:.4f} normalized {report['overall']['normalized']['cer']:.4f}", flush=True)
            if cer < best_cer:
                best_cer, best_epoch, stale = cer, epoch, 0
                save(net, out / "best", meta, args.min_free_gb)
                run["best_val_report"] = report
            else:
                stale += 1
            save(net, out / "latest", meta, args.min_free_gb)
            run["peak_vram_gb"] = torch.cuda.max_memory_allocated() / 1e9 if device.type == "cuda" else None
            run["duration_s"] = round(time.time() - started, 1)
            write_run()
            if stale >= args.patience or (args.max_steps and step >= args.max_steps):
                break
    except torch.cuda.OutOfMemoryError:
        run["status"] = "out_of_memory"
        run["advice"] = "add --grad-checkpointing, lower --rank, or lower --max-label-tokens"
        write_run()
        print(run["advice"], file=sys.stderr)
        return 3

    run.update(status="completed", best_epoch=best_epoch, best_val_cer_strict=best_cer,
               best_adapter_sha256=sha256_file(out / "best" / vlm.ADAPTER),
               disk_gb=round(sum(f.stat().st_size for f in out.rglob("*") if f.is_file()) / 1e9, 3))
    write_run()
    print(f"done: best epoch {best_epoch}, val CER {best_cer:.4f}, run {run_path}")
    return 0


def export(args) -> int:
    """Merge the best adapter into its base model and package it (scribe-model/1) for Stage D and graduation."""
    run_dir, out = pathlib.Path(args.export), pathlib.Path(args.out)
    run = json.loads((run_dir / "run.json").read_text(encoding="utf-8"))
    if run.get("status") != "completed" or run.get("kind") != "vlm-lora":
        print("only completed train_vlm.py runs can be exported", file=sys.stderr)
        return 2
    best = run_dir / "best"
    if sha256_file(best / vlm.ADAPTER) != run["best_adapter_sha256"]:
        print("best adapter does not match the hash recorded at the end of training", file=sys.stderr)
        return 2
    if out.exists():
        print(f"{out} exists; exports are never overwritten", file=sys.stderr)
        return 2
    base_dir = vlm.snapshot_dir(run["base"])
    need = sum(f.stat().st_size for f in base_dir.iterdir()) / 1e9
    out.parent.mkdir(parents=True, exist_ok=True)
    if free_gb(out.parent) - need < args.min_free_gb:
        print(f"exporting {need:.1f} GB would leave less than the {args.min_free_gb} GB free-space reserve", file=sys.stderr)
        return 2
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    _, net, family = vlm.load(str(best), device)
    vlm.merge_lora(net)
    tmp = out.with_name(out.name + ".partial")
    shutil.rmtree(tmp, ignore_errors=True)
    net.to(torch.bfloat16).save_pretrained(tmp, safe_serialization=True, max_shard_size="50GB")
    # Keep the frozen base tensors transformers does not load (candle's paddleocr_vl needs some of them).
    merged = load_file(tmp / "model.safetensors")
    for src in sorted(base_dir.glob("*.safetensors")):
        with safe_open(str(src), "pt") as f:
            for key in f.keys():
                if key not in merged:
                    if key.removesuffix(".weight").rsplit(".", 1)[-1] in vlm.LORA_TARGETS and "language_model" in key:
                        raise RuntimeError(f"{key} was adapted but is missing from the merged weights")
                    merged[key] = f.get_tensor(key)
    save_file(merged, tmp / "model.safetensors", metadata={"format": "pt"})
    del merged
    for f in base_dir.iterdir():  # tokenizer, processor, chat template, licence: unchanged from the pinned base
        if f.is_file() and not f.name.endswith(WEIGHT_SUFFIXES) and not (tmp / f.name).exists():
            shutil.copy2(f, tmp / f.name)
    files = {f.name: sha256_file(f) for f in sorted(tmp.iterdir()) if f.is_file()}
    package = {
        "format": "scribe-model/1",
        "id": args.id or f"{family}-" + datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%d-%H%M%S"),
        "architecture": family,
        "base": run["base_repo"],
        "base_revision": run["base_revision"],
        "snapshot_sha256": run["snapshot_sha256"],
        "synthetic_data": bool(run.get("synthetic_data")),
        "training": {k: run[k] for k in ("kind", "base", "args", "versions", "normalization", "best_epoch", "best_val_cer_strict",
                                         "best_val_report", "train_examples", "val_examples", "skipped_long_labels",
                                         "trainable_parameters", "peak_vram_gb", "duration_s", "best_adapter_sha256") if k in run},
        "runtime": {"engine": "candle (Stage D port pending)", "prompt": vlm.PROMPTS[family], "max_new_tokens": 128, "decoding": "greedy"},
        "files": files,
    }
    (tmp / "model.json").write_text(json.dumps(package, indent=2, ensure_ascii=False), encoding="utf-8")
    tmp.rename(out)
    print(f"exported {package['id']} to {out}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", default="paddleocr-vl-1.6", help="manifest ID of the base model")
    ap.add_argument("--snapshot")
    ap.add_argument("--out", required=True)
    ap.add_argument("--export", metavar="RUN", help="merge and package a completed run instead of training")
    ap.add_argument("--id", help="model ID for --export")
    ap.add_argument("--epochs", type=int, default=6)
    ap.add_argument("--max-steps", type=int, default=0, help="stop after this many optimizer steps (smoke tests)")
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--accum", type=int, default=16, help="lines per optimizer step (one line per forward pass)")
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--alpha", type=float, default=32)
    ap.add_argument("--grad-checkpointing", action="store_true")
    ap.add_argument("--max-label-tokens", type=int, default=128)
    ap.add_argument("--patience", type=int, default=2, help="epochs without validation improvement before stopping")
    ap.add_argument("--eval-limit", type=int, default=0)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--min-free-gb", type=float, default=30.0)
    args = ap.parse_args()
    if args.export:
        return export(args)
    if not args.snapshot:
        ap.error("--snapshot is required for training")
    return train(args)


if __name__ == "__main__":
    os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
    sys.exit(main())
