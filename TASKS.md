# Milestone tracker

| Milestone | Deliverable | Exit evidence | Status |
|---|---|---|---|
| 1 | Existing repository audit and architecture | Read-only findings, resource/license plan and approval | Done 2026-11-28 (owner approved: build fresh, Tauri v2, C:\ScribeData) |
| 2 | PDF ingestion and correspondence segmentation | Folder import, stable IDs, split/merge/reorder and source integrity | Implemented and tested; awaiting owner review (see open items) |
| 3 | Gemini reference transcription pipeline | Authorized API smoke test, structured provenance, denial and retry tests | Pending |
| 4 | Dataset management and human verification | Verified aligned samples, immutable versions, grouped splits | Pending |
| 5 | Pretrained model evaluation and fine-tuning | Measured baselines and reproducible training within budget | Pending |
| 6 | Model evaluation and graduation | Independent CER/WER and Gemini comparison, graduation decision | Pending |
| 7 | Rust local inference integration | Offline Rust inference, parity, cancellation and artifact integrity | Pending |
| 8 | Human-in-the-loop learning | Verified corrections, retraining and rollback | Pending |
| 9 | Complete UI integration and production hardening | Desktop usability, access controls, backup restore and storage tests | Pending |
| 10 | End-to-end testing, packaging and release | Graduation passed, clean-machine install without Python, offline E2E and owner sign-off | Pending |

Record commands, results, regressions, disk delta, risks and approval at every gate.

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
