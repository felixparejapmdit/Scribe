# Model selection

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




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Preserve the existing Rust application; audit before selecting frameworks.

Antigravity Desktop drafts reference transcriptions in pre-production (Amendment 1); the Gemini API teacher remains an optional pre-production tool. Every transfer of letters requires approval, and neither is used by the production app. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
