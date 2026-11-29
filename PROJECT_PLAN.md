# Scribe — Project plan

PROJECT_DIRECTIVE.md is the authoritative specification, and its **Amendment 1 (2026-11-29)** overrides anything that conflicts with it. Under the amendment:

- The AI training phase is completed before production.
- Datasets are prepared with Antigravity Desktop.
- A lightweight vision-language model is selected and fine-tuned until it reaches its accuracy target on unseen documents.
- The production app embeds only that validated model and runs offline, separate from all training tools.

This plan records the Milestone 1 audit outcome and the decisions that follow from it. Architecture details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Progress and gate evidence: [TASKS.md](TASKS.md).

## Audit outcome (2026-11-28)

- No existing Scribe/SulatAI Rust application exists on this workstation. `Scribe/` and `SulatAI/` contain documentation only; the 54 other `Cargo.toml` manifests under the user profile belong to unrelated projects. Scribe is therefore built fresh in this folder. Nothing existing is rewritten.
- Owner decisions: build fresh here; Tauri v2 desktop UI (same conventions as the owner's VSRPM app); private data root `C:\ScribeData` (override with `SCRIBE_DATA`).

## Measured environment

| Item | Value |
|---|---|
| GPU | RTX 3070 Laptop, 8 GB VRAM, driver 621.14, no CUDA toolkit |
| CPU / RAM | i9-10980HK, 31.8 GB (9.2 GB free with Docker + WSL running) |
| Disk | C: 154.2 GB free; 30 GB reserve leaves 124 GB usable |
| Toolchains | Rust 1.99.1 (MSVC), VS Build Tools 2019, Python 3.11.0, Node 24.16, Git 2.43 |
| Credentials | No Gemini/Google API key present |

## Decisions

| Area | Decision | Reason |
|---|---|---|
| UI | Tauri 2 + React 19 + TypeScript + Vite, plain CSS | Owner choice; rich text editing and accessibility for proofreading; native IPC, no server |
| Persistence | SQLite (rusqlite, bundled, WAL), large files outside the DB | Single workstation; transactional; no install |
| PDF | pdfium-render + PDFium chromium/8125 DLL | Permissive licences (MIT/Apache, BSD-3); MuPDF/PyMuPDF rejected (AGPL-3.0) |
| Originals | Copied once into `originals/<sha256>.<ext>`, read-only, never modified | Source preservation |
| Page images | Rendered on demand; render parameters recorded; disposable cache | 2,500 pages as 300 DPI PNG would be ~12 GB |
| Builds | **Scribe Studio** (pre-production: dataset, Antigravity exchange, optional Gemini teacher, training, graduation) and **Scribe** (production: import, segmentation, review, offline transcription with the embedded model, exports, backup), both from one codebase. The production build excludes teacher, training and network code (M12) | Amendment 1: training environment and production app stay separate |
| Dataset drafts | **Antigravity Desktop**, operated by the owner outside Scribe through a file exchange: Studio exports page and line images with a manifest, then imports the transcriptions back as drafts with provenance (M11). Humans review and verify every line | Amendment 1 §1 |
| Gemini teacher | Gemini REST `generateContent` (M3), kept as an optional Studio tool with the default-deny transfer gate; never in production | Preserves working code; Amendment 1 §3 |
| Student | A lightweight vision-language model chosen by measured benchmark (M13). TrOCR-base-handwritten (vision encoder + text decoder, 334M parameters, MIT) is the integrated baseline candidate: it fine-tunes in 5.4 GB VRAM and already runs in Rust | Amendment 1 §2; fits 8 GB |
| Embedded model | Bundled by the installer beside the exe in `models/builtin/` with `model.json` checksums, verified before every load. Development builds embed the base model as a placeholder (experimental mode only). A production installer embeds only a graduated, approved model (M15) | Amendment 1 §3–4 |
| Inference | **candle** (pure Rust TrOCR), adopted in M7 instead of ONNX Runtime | No export step or second weight copy; parity measured at 0.89% disagreement CER; see docs/RUST_INFERENCE.md |
| Training | Separate Python venv in `training/.venv`, base weights in `training/.hf-cache`; manifest/artifact contract | Rust stays the production runtime; private data stays in the data folder |

## Milestones

| # | Scope | Gate |
|---|---|---|
| 1 | Audit and architecture | This plan, ARCHITECTURE.md, owner approval |
| 2 | PDF/image ingestion, letter segmentation, segmentation editor | Folder import preview, stable IDs, split/merge/reorder/rotate/crop/undo, source integrity, synthetic-fixture tests |
| 3 | Gemini reference pipeline | Mocked tests in CI; one authorized live smoke test |
| 4 | Dataset management and human verification | Line alignment review, immutable snapshots, grouped splits |
| 5 | Pretrained baseline and fine-tuning | Measured zero-shot baseline; memory/disk smoke test; reproducible run |
| 6 | Evaluation and graduation | CER/WER/exact match, Gemini baseline, locked normalization |
| 7 | Rust local inference | ONNX parity, latency/RAM/VRAM, cancellation, integrity |
| 8 | Human-in-the-loop learning | Verified corrections to candidates, retrain, rollback |
| 9 | Full UI and hardening | Exports, backup/restore, storage guardrails, access controls |
| 10 | E2E, packaging, release | Clean-machine install without Python, offline E2E, owner sign-off |

### Revised workflow (Amendment 1)

Milestones 1–10 built the components. The amendment orders the remaining work into a pre-production training phase followed by a production deployment:

| Stage | Milestones | Where it runs |
|---|---|---|
| A. Document analysis and dataset preparation | M2 (import, segmentation), **M11** (Antigravity exchange), M4 (review, verification, snapshots) | Scribe Studio + Antigravity Desktop |
| B. Specialized model training | **M13** (choose a lightweight VL model), M5 (fine-tuning), **M14** (evaluate, refine, retrain to target), M6 (graduation) | Scribe Studio + `training/` (GPU workstation) |
| C. Model integration | **M12** (separate production build), M7 (Rust inference), **M15** (embed the validated model) | Production build |
| D. Production deployment | **M15** release gates (accuracy, performance, reliability, integration, clean-machine install, sign-off) | End-user machines |

| # | Scope | Gate |
|---|---|---|
| 11 | Antigravity dataset exchange | Studio exports approved letters (page and line images and a manifest) and imports Antigravity transcriptions as provenance-tagged drafts. Round-trip tests on synthetic fixtures; one authorized real batch |
| 12 | Studio and production separation | Production build has no teacher, Antigravity, training or network code (asserted by test). Offline E2E on the production build; Studio keeps every tool |
| 13 | Lightweight vision-language model selection | TrOCR-base against one or two approved small VLM candidates on the same verified validation set: accuracy, fine-tuning VRAM, CPU/GPU latency, memory, disk, Rust runtime support, licence. Decision recorded with measurements |
| 14 | Train to target | Fine-tune, evaluate on locked unseen test documents, fix data and retrain until the owner-set thresholds pass (near-100% target, e.g. strict CER ≤ 1%). Optimize for local inference (quantization, optional GPU). Every iteration recorded |
| 15 | Embed and release | The graduated model is staged into the production installer with checksums. Parity ≤ 1%, performance and memory budget, reliability, clean-machine install and owner sign-off. Only then is the production build deployed |

### Corrected implementation sequence (owner clarification, 2026-11-30)

The owner clarified Amendment 1 (PROJECT_DIRECTIVE.md): the training pipeline is built beside the working application and does not replace Gemini early. This order governs the stages below.

| Phase | Scope | Maps to | Status |
|---|---|---|---|
| 1. Restore existing functionality | Gemini-based handwritten Tagalog transcription working again in the application the owner uses, with its Settings section and the key in Windows Credential Manager. The experimental TrOCR is never the default, and engines never switch silently | — | **Implemented 2026-11-30 (Option B):** Gemini is back in the production build and offered on every approved letter, and the TrOCR is opt-in. The key works; validation by the owner on one letter is pending (TASKS.md) |
| 2. Dataset preparation | Antigravity Desktop drafts on authorized documents; every label human-verified | Stage A, M4, M11 | Tools ready; waiting on verified lines |
| 3. AI training | Select and fine-tune a lightweight VLM within the RTX 3070 Laptop's 8 GB of VRAM and the storage limits | Stages B–C, M13–M14 | Tools built; smoke-tested on synthetic data only |
| 4. Model evaluation | Independent, previously unseen letters: CER ≤ 1%, WER ≤ 3%, legible names, dates and numbers correct, zero fabricated passages (docs/MODEL_GRADUATION.md) | M6 | Not started: needs verified test letters |
| 5. Production integration | Only then does the trained model replace Gemini as the production engine: embedded in the Rust build, fully offline, with no Gemini, Antigravity, Python or internet | Stage D, M15 | Not started |

**Phase 1 restoration plan (approved 2026-11-30 with Option B, implemented the same day):**
1. **Today, with no code change:** use Scribe Studio (`npm run tauri dev`). Its Settings page still has the Gemini section, the stored key and the configured model.
2. **Gemini in the application the owner uses, until Phase 4 passes.** Owner decision between two options:
   - **Option A:** Scribe Studio is the working application, and the production build stays unreleased until Phase 5.
   - **Option B:** the Gemini engine, its Settings section and the Credential Manager key go back into the production build as its interim engine, and are removed only in Phase 5.
3. **Gemini is offered on every approved letter**, also when local or earlier drafts exist. Each run still needs its explicit authorization.
4. **The experimental TrOCR placeholder becomes an explicit, off-by-default option**, labelled experimental and never the default. Every transcript already records the engine that produced it.
5. **The 2026-11-30 test-letter rule is revised so that it blocks no working function.**
   - Gemini stays available for every letter.
   - A letter that gets an AI draft before its blind reference leaves the blind test pool, and snapshots then skip it from the test split.
   - The Antigravity dataset export keeps holding back test letters.
6. **Validation:** a text-only connection check that sends no letter, then one owner-authorized letter run by the owner, who judges the output. Google's 503 and timeout errors are capacity limits on Google's side. If they persist, the owner can pick another Gemini model in Settings (configurable since M3).
7. **Preservation:** no reset and no deletion. Transcripts, runs, authorizations, settings and the key stay as they are.

**Restrictions:** no premature removal of working functions; no silent switch between engines; the pretrained English TrOCR is not the Tagalog model; no destructive Git reset; no deletion of models, datasets, documents or credentials; no transfer of confidential documents without authorization; no claim of completed training without model artifacts and independent evaluation results.

### Revised AI plan (owner-approved 2026-11-29)

**Why the base model failed on real letters** (investigated on synthetic data; evidence in TASKS.md):
1. TrOCR-base learned only English handwriting. On unclear cursive its English bias wins and it writes English words.
2. The line detector lost short lines on photographed pages: the background around the paper set its threshold.
3. Crops holding several lines are unreadable (CER 61–71%).
4. candle's TrOCR ignored 120 trained bias tensors and the embedding layer norm, so Rust and Python read some lines differently.

Tokenizer, configuration and decoding were checked and are not at fault.

| Stage | Scope | Status |
|---|---|---|
| 0 | Line detection that ignores background around the paper; tall-band warnings; Rust resize bit-identical to Pillow; corrected TrOCR; clearer placeholder label | **Done**, with tests (TASKS.md) |
| A | Dataset: Antigravity drafts, then human verification. Only verified lines are ground truth. Test-set references typed by authorized reviewers without AI drafts. Grown in steps (≈1,000, then ≈3,000 lines), measured at each step | **Waiting on people.** Tools are ready (exchange, review, blind transcription, snapshots). On 2026-11-29 the database held 2 letters and 0 verified lines |
| B (M13) | Benchmark TrOCR-base (fine-tuned), Qwen3-VL-2B-Instruct and PaddleOCR-VL-1.6 on the same verified validation lines: accuracy, line and region input, line fidelity, VRAM, CPU latency, RAM, disk, licence, Rust parity | **Tools built and run on synthetic lines (2026-11-29):** `benchmark.py`, `evaluate.py` with VLM support, speed, VRAM, RAM and line-fidelity counts. All three candidates run. The decision needs verified lines |
| C (M14) | Fine-tune the chosen model (LoRA for a VLM within 8 GB) until strict CER ≤ 1% on unseen letters, with the additional metrics in docs/MODEL_GRADUATION.md | **Tools built and smoke-run (2026-11-29):** `train_vlm.py` (LoRA without `peft`), merged export with `model.json`. Peak VRAM 2.59 GB (PaddleOCR-VL) and 5.92 GB (Qwen3-VL-2B). Real training needs Stage A |
| D (M15) | Implement it in the Rust engine with layer-by-layer parity, measure quantization, decide installer packaging (a model of about 4 GB exceeds the current installer's 2 GB limit), graduation gates, clean-machine install, sign-off | **Assessed (docs/AI_MODELS.md):** candle has PaddleOCR-VL with generation and Qwen3-VL without. The port starts once Stage B has chosen a model on verified lines |

**Decisions:**
- Stage 0 approved.
- Qwen3-VL-2B-Instruct and PaddleOCR-VL downloads approved with storage limits (model cache budget 15 GB, 30 GB free reserve).
- Qwen2.5-VL-3B stays excluded (non-commercial licence).
- Accuracy gate: strict CER ≤ 1% plus the additional metrics.
- Test references typed by authorized human reviewers.
- Repository and artifact policy: docs/REPOSITORY.md.

## Storage plan (estimates, not measurements)

| Stage | Peak |
|---|---|
| M2–M4 (Rust target, node_modules, PDFium, DB, cache) | ~7–13 GB (budget 30 GB) |
| M5–M6 (venv, TrOCR weights, checkpoints, ONNX export) | +11–20 GB |
| Cumulative | ~18–33 GB (budget 50 GB) |

Heavy jobs are blocked when projected free space falls below 30 GB. Actual deltas are recorded in TASKS.md at every gate.

## Measured so far (synthetic data only)

| Item | Result |
|---|---|
| GPU fine-tuning, TrOCR-base, frozen encoder, batch 4×4, bf16 | peak VRAM 5.40 GB of 8 GB; 3 epochs on 400 lines in 82 s |
| Rust vs Python parity (40 lines) | disagreement CER 0.89% (gate ≤ 1%) |
| Rust CPU inference speed | ≈3.5–4 s per line (main open performance issue) |
| Release installer | NSIS, ≈7.7 MB, no model or data inside |
| Disk used by the project on C: | ≈31.7 GB before cleanup (build cache 23.7 GB) |

Accuracy on real handwritten Tagalog letters has **not** been measured: it needs human-verified letters.

## Principal risks

0. Local CPU inference is slow (≈3.5–4 s/line). GPU inference needs the CUDA toolkit (≈3 GB, approval required) or quantization work.
1. Aligning Gemini page text to detected line images needs human review effort.
2. Human verification throughput, not GPU time, limits dataset size.
3. A ~334M-parameter line model may not reach the Gemini baseline; the gap will be reported, criteria will not be relaxed silently.
4. Reviewers correcting Gemini drafts bias test references toward Gemini; the locked test set should be transcribed blind or verified independently.
5. Gemini unpaid-tier terms allow human review and product-improvement use of inputs; only a paid tier is acceptable for private letters (re-verify before M3).
6. SQLite must not be shared over a network drive; multi-user deployment needs a separate design (decide by M9).
7. Windows 11 Home has no BitLocker; encryption at rest is an open decision.
8. PDFium parses untrusted PDFs in-process; a parser crash ends the app. Subprocess isolation is a hardening item for M9.
9. Image-only boundary detection (M2) cannot read salutations or signatures; every proposed letter needs review until text signals exist.
10. **Near-100% accuracy may not be reachable** with the available letters, reviewers and an 8 GB GPU. If the thresholds are not met, production deployment waits. Criteria are never relaxed silently, and the gap is reported with the measured numbers.
11. Antigravity Desktop sends the letters it analyzes to Google's cloud models. It needs the same organizational and data-owner approval as Gemini, plus a review of Antigravity's terms and data-use settings. Claude Code never receives letters.
12. A general vision-language model may be more accurate but slower and larger than TrOCR. On CPU it may miss the speed budget, and a model over about 2 GB cannot fit in one NSIS installer. M13 must weigh accuracy against these limits.
