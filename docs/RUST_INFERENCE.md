# Rust production inference

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine.

Original requirement: a local, offline Rust engine; investigate ONNX export and ONNX Runtime; justify any alternative runtime before adopting it; verify tokenizer and preprocessing parity against the Python reference; package versioned weights with checksums; no Python for end users; batch jobs, progress, cancellation, integrity checks and rollback.

## Decision: candle (pure Rust) instead of ONNX Runtime

Decided in Milestone 7 (2026-11-28), before implementation, for these reasons:

1. **No export step.** candle 0.11.1 (MIT/Apache-2.0) includes a TrOCR implementation with a KV cache and loads the `model.safetensors` that `training/train.py` writes. ONNX would need an export of the cached decoder through `optimum-onnx` 0.1.0, which is untested with transformers 5.x, plus a separate parity investigation of that export.
2. **Less to ship and store.** There is no second copy of the weights per model version (about 1.3 GB each) and no ONNX Runtime DLL.
3. **Fewer downloads** on a slow connection (about 0.3 MB/s measured).

Costs accepted: CPU speed may be lower than ONNX Runtime, and GPU inference with candle needs the CUDA toolkit at build time (not installed), so production inference is CPU-only for now. Python parity still has to be proven, exactly as it would be for ONNX.

## Implementation (`crates/scribe-core/src/infer.rs`)

- **Loading.** `models::verify` re-checks every file's SHA-256 before loading. The loader reads `config.json` (the encoder and decoder configuration) and `generation_config.json` (start and end tokens).
- **Image settings.** These come from `preprocessor_config.json`, or `processor_config.json` for transformers 5.
- **Tokenizer.** `vocab.json` or `tokenizer.json` is read, then decoded with a byte-level BPE decoder of about 30 lines (no `tokenizers` crate).
- **Preprocessing.** Resize to 384×384 with a triangle (bilinear) filter, then rescale and normalize using the model's own mean and standard deviation.
- **Decoding.** Greedy decoding with the KV cache, capped at `runtime.max_new_tokens` from the model package.
- **Line crops.** `lines::crop_band`, the same function that makes dataset crops, so training and production see identical geometry. Each band is trimmed horizontally to its ink.
- **Pipeline.** Uses the saved line layout if a reviewer made one, otherwise automatic detection. Recognition never holds the database lock, and progress and cancellation work per line.
- **Model rules.** Only the active, approved model transcribes by default. A candidate can run only in explicit experimental mode, and its transcripts are labelled `EXPERIMENTAL`.

## Measurements (2026-11-28, i9-10980HK CPU, RTX 3070 Laptop)

| Check | Result |
|---|---|
| Parity: base TrOCR, 40 synthetic validation lines, Rust vs Python (CPU, fp32) | 80% of lines identical, **disagreement CER 0.89%** (gate ≤ 1%): **pass** |
| CER vs reference on the same 40 lines | Rust 6.36%, Python 6.49% |
| Speed: Rust CPU, release build | about 3.5–4 s per line (a 30-line letter takes about 2 minutes) |
| Speed: Python CPU / Python GPU | about 2.8 s per line / 0.12 s per line |

The remaining differences are close calls caused by resize-filter rounding (PIL vs the `image` crate).

**CPU speed is the main limitation.** Options, in order of expected benefit:

1. Build candle with CUDA once the CUDA toolkit is installed (about 3 GB; needs approval).
2. Int8 quantization of the decoder.
3. Batching several lines per encoder pass.

None of these has been measured yet.

Run the parity check before every release, with the candidate model:

```
cargo build --release -p scribe-core --example recognize
training/.venv/Scripts/python training/parity.py --model <model dir> --snapshot <snapshot> --split val --limit 40 \
    --rust-bin target/release/examples/recognize.exe --out parity.json
```
