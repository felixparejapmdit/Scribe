# Scribe training (administrators only)

End users never need Python. These tools train and package the student model on a workstation with an NVIDIA GPU.

## Setup (once)

```
python -m venv training/.venv
training/.venv/Scripts/python -m pip install --no-cache-dir -r training/requirements.txt
```

Use Python 3.11 and an NVIDIA driver that supports CUDA 13.0. This needs about 3.2 GB for PyTorch 2.14.1 (CUDA 13.0) and transformers 5.24.1.

Models come only from the pinned manifests in `model-manifests/`, into the shared model cache (`SCRIBE_MODEL_CACHE`, default `training/.hf-cache`, budget 15 GB). Training tools run offline, so fetch first:

```
training/.venv/Scripts/python training/fetch_models.py list
training/.venv/Scripts/python training/fetch_models.py fetch trocr-base-handwritten     # 1.33 GB, MIT
training/.venv/Scripts/python training/fetch_models.py fetch qwen3-vl-2b-instruct paddleocr-vl-1.6   # M13 candidates
```

Every file is checked against its manifest checksum, and repository Python code is never downloaded. See docs/REPOSITORY.md.

## Workflow

1. **Dataset.** In pre-production (directive Amendment 1), drafts come from Antigravity Desktop through the Studio exchange (M11), from Gemini, or from a reviewer typing them. Training never starts from drafts. In Scribe, verify transcripts, save line layouts and grant training permission, then go to **Dataset → Create snapshot**. Snapshots are immutable, and `test.jsonl` is never read by training.
2. **Train.** Use **Models → Training → Start training run**, or the command line:
   ```
   training/.venv/Scripts/python training/train.py --snapshot <data>/datasets/v0001 --out <data>/checkpoints/run-0001
   ```
   The defaults are bf16, a frozen encoder, batch 4 × accumulation 4, learning rate 3e-5, up to 6 epochs, and early stopping on strict validation CER. Over-long labels are skipped and counted, never truncated. Training refuses to start or save if free disk space would drop below 30 GB. `run.json` records the snapshot hash, seed, versions, peak VRAM, duration, history and the SHA-256 of the best weights.
3. **Package.** Use **Export and register as candidate**, or:
   ```
   python training/export_model.py --run <run dir> --out <exports>/<model id>
   ```
4. **Graduate.** Under **Models**, use **Transcribe test letters** (this runs the Rust engine on the held-out letters), then **Run graduation evaluation**. Only a passing report plus a named approver can activate a model.

## Other tools

| Script | Purpose |
|---|---|
| `evaluate.py` | Line and page CER/WER, line fidelity (multi-line, over-long and empty outputs), speed, peak VRAM and RAM on a split. `--model` is a manifest ID (zero-shot baseline), a TrOCR checkpoint or a `train_vlm.py` checkpoint; `--device cpu` measures CPU speed. The test split needs `--release-gate`. |
| `benchmark.py` | Stage B (M13): every candidate on the same split, one process each, written to `benchmark.json` and `benchmark.md`. Accuracy counts only on human-verified lines. |
| `train_vlm.py` | Stage C (M14): LoRA fine-tuning of `qwen3-vl-2b-instruct` or `paddleocr-vl-1.6` (frozen base, adapters on the language model, written in `scribe_train/vlm.py`, so no `peft`). `--export RUN --out DIR` merges the best adapter into a full model with `model.json` for Stage D and graduation. |
| `parity.py` | Rust (candle) vs Python agreement on the same images. A release gate: disagreement CER ≤ 1%. |
| `make_synthetic_snapshot.py` | Synthetic font-rendered lines for pipeline smoke tests only. Marked `synthetic`, so it can never graduate. |
| `tests/test_metrics.py` | Metric definitions, checked against the same fixture as the Rust implementation. |
| `tests/test_lora.py` | LoRA wrapping, adapter save and load, and merge (training venv). |

## Measured smoke run (synthetic data, 2026-11-28)

| Item | Value |
|---|---|
| Data | 400 train and 60 validation synthetic lines (system handwriting fonts) |
| Zero-shot base model (validation) | strict CER 6.82%, normalized CER 3.63%, strict WER 58.4%, 0.12 s/line on GPU |
| Fine-tuning | 3 epochs, 75 optimizer steps, 81.8 s, **peak VRAM 5.40 GB**, 247M trainable parameters (encoder frozen) |
| Checkpoints | 2.68 GB (best + latest) |
| Validation CER after fine-tuning | 0.05% |

**The synthetic validation numbers say nothing about real handwriting.** Training and validation come from the same font generator, so the model mostly learns the fonts. The run shows that the pipeline works within the 8 GB GPU.

When the fine-tuned model ran in the Scribe release build on a real page layout, it read the words largely correctly but invented trailing numbers on full-width line crops it had never seen in training. That led to trimming line crops to the ink, in both dataset snapshots and inference. Real accuracy can only be measured on human-verified letters.
