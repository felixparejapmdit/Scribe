# Rust production inference

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Required local offline Rust engine. Investigate ONNX encoder/decoder export, autoregressive decoding, tokenizer and preprocessing parity, dynamic shapes, CPU/CUDA execution provider compatibility and quantization. Compare logits/text and end-to-end CER, latency, RAM/VRAM and disk with Python reference. Justify alternative runtime before adoption. Package versioned weights, tokenizer, preprocessing config, checksums, license and runtime dependencies; clean-machine install without Python. Batch jobs, progress, cancellation, integrity checks, error recovery and rollback required.
