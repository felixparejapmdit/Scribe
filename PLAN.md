# Scribe v2.0 — Project plan

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine. Preserve the existing Rust application; audit before selecting frameworks.

Desktop-first Rust application for faithful Tagalog correspondence transcription. Gemini API is the reference teacher; Python/PyTorch trains a specialized student; Rust performs offline production inference. Investigate ONNX Runtime and justify alternatives. No Python installation for end users. Preserve existing working components. No mandatory web app, PWA, FastAPI, PostgreSQL or server deployment.

Retained planning constraints: RTX 3070 Laptop 8 GB VRAM, reported 160 GB free, 30 GB initial and 50 GB cumulative initial training budgets, 30 GB free headroom, source target under 100 MB, 1,000+ mixed letters without verified ground truth, 6–20 internal users. Verify actual resources. No Docker initially. Standalone access controls where appropriate; audit shared versus single-user desktop usage before selecting database and account architecture.

Implement the ten milestones in TASKS.md. Gemini reference workflow is required, but actual external transfer requires organizational/document authorization, secure credentials and approved provider terms/cost. Human verification is mandatory before training. Formal graduation requires configured CER/WER targets, meeting or exceeding agreed Gemini baseline, category regression checks, reproducible artifacts and integration tests. Experimental local builds may be tested before graduation but are not production releases. No accuracy claims without evidence.

**Amendment 1 (2026-11-29) supersedes conflicting text above.**
- **Dataset:** Antigravity Desktop prepares draft transcriptions in pre-production, and the Gemini API teacher becomes optional.
- **Model:** a lightweight vision-language model is selected and fine-tuned until it reaches the near-100% target on independent unseen documents. That target must be demonstrated.
- **Production:** the production app embeds that validated model, runs fully offline and is deployed only after its gates pass.
- **Separation:** Scribe Studio (training environment) and the production app stay separate.

See PROJECT_PLAN.md (milestones 11–15).

Phase 0 is read-only. Report architecture, dependencies, risks, storage and roadmap; wait for approval before changes or installs. Existing repository has not been inspected. See PROJECT_DIRECTIVE.md for full requirements and docs/ for supporting specifications.
