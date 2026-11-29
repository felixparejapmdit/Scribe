# Model selection

**Owner decisions (2026-11-29), after the root-cause investigation (TASKS.md):**
- **Approved for download** (with storage limits) and pinned in `model-manifests/`. Both licences were read from the official model cards; neither model is gated.
  - **Qwen3-VL-2B-Instruct**: Apache-2.0, commit `89644892`, 4.27 GB.
  - **PaddleOCR-VL-1.6**: Apache-2.0, commit `132c45f5`, 1.93 GB. Same architecture as PaddleOCR-VL 0.9B; the Paddle-format layout model is not fetched.
- **Both** run natively in transformers 5.24.1, so no repository code is downloaded or run, and both have implementations in candle 0.11.1 (`qwen3_vl`, `paddleocr_vl`). Those must pass a layer-by-layer parity check before use: candle's own TrOCR silently ignored 120 trained bias tensors (`crates/scribe-core/src/trocr.rs`).
- **Excluded:** Qwen2.5-VL-3B-Instruct, whose Qwen Research License allows only non-commercial research or evaluation, and which has no candle implementation.
- **Baseline:** TrOCR-base-handwritten, fine-tuned. Its pretrained form reads English handwriting only and is never the production model as is.
- **No new dependency:** LoRA fine-tuning is written in `training/scribe_train/vlm.py` (about 60 lines, unit-tested) instead of adding `peft`, and both models load with Pillow-only image processors, so torchvision is not needed either. QLoRA (4-bit, `bitsandbytes`) is not needed: LoRA on the bf16 model fits in 8 GB (TASKS.md).

**Stage B and D status (2026-11-29).** Both models run zero-shot and fine-tune within 8 GB. Their synthetic-line costs are in TASKS.md ("Stages A–D started"). The choice between them waits for verified lines. What each would need in Rust:

| | PaddleOCR-VL-1.6 | Qwen3-VL-2B-Instruct |
|---|---|---|
| candle 0.11.1 | `paddleocr_vl`: full model with greedy generation and KV cache | `qwen3_vl`: forward pass only; generation, KV handling and multimodal position bookkeeping must be written |
| Still to port in Scribe | Image preprocessing: Pillow-exact BICUBIC, `smart_resize` to multiples of 28 within 112,896–1,003,520 pixels, 14 px patches, mean and std 0.5. Fixed prompt token IDs. SentencePiece decoding. Layer-by-layer parity like TrOCR | The same, plus the generation loop. Byte-level BPE decoding |
| Installer | 1.93 GB (bf16), fits the current 2 GB limit | 4.27 GB (bf16): needs quantization or a model file shipped beside the installer |
| CPU (fp32, Python) | 2.8 s/line, 4.4 GB RAM | 5.7 s/line, 9.4 GB RAM |

If verified lines show no clear accuracy advantage for Qwen3-VL, PaddleOCR-VL is the cheaper path for Stage D. The port is not started: it serves one model, and the choice is Stage B's.

**Amendment 1 (2026-11-29): select a lightweight vision-language (VL) model suitable for the available hardware (M13).**

- **Integrated baseline:** TrOCR-base-handwritten, an image-to-text transformer (ViT encoder + text decoder, about 334M parameters, MIT). It already runs in Rust (candle), fine-tunes in 5.4 GB of VRAM, and is embedded in development builds as the zero-shot placeholder.
- **Challengers:** one or two small general VLMs, each benchmarked only after owner approval to download. Examples are the deferred Qwen3-VL-2B and Chandra OCR 2 below, or another 0.25–3B OCR-capable VLM. Licence, redistribution terms and Rust runtime support are verified for each before download.
- **Selection criteria, measured on the same verified validation letters:**
  - strict and normalized CER/WER on Tagalog handwriting
  - fine-tuning peak VRAM (≤ 8 GB, LoRA or QLoRA allowed)
  - CPU and GPU latency per line and per page
  - RAM at inference
  - on-disk size (the installer limit is about 2 GB)
  - offline Rust inference support (candle, or ONNX Runtime if justified)
  - licence permitting internal use and bundling
- **Recording:** the decision and its measurements go into TASKS.md. A larger model must earn its cost in measured accuracy.
Primary candidate: microsoft/trocr-base-handwritten (line-level recognition). Initial supporting detector: lightweight PaddleOCR text detection; benchmark handwritten lines and allow manual region editing. Download only one verified weight format per model, pinned revision. TrOCR Small is a fallback/baseline downloaded only when justified. Kraken is an alternative trainable HTR candidate. Qwen3-VL-2B, Chandra OCR 2 and TrOCR Large are deferred; no automatic downloads. Review actual model and dependency licenses before internal use, including redistribution and derivative restrictions. Links: https://huggingface.co/microsoft/trocr-base-handwritten ; https://github.com/PaddlePaddle/PaddleOCR .
Benchmark real Tagalog/Taglish, print/cursive/mixed, difficult and faded documents. Measure page and line accuracy, missing regions, reading order, peak VRAM, cold/warm latency and disk. Do not assume English pretrained recognition transfers well. Confidence is a review signal, not proof. Never use a language model to invent unreadable text. Select production model by measured quality and resource fit.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine. Preserve the existing Rust application; audit before selecting frameworks.

Antigravity Desktop drafts reference transcriptions in pre-production (Amendment 1); the Gemini API teacher remains an optional pre-production tool. Every transfer of letters requires approval, and neither is used by the production app. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
