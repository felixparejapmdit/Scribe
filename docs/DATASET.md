# Dataset and annotation
Start with 50–100 representative letters, subject to size and authorization. Scan regular pages at 300 DPI, difficult pages 400–600 DPI if useful; preserve originals. Record document/page IDs, pseudonymous writer group, region polygon, reading order, transform version, exact text, language/style, legibility, reviewer, authorization, provenance and revision. Use AI pre-labeling only as a draft; independent reviewer verifies. Preserve spelling, punctuation, names, dates and line breaks. Mark unreadable spans [Hindi mabasa] in display; exclude unresolved spans from supervised labels or use an explicitly evaluated masking policy. Never train the literal placeholder as handwriting. Allow split/merge/redraw regions.
Group by writer and document; deduplicate before approximate 80/10/10 train/validation/test split. Lock test data; augmentation only in train. If writer identity unknown, group conservatively and report leakage risk. Benchmark labels may not leak into training if reserved for evaluation. Milestones: 500–1,000 benchmark lines; 2k experimental, 5k expanded, 10k pilot, 25k/50k future verified lines, not guaranteed counts. Store manifests referencing immutable originals and transforms; generate crops on demand or bounded cache. Version membership and labels immutably; record withdrawals and assess retraining needs. Separate transcription permission from training permission.




The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Gemini is the required reference teacher integration; transfers require approval. Rust production inference is required; ONNX is a candidate runtime. Include Rust build and export peaks in storage estimates.
