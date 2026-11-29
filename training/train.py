"""Fine-tune a pretrained TrOCR model on a Scribe dataset snapshot.

Reads only train.jsonl and val.jsonl; the test split is never opened here.
Writes <out>/best (lowest validation CER, strict), <out>/latest, and <out>/run.json with full provenance.

Example:
  training/.venv/Scripts/python training/train.py --snapshot C:/ScribeData/datasets/v0003 --out C:/ScribeData/checkpoints/run-001
"""

from __future__ import annotations

import argparse
import hashlib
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

from scribe_train import model_cache  # noqa: E402,F401  (shared model cache, offline; before transformers)
import torch  # noqa: E402
import transformers  # noqa: E402
from transformers import TrOCRProcessor, VisionEncoderDecoderModel  # noqa: E402

from scribe_train import metrics  # noqa: E402
from scribe_train.data import Snapshot, augment  # noqa: E402

BASE = "microsoft/trocr-base-handwritten"
# Pinned revision (MIT licence; safetensors weights). Change only deliberately and record why.
BASE_REVISION = "eaacaf452b06415df8f10bb6fad3a4c11e609406"


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load(base: str, revision: str | None):
    processor = TrOCRProcessor.from_pretrained(base, revision=revision)
    model = VisionEncoderDecoderModel.from_pretrained(base, revision=revision, use_safetensors=True)
    tok = processor.tokenizer
    # Keep the pretrained model's own token conventions (TrOCR starts decoding from </s>);
    # overriding them would handicap the zero-shot baseline. Only fill values that are missing.
    gen, dec = model.generation_config, model.config.decoder
    start = gen.decoder_start_token_id if gen.decoder_start_token_id is not None else dec.decoder_start_token_id
    pad = gen.pad_token_id if gen.pad_token_id is not None else tok.pad_token_id
    eos = gen.eos_token_id if gen.eos_token_id is not None else tok.sep_token_id
    for cfg in (model.config, gen):
        cfg.decoder_start_token_id, cfg.pad_token_id, cfg.eos_token_id = start, pad, eos
    return processor, model


@torch.no_grad()
def predict(model, processor, images, device, max_new_tokens=128, num_beams=1, batch=8):
    model.eval()
    out = []
    for i in range(0, len(images), batch):
        pv = processor(images=images[i : i + batch], return_tensors="pt").pixel_values.to(device)
        with torch.autocast(device.type, dtype=torch.bfloat16, enabled=device.type == "cuda"):
            ids = model.generate(pv, max_new_tokens=max_new_tokens, num_beams=num_beams)
        out += processor.batch_decode(ids, skip_special_tokens=True)
    return out


def evaluate(model, processor, snap: Snapshot, rows, device, limit=None):
    rows = rows[:limit] if limit else rows
    preds = predict(model, processor, [snap.image(r) for r in rows], device)
    report = metrics.Report()
    for r, p in zip(rows, preds):
        report.add(r["text"], p, [f"letter:{r['letter_id']}"] + [f"{k}:{v}" for k, v in sorted(r.get("categories", {}).items())])
    return report.as_dict(), list(zip(rows, preds))


def free_gb(path: pathlib.Path) -> float:
    return shutil.disk_usage(path).free / 1e9


def save(model, processor, dest: pathlib.Path, min_free_gb: float):
    need = sum(p.numel() * p.element_size() for p in model.parameters()) / 1e9 + 0.1
    if free_gb(dest.parent) - need < min_free_gb:
        raise RuntimeError(f"saving {need:.1f} GB would leave less than the {min_free_gb} GB free-space reserve")
    tmp = dest.with_name(dest.name + ".partial")
    shutil.rmtree(tmp, ignore_errors=True)
    model.save_pretrained(tmp, safe_serialization=True)
    processor.save_pretrained(tmp)
    shutil.rmtree(dest, ignore_errors=True)
    tmp.rename(dest)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--snapshot", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--base", default=BASE)
    ap.add_argument("--revision", default=BASE_REVISION)
    ap.add_argument("--epochs", type=int, default=6)
    ap.add_argument("--max-steps", type=int, default=0, help="stop after this many optimizer steps (smoke tests)")
    ap.add_argument("--lr", type=float, default=3e-5)
    ap.add_argument("--batch", type=int, default=4)
    ap.add_argument("--accum", type=int, default=4)
    ap.add_argument("--train-encoder", action="store_true", help="also fine-tune the vision encoder (more VRAM)")
    ap.add_argument("--grad-checkpointing", action="store_true")
    ap.add_argument("--max-label-tokens", type=int, default=128)
    ap.add_argument("--patience", type=int, default=2, help="epochs without validation improvement before stopping")
    ap.add_argument("--eval-limit", type=int, default=0)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--min-free-gb", type=float, default=30.0)
    args = ap.parse_args()

    out = pathlib.Path(args.out)
    if out.exists() and any(out.iterdir()):
        print(f"{out} is not empty; choose a new run directory", file=sys.stderr)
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

    run = {
        "status": "running",
        "base": args.base,
        "base_revision": args.revision,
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

    processor, model = load(args.base, args.revision)
    tok = processor.tokenizer
    if not args.train_encoder:
        for p in model.encoder.parameters():
            p.requires_grad = False
    if args.grad_checkpointing:
        model.gradient_checkpointing_enable()
    model.to(device)

    # Never truncate a target silently: lines whose label is too long are left out and counted.
    examples, skipped_long = [], 0
    for r in train_rows:
        ids = tok(r["text"]).input_ids
        if len(ids) > args.max_label_tokens:
            skipped_long += 1
            continue
        examples.append((r, ids))
    run["skipped_long_labels"] = skipped_long
    run["train_examples"], run["val_examples"] = len(examples), len(val_rows)

    trainable = [p for p in model.parameters() if p.requires_grad]
    run["trainable_parameters"] = sum(p.numel() for p in trainable)
    opt = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.01)
    steps_per_epoch = math.ceil(len(examples) / (args.batch * args.accum))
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
            model.train()
            rng.shuffle(examples)
            losses = []
            for i in range(0, len(examples), args.batch):
                chunk = examples[i : i + args.batch]
                pv = processor(images=[augment(snap.image(r), rng) for r, _ in chunk], return_tensors="pt").pixel_values.to(device)
                width = max(len(ids) for _, ids in chunk)
                labels = torch.full((len(chunk), width), -100, dtype=torch.long)
                for j, (_, ids) in enumerate(chunk):
                    labels[j, : len(ids)] = torch.tensor(ids)
                with torch.autocast(device.type, dtype=torch.bfloat16, enabled=device.type == "cuda"):
                    loss = model(pixel_values=pv, labels=labels.to(device)).loss / args.accum
                loss.backward()
                losses.append(loss.item() * args.accum)
                if (i // args.batch + 1) % args.accum == 0 or i + args.batch >= len(examples):
                    torch.nn.utils.clip_grad_norm_(trainable, 1.0)
                    opt.step()
                    sched.step()
                    opt.zero_grad(set_to_none=True)
                    step += 1
                    if step % 10 == 0:
                        print(f"epoch {epoch} step {step}/{total_steps} loss {sum(losses[-10:]) / len(losses[-10:]):.4f}", flush=True)
                    if args.max_steps and step >= args.max_steps:
                        break
            report, _ = evaluate(model, processor, snap, val_rows, device, args.eval_limit or None)
            cer = report["overall"]["strict"]["cer"]
            run["history"].append({"epoch": epoch, "steps": step, "train_loss": sum(losses) / max(1, len(losses)), "val": report["overall"]})
            print(f"epoch {epoch}: val CER strict {cer:.4f} normalized {report['overall']['normalized']['cer']:.4f}", flush=True)
            if cer < best_cer:
                best_cer, best_epoch, stale = cer, epoch, 0
                save(model, processor, out / "best", args.min_free_gb)
                run["best_val_report"] = report
            else:
                stale += 1
            save(model, processor, out / "latest", args.min_free_gb)
            run["peak_vram_gb"] = torch.cuda.max_memory_allocated() / 1e9 if device.type == "cuda" else None
            run["duration_s"] = round(time.time() - started, 1)
            write_run()
            if stale >= args.patience or (args.max_steps and step >= args.max_steps):
                break
    except torch.cuda.OutOfMemoryError:
        run["status"] = "out_of_memory"
        run["advice"] = "reduce --batch (raise --accum to keep the effective batch), add --grad-checkpointing, keep the encoder frozen, or lower --max-label-tokens"
        write_run()
        print(run["advice"], file=sys.stderr)
        return 3

    best = out / "best" / "model.safetensors"
    run.update(
        status="completed",
        best_epoch=best_epoch,
        best_val_cer_strict=best_cer,
        best_weights_sha256=sha256_file(best),
        disk_gb=round(sum(f.stat().st_size for f in out.rglob("*") if f.is_file()) / 1e9, 2),
    )
    write_run()
    print(f"done: best epoch {best_epoch}, val CER {best_cer:.4f}, run {run_path}")
    return 0


if __name__ == "__main__":
    os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
    sys.exit(main())
