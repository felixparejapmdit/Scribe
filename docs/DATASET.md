# Dataset and annotation

**Amendment 1 (2026-11-29):**
- **Drafts:** in pre-production, Antigravity Desktop drafts line transcriptions through the Studio exchange (M11, see TEACHER_STUDENT.md).
- **Verification:** drafts are pre-labels only. Reviewers correct and verify every line against the image before it becomes a training pair.
- **Contents:** the dataset is verified pairs of handwritten line image and transcription, grouped and split as below. It is validated (alignment, coverage, leakage) before any training run.
Start with 50–100 representative letters, subject to size and authorization. Scan regular pages at 300 DPI, difficult pages 400–600 DPI if useful; preserve originals. Record document/page IDs, pseudonymous writer group, region polygon, reading order, transform version, exact text, language/style, legibility, reviewer, authorization, provenance and revision. Use AI pre-labeling only as a draft; independent reviewer verifies. Preserve spelling, punctuation, names, dates and line breaks. Mark unreadable spans [Hindi mabasa] in display; exclude unresolved spans from supervised labels or use an explicitly evaluated masking policy. Never train the literal placeholder as handwriting. Allow split/merge/redraw regions.
Group by writer and document; deduplicate before approximate 80/10/10 train/validation/test split. Lock test data; augmentation only in train. If writer identity unknown, group conservatively and report leakage risk. Benchmark labels may not leak into training if reserved for evaluation. Milestones: 500–1,000 benchmark lines; 2k experimental, 5k expanded, 10k pilot, 25k/50k future verified lines, not guaranteed counts. Store manifests referencing immutable originals and transforms; generate crops on demand or bounded cache. Version membership and labels immutably; record withdrawals and assess retraining needs. Separate transcription permission from training permission.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications, and its Amendment 1 (2026-11-29) takes precedence over everything else: datasets are prepared with Antigravity Desktop before production, the training environment stays separate, and the production app runs offline with an embedded, validated model. Preserve the existing Rust application; audit before selecting frameworks.

Antigravity Desktop drafts reference transcriptions in pre-production (Amendment 1); the Gemini API teacher remains an optional pre-production tool. Every transfer of letters requires approval, and neither is used by the production app. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
