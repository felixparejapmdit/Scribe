# Training on 8 GB VRAM

**Amendment 1 (2026-11-29): training is a pre-production phase (M14).**
- **The loop:** fine-tune the selected model, evaluate on independent unseen documents, analyze the errors, fix the dataset or the model, and retrain. Repeat until the owner-set graduation thresholds pass. Near-100% (for example strict CER ≤ 1%) is the target, not an assumption. Every iteration's numbers are recorded, including failures.
- **Optimizing for local inference:** greedy decoding limits, reduced precision or quantization (with parity re-measured), and GPU inference if approved. Memory and latency must fit the production machine.
- **Separation:** training runs only in the separate `training/` environment, never in the production app.
Use PyTorch, Transformers and PEFT where compatible. Start with FP16, physical batch 1, gradient accumulation 8–16, gradient checkpointing if supported, frozen encoder or LoRA on validated target layers. Try learning rates 1e-5 to 5e-5 and 3–10 epochs as experimental ranges, early stopping on validation CER. Run a short memory/disk smoke test before full training. No full large-model training. On OOM stop safely, reduce batch/sequence limits without truncating labels silently, freeze more layers or propose TrOCR Small/Kraken. Monitor thermal limits and worker availability; schedule training off-hours. Never train and infer concurrently on the same GPU initially.
Record base revision, tokenizer, preprocessing, dataset manifest hash, split, seed, hyperparameters, software versions, peak memory, duration, metrics and checkpoint hashes. Keep best candidate, latest recovery and approved model; deduplicate shared weights. Verify recovery before pruning. Evaluate validation during experiments; locked test only at release gates. Compare candidate to baseline on identical samples and normalization. Admin approval required to activate; retain previous approved model for rollback. No automatic learning from unverified corrections.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Preserve the existing Rust application; audit before selecting frameworks.

Antigravity Desktop drafts reference transcriptions in pre-production (Amendment 1); the Gemini API teacher remains an optional pre-production tool. Every transfer of letters requires approval, and neither is used by the production app. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
