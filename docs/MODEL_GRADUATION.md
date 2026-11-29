# Graduation

**Owner decisions: the accuracy gate is strict CER ≤ 1% (2026-11-29), plus WER ≤ 3%, correct legible names, dates and numbers, and zero fabricated passages (2026-11-30).** WER is strict unless the owner decides otherwise. Only test letters with a blind reference count (typed before any machine draft existed). Only a model that passes replaces Gemini as the production engine (Phase 5 of the clarification in PROJECT_DIRECTIVE.md). The gate is measured on independent, previously unseen, human-verified test letters (scribe-norm-1 strict mode: no case or punctuation folding). The following are always reported next to it and judged by the owner:
- normalized CER;
- strict and normalized WER, and exact line match;
- CER on names, dates and numbers;
- inserted text (characters not in the reference) and lines missed or added;
- the worst letter and the worst writer group;
- CPU time per line and per page.

The test-set references are typed by **authorized human reviewers without AI drafts**. The Studio graduation defaults (`GraduationConfig`) follow this at M14.

**Amendment 1 (2026-11-29):**
- **Gate:** graduation decides which model the production build may embed. A candidate passes only when it meets owner-set CER/WER thresholds on independent, previously unseen, human-verified test documents. The target is near-100% accuracy (for example strict CER ≤ 1%), and it must be demonstrated, never assumed.
- **Further requirements:** no significant category regression, a validated reproducible artifact, parity of the Rust runtime (≤ 1%), the performance and memory budget, integration tests and administrator approval.
- **Teacher comparison:** Antigravity or Gemini output on the same letters is reported as a comparison and no longer blocks graduation. The text below applies where it does not conflict with this.

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Its clarification (owner, 2026-11-30) fixes the order: the existing Gemini transcription stays the working engine until a custom-trained model passes independent evaluation, and the experimental English TrOCR base model is never the default engine. Preserve the existing Rust application; audit before selecting frameworks.

Compare Gemini, candidate and previous student against the same independent human-verified held-out letters. Group by source and writer where possible. Report strict and normalized CER/WER, exact match, per-document/category errors, missing lines, critical names/dates/numbers, speed, VRAM and memory. Lock normalization and thresholds before test. Production promotion requires configured CER/WER targets, meets or exceeds agreed Gemini baseline, no significant category regression, validated reproducible artifact, integration tests and administrator approval. If teacher authorization or parity is absent, graduation is blocked; experimental builds remain non-production. Keep previous working version and test rollback.
