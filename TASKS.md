# Milestone tracker

| Milestone | Deliverable | Exit evidence | Status |
|---|---|---|---|
| 1 | Existing repository audit and architecture | Read-only findings, resource/license plan and approval | Done 2026-11-28 (owner approved: build fresh, Tauri v2, C:\ScribeData) |
| 2 | PDF ingestion and correspondence segmentation | Folder import, stable IDs, split/merge/reorder and source integrity | Implemented and tested. Open: boundary accuracy on real letters (needs an owner-labelled sample) |
| 3 | Gemini reference transcription pipeline | Authorized API smoke test, structured provenance, denial and retry tests | Implemented and tested against a mock. Live: owner stored a key and sent 1 authorized letter twice (2026-11-28); Google answered 503 "high demand" and then timed out, so **no transcript yet**. Key and model ID are valid (no 401/403/404). Retry policy and diagnostics improved; live gate still open |
| 4 | Dataset management and human verification | Verified aligned samples, immutable versions, grouped splits | Implemented and tested (synthetic). **Blocked:** real verified samples need letters and reviewers |
| 5 | Pretrained model evaluation and fine-tuning | Measured baselines and reproducible training within budget | Pipeline measured on synthetic data (5.40 GB peak VRAM). **Blocked:** real zero-shot baseline and fine-tuning need verified letters |
| 6 | Model evaluation and graduation | Independent CER/WER and Gemini comparison, graduation decision | Implemented and tested. **Blocked:** a real graduation decision needs held-out verified letters plus a Gemini baseline |
| 7 | Rust local inference integration | Offline Rust inference, parity, cancellation and artifact integrity | Done: parity 0.89% disagreement CER (gate ≤ 1%), integrity, cancellation. Open issue: CPU speed ≈3.5–4 s/line |
| 8 | Human-in-the-loop learning | Verified corrections, retraining and rollback | Implemented and tested end to end with a stand-in trainer and a real GPU smoke run. Real retraining waits on data |
| 9 | Complete UI integration and production hardening | Desktop usability, access controls, backup restore and storage tests | Implemented and tested; live UI checks done. Open: owner usability review |
| 10 | End-to-end testing, packaging and release | Graduation passed, clean-machine install without Python, offline E2E and owner sign-off | E2E test passes; installer built; release binary verified standalone. **Not met:** graduation, clean-machine install (no second machine), owner sign-off |

| 11 | Antigravity dataset exchange (Amendment 1 §1) | Export approved letters for Antigravity; import its transcriptions as provenance-tagged drafts; round-trip tests; one authorized real batch | **Built, tested on synthetic data (2026-11-29):** authorized export folder and validated, idempotent import as raw drafts (m11.rs, 3 tests). **Not met:** one real batch (approved by the owner on 2026-11-29; the owner runs it in Studio and Antigravity) |
| 12 | Studio and production separation (Amendment 1, architecture) | Production build without teacher, exchange, training or network code (asserted by test); offline E2E on the production build | **Met in tests (2026-11-29):** `studio` cargo feature; the production build (`--no-default-features`) has no teacher, exchange, training, registry, network or credential code (m12_production.rs dependency check and binary scan) and passes the offline E2E. **Not yet done:** live UI check and installer of the production build |
| 13 | Lightweight vision-language model selection (Amendment 1 §2) | TrOCR-base and 1–2 approved small VLMs measured on the same verified validation letters; decision recorded | **Tools built and run (2026-11-29)** on synthetic lines: both approved VLMs downloaded, verified and benchmarked next to TrOCR. **Not met:** the measurement on verified letters and the decision (needs Stage A) |
| 14 | Train to target (Amendment 1 §2) | Evaluate–refine–retrain until owner-set thresholds pass on unseen documents (near-100% target); inference optimized | **Tools built and smoke-run (2026-11-29):** LoRA fine-tuning and merged export for both VLMs within 8 GB. **Not met:** training on verified letters; strict CER ≤ 1% not shown |
| 15 | Embed the validated model and deploy (Amendment 1 §3–4) | Graduated model embedded with checksums; parity, performance, reliability, integration, clean-machine install, sign-off | **Partly built:** the installer can embed a model (`models/builtin/`, verified before each load). Today it embeds the unvalidated base model as a development placeholder. No production deployment until the gates pass |

Record commands, results, regressions, disk delta, risks and approval at every gate.

**Amendment 1 (2026-11-29)** reorders the remaining work into a pre-production training phase (M11, M13, M14 with M4–M6) and production deployment (M12, M15). See PROJECT_PLAN.md. M3's Gemini pipeline stays as an optional Studio tool. Gemini is no longer required for acceptance or graduation.

## What is needed from the owner to close the open gates

1. About 50–100 representative real letters (PDF), kept local, with boundary decisions for a small labelled sample (M2 accuracy).
2. A decision on Gemini: organizational and data-owner approval, a paid-tier API key (stored in Windows Credential Manager from Settings), and agreed cost limits (M3). Until then the cloud switch stays off.
3. Reviewers to verify transcripts and save line layouts; ideally blind (manual) transcription for the test letters (M4).
4. Agreed graduation thresholds (Models → Graduation criteria). The current defaults are strict placeholders (M6).
5. A clean Windows 11 machine or VM for the install test, and a second drive for backups (M10).
6. Approval to install the CUDA toolkit (≈3 GB) if GPU-speed local inference is wanted (M7 performance).
7. ~~For Antigravity (M11): approval to send letters to it~~: the owner approved sending real letters to Antigravity on 2026-11-29 ("i approve real letters being sent to antigravity"). Still open: a review of Antigravity's terms and data-use settings, and the per-batch authorization that Studio records for each export.
8. ~~"Near-100%"~~: decided 2026-11-29. Strict CER ≤ 1% on unseen letters, plus the additional metrics in docs/MODEL_GRADUATION.md; test references typed by authorized human reviewers.
9. ~~Vision-language model downloads~~: Qwen3-VL-2B-Instruct and PaddleOCR-VL approved 2026-11-29 with storage limits; Qwen2.5-VL-3B excluded. No `peft` approval is needed any more: LoRA is written in `training/scribe_train/vlm.py` (tested), and both models run without torchvision.
10. ~~Approval of the M11–M15 plan~~: M11 and M12 approved and started on 2026-11-29. M13–M15 still need approval at their gates (items 7–9).
11. ~~Phase 1 restoration~~: approved 2026-11-30 with Option B ("yes approve, use option B") and implemented. Still open: the owner runs one authorized letter and judges Gemini's output, choosing a model in Settings that answers (see the record below).

## Milestone 1 record — 2026-11-28

- Audit: no existing Scribe/SulatAI Rust application on this machine; see PROJECT_PLAN.md.
- Deliverables: PROJECT_PLAN.md, docs/ARCHITECTURE.md, `.gitignore`, `git init` (no commits yet).
- PDFium chromium/8125 fetched by `scripts/fetch-pdfium.ps1`, verified against the GitHub-published SHA-256.

## Milestone 2 record — 2026-11-28

**Built:** `crates/scribe-core` (store, ingest, render, segment, edit, library) and the Tauri 2 app in `app/` (library sidebar, segmentation editor, import preview dialog with progress and stop, view/crop dialog, keyboard shortcuts, undo).

**Automated tests** (`cargo test --workspace`): 13 passed, 0 failed. `cargo clippy --workspace --all-targets`: no warnings. `npm run build` (tsc + vite): passed. All fixtures are synthetic.

| Test | Covers |
|---|---|
| import_preserves_original_and_proposes_letters | User file unchanged (bytes, mtime); stored copy identical and read-only; page/letter IDs; blank-page boundary |
| duplicates_are_detected_before_and_during_import | Duplicate in folder, already imported, forced re-import refused |
| ids_are_deterministic_across_libraries | Same content gives the same IDs in a fresh library |
| malformed_and_disguised_files_are_rejected_without_trace | Fake/truncated PDF, broken PNG rejected at scan and import; nothing left in originals/ |
| image_sources_become_single_page_letters | PNG import |
| edits_are_revisioned_and_undoable | Split, move pages (boundary fix), reorder, rotate, crop, merge, approval invalidation, full undo, no ID reuse |
| history_is_append_only | DB triggers block updates/deletes of sources, pages, versions, letters |
| renders_pages_and_transforms | PDFium render, cache, width whitelist, rotation, unknown page ID refused |
| unit tests (5) | Page features, boundary proposals, crop validation, transforms |

**Live app check** (`tauri dev`, scratch data root, driven over WebView2 DevTools): import of a synthetic folder, duplicate and damaged-file handling, thumbnails, split by click, rotate/approve/undo by keyboard, crop dialog. Two defects found and fixed: page layout height, keyboard handler on non-element targets.

**Observed segmentation limit (synthetic sample):** a new letter on the same paper as the previous one was grouped with it; it was flagged "check boundaries" (60%) and corrected with one split. Image-only proposals cannot be trusted without review, as designed.

**Disk:** C: free 154.2 → 149.8 GB (≈4.4 GB used: Rust target 5.2 GB incl. earlier cache, node_modules 0.09 GB, PDFium 0.01 GB). Source 0.3 MB.

**Open items before M2 sign-off:**
1. Owner review of the editor UI on real hardware (the native folder picker was not automated).
2. Boundary accuracy on real letters is unmeasured; needs an owner-labelled sample of real PDFs (kept local, never sent anywhere).
3. Not yet built: batch progress persistence across restarts, cache size cap (M9), PDFium process isolation (M9), recovery dialog when the data root cannot be opened (M9).

## Milestones 3–10 record — 2026-11-28

All automated tests use synthetic data. No real letter was imported, sent to Gemini, or used for training.

**Commands run:** `cargo test --workspace` (45 passed, 0 failed), `cargo clippy --workspace --all-targets` (0 warnings), `python -m unittest discover -s training/tests` (3 passed), `npm run build` (tsc + vite pass), `npx tauri build` (NSIS installer).

| Milestone | Tests | Live and measured evidence |
|---|---|---|
| 3 Teacher | m3.rs (6): default-deny gate, plain HTTP refused, request format, 503 retry, schema validation, idempotency, edit-after-authorization block, key never stored in the database | Live UI against a local mock: dialog shows destination, model, pages and estimate; send disabled until confirmed |
| 4 Dataset | m4.rs (5) + line unit tests: detection, versioned layouts, writer group fixed after split, only verified/corrected lines, [illegible] and misaligned pages excluded with reasons, test split in its own file | Live UI: review → corrected revision, band overlay, snapshot v0001 with 7 crops; crop matches its text |
| 5 Training | Python metric tests | Synthetic snapshot (400/60/60): zero-shot strict CER 6.82%; fine-tune 3 epochs in 81.8 s, **peak VRAM 5.40 GB**, 2.68 GB checkpoints. Synthetic validation CER (0.05%) is not evidence of real accuracy |
| 6 Graduation | m6.rs (4): compare with Gemini on identical letters, weak model refused, synthetic or tampered refused, missing baseline blocks, approval + rollback | — |
| 7 Inference | m7.rs (2) with a tiny random TrOCR: integrity, active-model rule, cancellation, decoding | Real TrOCR weights: Rust vs Python parity on 40 lines, disagreement CER **0.89%** (pass). CPU speed ≈3.5–4 s/line |
| 8 HITL | m8.rs (2): corrections become targets only after review; separate training run → export → candidate only; interrupted-run recovery | Fine-tuned smoke model exported, registered in the release app, refused as active (synthetic), ran in experimental mode |
| 9 Hardening | m9.rs (5): exports keep ñ/g̃ and provenance, backup/restore round trip, tamper detection, search escaping, cache trim | Release data folder ACL: Administrators, SYSTEM, current user only |
| 10 Release | m10_e2e.rs: import → Gemini mock → review → snapshot → registration → offline transcription → graduation → export → backup → restore; asserts no network after the authorized batch | Installer `Scribe_0.1.0_x64-setup.exe` ≈7.7 MB; release exe has no build-machine paths; standalone run from a folder with only the exe and pdfium.dll |

**Defects found by live checks and fixed:** a retry kept the first attempt's error; the transcript view did not reload after a Gemini batch; deduplication dropped crops with different text; `train.py` overrode TrOCR's decoder start token (would have handicapped the baseline); transformers 5 file names were not recognized by export and loader; full-width line crops made the model invent trailing text (crops are now trimmed to the ink for both datasets and inference).

**Engine decision:** candle instead of ONNX Runtime (rationale and measurements in docs/RUST_INFERENCE.md).

**Disk:** C: free went from 154.2 GB (start) to 122.5 GB (31.7 GB used): Rust build cache 23.7 GB, training venv 3.2 GB, base model 1.2 GB, synthetic smoke checkpoints and exports 5.0 GB (scratch, disposable). This is over the 30 GB development budget because of rebuildable build cache; see the cleanup note below. It stays within the 50 GB cumulative budget and well above the 30 GB reserve.

**After the crop fix (rebuilt release, fresh data folder):** the synthetic-trained smoke model transcribed the three sample letters (computer-rendered italic, *not handwriting*) with no invented trailing text, at 2.6–3.0 s per line on CPU. Remaining errors: "Itay"→"Italy", "tayong"→"kayong", "ako ng"→"Ako ñg"; line detection missed one indented signature line.

**Cleanup:** removed the disposable smoke checkpoints, exports and test libraries, plus the rebuildable `target/debug/incremental` cache (10.3 GB). C: free is now 131.9 GB, so the project uses 22.3 GB in total (budget 30 GB development / 50 GB cumulative; reserve 30 GB).

## Milestones 11–12 record — 2026-11-29

Approved by the owner on 2026-11-29 ("yes commit and push, then start M12 and M11"). All tests use synthetic data. No letter was exported, sent anywhere, or read by Claude Code.

**Commands run:** `cargo test --workspace` (Studio build: 59 passed, 0 failed); `cargo test --workspace --no-default-features` (production build: 35 passed, 0 failed; Studio-only test files compile out); `cargo clippy --workspace --all-targets` with and without `--no-default-features` (0 warnings); `npx tsc --noEmit` (pass); `vite build` in both modes; `npx tauri build --debug --no-bundle --config src-tauri/tauri.production.conf.json -- --no-default-features` (pass).

| Milestone | Tests | Evidence |
|---|---|---|
| 11 Antigravity exchange | m11.rs (3). Export is refused without the cloud switch, approved boundaries or a purpose, and nothing is written before authorization. Held-out test letters need a separate approval, which the authorization records. Round trip: the images match the manifest checksums; results import as raw teacher drafts (`antigravity: <model>`, results-file SHA-256 in the note); a letter with a missing page becomes a failed run; entries outside the batch are ignored; re-importing changes nothing; results for another batch are refused | No real batch yet: approved on 2026-11-29, not yet run |
| 12 Separation | m12_production.rs (2). The production dependency graphs of scribe-core and scribe-app contain no ureq, reqwest, hyper, rustls, native-tls, keyring, tauri-plugin-http or tauri-plugin-shell (the Studio graph does contain ureq and keyring, so the check can see them). The production workflow runs offline with the embedded model: import → approval → layouts → transcription → correction → export (4 formats) → backup → restore, and any other model ID is refused | Production UI bundle 255 KB against Studio's 285 KB, with no Studio view text. Production binary (debug build): no Gemini endpoint, API-key header or credential name, no training script names, no Studio command names; the only `teacher_run` strings are the shared database schema |

**Not done yet:** the production NSIS installer and the clean-machine test.

## Playwright end-to-end tests — 2026-11-29

`npm run e2e` in `app` builds each app (debug), starts the real executable with a temporary data folder, APPDATA and WebView2 profile, and drives its window over the WebView2 DevTools protocol (`e2e/harness.ts`). Native file dialogs are answered by the test; Gemini is a local stand-in. Synthetic letters only. Result: **14 passed** (production 5, Studio 9).

| Suite | Covers |
|---|---|
| production.spec.ts | Only Letters and Settings; the backend has no teacher command; import → approve → local transcription with the embedded model → correction → export (TXT, DOCX, PDF, JSON) → search; library CSV, cache, backup, verify, restore (restore pointer stays in the test's APPDATA) |
| studio.spec.ts | All four sections; import of three letters, rotate and undo, approval; cloud settings and connection check; Antigravity export → `transcripts.json` → import as a raw draft → verified; Gemini batch of one letter; local transcription → correction → export → search; dataset snapshot; built-in model in the registry; library CSV and a verified backup |

**Defect found and fixed:** the local transcription dialog's one-line warning (`white-space: nowrap` in dialog headers) widened the dialog's grid column, which pushed **Done** off-screen, so the dialog could not be closed. Dialogs now never exceed their width and header text wraps. Every result dialog in the tests asserts that Done is on screen; with the old stylesheet restored, the production suite fails on exactly that assertion.

## Transcription root causes, Stage 0 and repository hygiene — 2026-11-29

The owner reported English words instead of Tagalog from the built-in model. It was investigated with synthetic, font-rendered lines and pages only; no real letter was used or read.

| Finding | Evidence |
|---|---|
| TrOCR-base's English bias | Tagalog uses 2.08 word pieces per word vs English 1.01. Clean short lines: CER 2.6% Tagalog vs 2.2% English, WER 12.6% vs 6.3%. Long lines: CER 4.75% vs 1.4%. On real cursive the bias dominates. Font-rendered numbers are not real-handwriting accuracy |
| Several lines in one crop | CER 61–71% |
| Line detection on photographed pages | Synthetic page with dark background: 13 of 16 lines detected, all 4 heading lines lost. **After the fix: 16 of 16** on both photo variants and the clean page |
| Rust vs Python | Before: 15 of 19 lines identical, disagreement CER 1.26%. Cause 1: resize filter (fixed: Rust now reproduces Pillow BILINEAR byte for byte). Cause 2: candle 0.11.1's TrOCR ignores 120 trained bias tensors and the embedding layer norm (fixed: corrected copy in `crates/scribe-core/src/trocr.rs`). **After: 19 of 19 identical, CER 0.0000** |
| Tokenizer, configuration, decoding | No incompatibility. Beam search 4 vs greedy on short Tagalog lines: CER 2.59% → 2.16% |

**Stage 0 delivered:**
- Line detection ignores background around the paper, and crops stop at it.
- Tall bands are flagged in the line editor.
- The local transcription dialog advises saving lines first.
- The placeholder model is labelled English-only in the dialog and on the Models page.
- New tests:
  - `lines::photo_background_does_not_hide_short_lines` (failed before the fix);
  - `infer::resize_matches_pillow_bilinear_exactly`, with 8 sizes in `tests/fixtures/pil_bilinear.json` written by `training/tests/make_resize_fixture.py`.

**Repository and models** (docs/REPOSITORY.md):
- **Audit:** 124 tracked files, 1.0 MB of git objects, no model, letter, dataset, database or secret in any of the 16 commits.
- **`.gitignore`** extended.
- **`.githooks`** commit and push guard: 8 scenarios tested in a throwaway clone.
- **`.gitattributes`** keeps the hooks LF.
- **Shared model cache:** `scribe_train/model_cache.py`, offline by default.
- **`training/fetch_models.py`** and `model-manifests/` for TrOCR-base, Qwen3-VL-2B-Instruct and PaddleOCR-VL-1.6. Licences were read from the official cards: MIT, Apache-2.0, Apache-2.0.

**Commands:**
- `cargo test --workspace`: 61 passed.
- `cargo test --workspace --no-default-features`: 37 passed.
- `cargo clippy` on both builds: 0 warnings.
- Python metric tests: 3 passed.
- `npx tsc --noEmit`: pass.
- `npm run e2e`: 14 passed.

## Phase 1 restoration, Option B — 2026-11-30

The owner approved the restoration plan with Option B ("yes approve, use option B"). Nothing was reset or deleted; all transcripts, runs, authorizations, settings and the key are unchanged.

**What changed:**
- **Builds:** a new `gemini` feature carries the Gemini code (teacher, commands, HTTPS client, Credential Manager). `studio` includes it.
  - The production build is now `--no-default-features --features gemini` (`npm run production:dev`, `production:build` and `e2e:production`).
  - `--no-default-features` alone stays the Phase 5 offline target and is still checked by `m12_production`.
  - The UI flag `__GEMINI__` is on in both apps; `--mode production-offline` turns it off for Phase 5.
- **Settings:** "Gemini transcription (cloud)" appears in both apps, with the stored key. The Antigravity wording appears only in Studio.
- **Gemini on every approved letter:** the toolbar's **Gemini batch** counts letters without a human reference, and the Transcript tab has **Transcribe with Gemini…** in the revision bar even when drafts exist.
- **Experimental TrOCR is opt-in:** Settings → **Local transcription (experimental)**. Without the opt-in, **Transcribe locally** appears only for an approved trained model.
- **Test-letter rule revised:**
  - Gemini is no longer held back for future test letters. Only the locked test set needs the separate approval, as before 2026-11-30.
  - Antigravity dataset exports still hold back future test letters (`teacher::estimate_for_dataset`) and fix their splits.
  - Snapshots and graduation keep a test letter only with a blind reference (`dataset::has_blind_reference`).
  - The review screen shows a note on test letters instead of hiding drafts.

**Validation:**
- Text-only connection checks (`examples/gemini_check`; no letter sent, key not printed): the key is valid, and Google lists 38 models for it.
- `gemini-3.8-flash`, the configured model, answered **HTTP 503 "high demand"**, the same failure as 7 of the 8 recorded runs.
- `gemini-3.7-flash` and `gemini-3.5-flash` timed out; `gemini-3.6-flash` and `gemini-flash-latest` gave 503.
- `gemini-pro-latest` and `gemini-3.1-pro-preview` gave **429 "exceeded your current quota, please check your plan and billing"**, which suggests the key has no paid quota for those models. `gemini-2.5-pro` is closed to new users.
- **`gemini-3-flash-preview` and `gemini-3.1-flash-lite` answered.** The model choice stays with the owner (Settings → Model ID), and the owner judges Gemini's output on one authorized letter.

**Tests:**
- New: `m11::a_test_reference_counts_only_when_typed_blind`.
- Updated: `m11` (Gemini available for future test letters, dataset estimate holds them back); `m6` (a missing baseline is now a letter without a Gemini draft); `m3`, which now runs in the interim production build too.
- `cargo test --workspace`: 64 passed. `--no-default-features --features gemini`: 45 passed. `--no-default-features`: 37 passed.
- Clippy: 0 warnings in all three configurations. `tsc`: pass.
- End-to-end results: see the closing report of 2026-11-30.

## Gemini restoration investigation — 2026-11-30

The owner reported three problems after the Antigravity and training adjustment:
- handwritten Tagalog transcription stopped working;
- the Gemini settings disappeared;
- the app now uses the experimental TrOCR model.

This was a read-only investigation of git history, database metadata and the running process. No letter content was read.

| Finding | Evidence |
|---|---|
| The app in use is the production build | The running window is "Scribe" from `target\debug`, started with `npm run production:dev`, which the run instructions of 2026-11-30 offered. M12 (commit 1020a6a, 2026-11-29 17:04) compiles that build without Gemini: no teacher code, no cloud section in Settings and no Gemini buttons. Scribe Studio (`npm run tauri dev`) still has all of it |
| Gemini left the production build too early | M12 applied Amendment 1 §3 (production without Gemini) to the build in use now, not only to the final release. The clarification keeps Gemini until Phase 4 passes |
| The experimental TrOCR became one click away | Commit 8b1c94a (2026-11-29 16:22) offered "Transcribe locally" with the unmodified English base model when no trained model exists, and relabelled the key as optional ("Scribe works without a key") |
| In Studio, Gemini disappears once any draft exists | The Gemini batch button and "Transcribe with Gemini…" were offered only for letters with no transcript at all. Both active letters now have local TrOCR drafts, so neither was offered Gemini. This rule dates from M3; the toolbar part is fixed in the uncommitted change of 2026-11-30 |
| The Gemini configuration and key are intact | Model `gemini-3.8-flash`, endpoint `https://generativelanguage.googleapis.com`, timeout 180 s, 3 attempts, 2 s backoff, cloud switch on, prompt `tagalog-verbatim-v1`, pages sent 1600 px wide. The key is present in Windows Credential Manager (`gemini-api-key.Scribe`; not read). The request code is unchanged since commits fe1a857 and bed728e (2026-11-28); M12 changed only visibility |
| Gemini call history | 8 authorized single-letter runs, local time 2026-11-28 22:22 to 2026-11-29 19:43. 7 failed at Google: 4 with HTTP 503 "high demand" and 3 timeouts after 3 attempts. 1 succeeded (2026-11-29 01:45; 1,319 input and 465 output tokens). Reviewer VibeCoder marked that draft **rejected** 2 minutes later, and the letter was later retired by a segmentation edit. No Gemini transcript in this database was verified or corrected |
| Nothing was lost | All 9 transcript revisions, 8 runs, 8 authorizations, the settings and the key remain; these tables are append-only |
| The uncommitted change conflicts with the clarification | The 2026-11-30 hold-back of future test letters also blocks Gemini on them (about 1 letter in 10), which would remove working functionality |

The documentation now records the owner's clarification (PROJECT_DIRECTIVE.md), the corrected sequence and the proposed Phase 1 restoration (PROJECT_PLAN.md), and the Phase 4 targets (docs/MODEL_GRADUATION.md). No code was changed by this investigation.

## Export eligibility and blind test letters — 2026-11-30

Two gaps found before the first real Antigravity batch, both fixed:

1. **Letters with only unverified machine drafts could not be exported.** The Antigravity and Gemini buttons counted only letters with no transcript at all, so a letter with an English placeholder draft or a rejected Gemini draft was never offered. Now a letter needs a reference unless it has a human verified, corrected or ambiguous transcript, or a cloud draft still awaiting review (`LetterView.needs_reference`).
2. **Test letters could get AI drafts.** Splits were assigned only at snapshot time, after verification, so any exported letter could later land in the test set. The split rule is a deterministic hash, so `dataset::planned_split` now knows the split in advance.
   - Future test letters are held back from Antigravity, Gemini and the Letters toolbar's local transcription.
   - They show a **Test** badge, and their review screen offers only manual typing; any older machine drafts are hidden, with a warning.
   - `teacher::authorize` and `exchange::export_batch` fix each sent letter's split (`dataset::reserve_split`), which also locks its writer group.
   - Sending a test letter still needs the separate `include_test` approval, which is meant for a comparison baseline after the blind reference exists.

**Tests:**
- New: `m11::future_test_letters_are_held_back_before_any_snapshot_and_exported_splits_are_fixed` and `m11::only_human_references_and_unreviewed_cloud_drafts_count_as_a_reference`.
- Updated: `m10_e2e` now sets splits first, types the test letter blind, then runs the separately approved Gemini baseline. `m3` and `m11` fixture letters get training-split writer groups. The Studio Playwright spec has a fourth synthetic letter, and checks the held-back letter in the export dialog and its manual-only review screen.

**Results:**
- `cargo test --workspace`: 63 passed.
- `--no-default-features`: 37 passed.
- Clippy: 0 warnings on both builds.
- `tsc`: pass.
- `npm run e2e`: 15 passed (5 production + 10 Studio).
- In one earlier run, the Studio import step timed out waiting for the import dialog. It did not recur in three later runs.

## Stages A–D started — 2026-11-29

The owner asked to start every remaining stage. Only synthetic, font-rendered lines were used; no letter was read.

**Stage A (dataset) is waiting on people.** On 2026-11-29 the local database held 2 letters, 0 verified transcripts, 0 training permissions, 0 splits and 0 snapshots. The tools are ready: Antigravity exchange (M11), review, blind transcription, layouts and snapshots. Next step: the owner runs an authorized Antigravity batch, and reviewers verify about 1,000 lines. The test letters are typed by authorized reviewers without AI drafts.

**Stage B (benchmark) tools are built and run.**
- New: `training/benchmark.py`, `training/scribe_train/vlm.py`, and VLM support in `evaluate.py`, which also records speed, peak VRAM and RAM, and line-fidelity counts.
- Both VLMs load with Pillow-only processors, so no new package was installed. Qwen3-VL's video processor (which needs torchvision) is left out.
- Command: `benchmark.py --snapshot <synthetic> --cpu-lines 3`. The validation split was 40 lines. RTX 3070 Laptop 8 GB; i9-10980HK.

| Model | Licence | Disk | CER strict* | WER strict* | GPU s/line | VRAM | CPU s/line (fp32) | CPU RAM |
|---|---|---|---|---|---|---|---|---|
| trocr-base-handwritten | MIT | 1.33 GB | 8.49% | 57.1% | 0.08 | 2.13 GB | 1.30 | 2.1 GB |
| qwen3-vl-2b-instruct | Apache-2.0 | 4.27 GB | 1.05% | 7.4% | 1.00 | 4.30 GB | 5.72 | 9.4 GB |
| paddleocr-vl-1.6 | Apache-2.0 | 1.93 GB | 1.37% | 8.4% | 0.48 | 1.87 GB | 2.84 | 4.4 GB |

\*Synthetic font-rendered lines, zero-shot. **These numbers say nothing about real handwriting**; only the cost columns and "the pipeline runs" count. No model produced multi-line, over-long or empty output. Rust parity is not measured yet (Stage D).

**Stage C (fine-tuning) tools are built and smoke-run.**
- New: `training/train_vlm.py`, with LoRA written in `vlm.py` instead of adding `peft`; `tests/test_lora.py` has 3 tests.
- Smoke runs used 20 optimizer steps of 8 lines, rank 16, bf16, no gradient checkpointing.

| Base | Trainable params | Peak VRAM | Time | Adapter | Merged export |
|---|---|---|---|---|---|
| paddleocr-vl-1.6 | 6.0 M | 2.59 GB | 61 s | 24 MB | 620 of 620 base tensors; 19 of 20 lines identical to the adapter, same CER |
| qwen3-vl-2b-instruct | 17.4 M | 5.92 GB | 94 s | 70 MB | 625 of 625 base tensors; 19 of 20 identical, CER 0.34% → 0.50% |

- The merged export first left out 12 base tensors that transformers does not load but candle's `paddleocr_vl` needs (`packing_position_embedding`). It now keeps every base tensor and refuses if an adapted one is missing.
- Merging into bf16 rounds the weights slightly, so **graduation must evaluate the merged export**, never the adapter.

**Stage D (Rust) is assessed; the port is not started.** It ports one model, so it waits for the Stage B decision on verified lines. Details are in docs/AI_MODELS.md.

**Checks:**
- Python tests in the training venv: 6 passed. System Python: 3 passed, with the LoRA tests skipped.
- No Rust or UI code changed.

## Live Gemini attempt — 2026-11-28

- **Owner action:** the API key is stored in Windows Credential Manager, cloud transcription is enabled, and one approved 1-page letter was authorized twice.
- **Run 1:** 3 attempts, each answered `503 UNAVAILABLE: "This model is currently experiencing high demand…"` (gemini-3.8-flash). This confirms the key and model ID are valid.
- **Run 2:** 3 attempts that each hit the 180-second timeout (about 9 minutes in total). No response, no transcript.
- **Fixes:**
  - Retries now honour `Retry-After` and back off exponentially from a 15-second default (4 attempts).
  - Google's error message is stored and shown.
  - Each retry wait is reported in the progress dialog.
  - A text-only **Check connection** test (sends no letter) was added in Settings.
  - Two new tests; 46 Rust tests pass.
- **Still open:** a successful live transcription of a real letter, followed by human review.
