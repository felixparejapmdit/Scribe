# Scribe — Project plan

PROJECT_DIRECTIVE.md is the authoritative specification. This plan records the Milestone 1 audit outcome and the decisions that follow from it. Architecture details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Progress and gate evidence: [TASKS.md](TASKS.md).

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
| Teacher | Gemini REST `generateContent`, configurable model, default-deny transfer gate | Directive §3A, docs/TEACHER_STUDENT.md |
| Student | TrOCR-base-handwritten (MIT) line recognizer + PaddleOCR detector (Apache-2.0) | Fine-tune, not from scratch; fits 8 GB with LoRA/frozen encoder, bf16 |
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
