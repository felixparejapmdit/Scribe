# Model selection
Primary candidate: microsoft/trocr-base-handwritten (line-level recognition). Initial supporting detector: lightweight PaddleOCR text detection; benchmark handwritten lines and allow manual region editing. Download only one verified weight format per model, pinned revision. TrOCR Small is a fallback/baseline downloaded only when justified. Kraken is an alternative trainable HTR candidate. Qwen3-VL-2B, Chandra OCR 2 and TrOCR Large are deferred; no automatic downloads. Review actual model and dependency licenses before internal use, including redistribution and derivative restrictions. Links: https://huggingface.co/microsoft/trocr-base-handwritten ; https://github.com/PaddlePaddle/PaddleOCR .
Benchmark real Tagalog/Taglish, print/cursive/mixed, difficult and faded documents. Measure page and line accuracy, missing regions, reading order, peak VRAM, cold/warm latency and disk. Do not assume English pretrained recognition transfers well. Confidence is a review signal, not proof. Never use a language model to invent unreadable text. Select production model by measured quality and resource fit.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Gemini is the required reference teacher integration; transfers require approval. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
