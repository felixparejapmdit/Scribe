# Training on 8 GB VRAM
Use PyTorch, Transformers and PEFT where compatible. Start with FP16, physical batch 1, gradient accumulation 8–16, gradient checkpointing if supported, frozen encoder or LoRA on validated target layers. Try learning rates 1e-5 to 5e-5 and 3–10 epochs as experimental ranges, early stopping on validation CER. Run a short memory/disk smoke test before full training. No full large-model training. On OOM stop safely, reduce batch/sequence limits without truncating labels silently, freeze more layers or propose TrOCR Small/Kraken. Monitor thermal limits and worker availability; schedule training off-hours. Never train and infer concurrently on the same GPU initially.
Record base revision, tokenizer, preprocessing, dataset manifest hash, split, seed, hyperparameters, software versions, peak memory, duration, metrics and checkpoint hashes. Keep best candidate, latest recovery and approved model; deduplicate shared weights. Verify recovery before pruning. Evaluate validation during experiments; locked test only at release gates. Compare candidate to baseline on identical samples and normalization. Admin approval required to activate; retain previous approved model for rollback. No automatic learning from unverified corrections.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Gemini is the required reference teacher integration; transfers require approval. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
