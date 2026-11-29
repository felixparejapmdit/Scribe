# MASTER PROJECT DIRECTIVE: BUILD A TAGALOG HANDWRITTEN LETTER TRANSCRIPTION SYSTEM

> **Amendment 1 (owner, 2026-11-29)**, at the end of this file, takes precedence over any conflicting requirement below and in every other project document.
>
> **Clarification of Amendment 1 (owner, 2026-11-30)**, after it, governs how Amendment 1 is carried out: the working Gemini transcription is kept until a custom-trained model passes independent evaluation.

## ROLE

Act as a senior software architect, Rust engineer, machine-learning engineer, computer vision specialist, and quality assurance engineer.

Your task is to inspect, architect, develop, test, and prepare my existing Rust application into a production-ready handwritten Tagalog letter transcription system.

The application will be called **Scribe**.

Do not assume the existing project architecture, framework, capabilities, or implementation. First inspect the entire existing project and understand its current state before making architectural decisions or modifying files.

Do not unnecessarily rewrite functioning components. Preserve existing functionality and improve the project incrementally.

You may use Gemini through its supported API for the initial dataset preparation and reference transcription process.

---

# 1. PROJECT OBJECTIVE

Build a desktop application that can:

1. Import handwritten Tagalog letters in PDF and supported image formats.
2. Automatically identify and separate individual handwritten correspondence records from multipage PDFs.
3. Allow manual correction of automatic document segmentation.
4. Use Google's Gemini multimodal capabilities as the initial high-accuracy transcription teacher.
5. Generate a structured reference dataset from the original handwritten documents and Gemini transcriptions.
6. Train a specialized handwritten Tagalog recognition model using the prepared dataset.
7. Embed the trained model into the Rust application.
8. Perform handwritten Tagalog transcription locally without requiring Gemini or an internet connection.
9. Allow users to correct transcription errors.
10. Use verified corrections to continuously improve future versions of the embedded recognition model through a controlled training pipeline.

The ultimate objective is to develop a specialized handwritten Tagalog recognition system whose accuracy approaches or exceeds the Gemini reference baseline on previously unseen handwritten letters.

Do not claim that this objective has been achieved until independently measured evaluation results demonstrate it.

# 2. FIRST TASK: AUDIT THE EXISTING PROJECT

Before implementation:

- Inspect the entire repository.
- Identify the Rust framework, application architecture, dependencies, UI framework and build system.
- Inspect the existing transcription, PDF handling, file management and AI components.
- Identify existing functionality that can be reused.
- Identify architectural limitations and missing capabilities.
- Examine dependency compatibility and licensing.
- Identify security, performance and maintainability concerns.

Create a technical assessment containing:

- Existing architecture.
- Existing functionality.
- Missing functionality.
- Proposed architecture.
- Required dependencies.
- Required new modules.
- Development milestones.
- Potential technical risks.

Create or update a PROJECT_PLAN.md and ARCHITECTURE.md.

Do not start an uncontrolled rewrite.

# 3. ARCHITECTURE: SEPARATE THE TEACHER FROM THE STUDENT

Implement two independent transcription systems.

## A. Teacher: Gemini

Gemini is used during dataset preparation and optional manual comparison.

Responsibilities:

- Read handwritten document images.
- Transcribe Tagalog handwriting.
- Preserve original spelling and punctuation.
- Recognize historical vocabulary and uncommon expressions as faithfully as possible.
- Identify illegible or uncertain passages.
- Avoid inventing words to fill missing text.
- Return structured transcription results.
- Provide uncertainty annotations where supported.

Gemini must be accessed through a properly implemented API integration.

Never hardcode API keys.

Use environment variables or an appropriate secure credential storage mechanism.

Make the Gemini provider configurable so that the application is not permanently tied to one model or API version.

## B. Student: Embedded handwriting recognition model

The student is the specialized handwriting recognition model that will eventually operate independently inside the Rust application.

Investigate appropriate pretrained handwriting recognition architectures, including:

- TrOCR.
- Other suitable encoder-decoder handwriting recognition architectures.
- Models with suitable multilingual capabilities.

Do not automatically assume that an existing English handwriting model can accurately recognize historical Tagalog handwriting.

Evaluate the suitability of candidate pretrained models using actual project samples.

Fine-tune an appropriate pretrained model rather than training an entirely new model from scratch.

The resulting model must support local inference.

Investigate ONNX export and ONNX Runtime integration with Rust.

If another inference technology provides a materially better technical solution, explain why before adopting it.

Keep model training separate from the production Rust inference engine.

# 4. PDF INGESTION AND AUTOMATIC LETTER SEGMENTATION

Implement a complete document ingestion pipeline.

Requirements:

- Support multipage PDF imports.
- Support batch processing of PDF files from a designated folder.
- Render PDF pages into suitable high-resolution images.
- Preserve original source documents.
- Detect page boundaries and document boundaries.
- Identify individual letters, including correspondence spanning multiple pages.
- Automatically group pages belonging to the same correspondence when possible.
- Generate individual letter records.
- Preserve original document order and page references.
- Generate unique and stable document identifiers.
- Provide a manual segmentation editor.

The segmentation editor must allow:

- Splitting incorrectly grouped letters.
- Merging pages belonging to the same letter.
- Reordering pages.
- Rotating pages.
- Cropping document images.
- Correcting document boundaries.
- Reviewing automatically detected segmentation.

Never discard original source files or modify them destructively.

Where segmentation confidence is insufficient, request manual review instead of silently producing unreliable records.

Distinguish between an individual correspondence and individual characters or words.

# 5. GEMINI REFERENCE TRANSCRIPTION PIPELINE

Create a dedicated dataset preparation workflow.

It must:

1. Scan a user-configurable source folder.
2. Discover supported PDF documents.
3. Import and process their pages.
4. Segment the pages into individual correspondence records.
5. Present segmentation results for review.
6. Submit approved document images to Gemini.
7. Request verbatim Tagalog transcription.
8. Save the original Gemini output.
9. Store uncertainty annotations and processing metadata.
10. Allow manual transcription corrections.
11. Export the resulting dataset into a consistent format.

Use structured records containing, where applicable:

- Document ID.
- Original source filename.
- Original PDF page references.
- Image path.
- Gemini model identifier.
- Gemini transcription.
- Corrected transcription.
- Review status.
- Processing timestamp.
- Dataset version.
- Transcription provenance.

Preserve both the original Gemini output and any human-corrected transcript.

Never silently overwrite one with the other.

## Gemini transcription instructions

The Gemini transcription request must explicitly instruct the model to:

- Transcribe exactly what is visible.
- Preserve historical Tagalog spelling.
- Preserve original capitalization and punctuation.
- Preserve paragraph structure.
- Preserve Spanish, English and other languages appearing in the original.
- Preserve names, places and dates as written.
- Avoid modernizing archaic Tagalog.
- Avoid translating the text.
- Avoid grammatical corrections.
- Avoid paraphrasing.
- Mark genuinely illegible passages rather than guessing.
- Distinguish uncertainty from a confidently recognized word.

The goal is faithful historical transcription, not rewriting.

# 6. DATASET ENGINEERING AND QUALITY CONTROL

Implement a reliable dataset management system.

The dataset must contain paired examples:

INPUT: Original handwritten image or properly segmented handwriting image.

TARGET: Verified transcription.

Support the distinction between:

- Raw Gemini-generated examples.
- Human-verified examples.
- Human-corrected examples.
- Rejected or ambiguous examples.

Do not treat all Gemini output as unquestionable ground truth.

Provide a manual verification interface.

Allow reviewers to compare the original handwriting against the transcript.

Implement dataset versioning and provenance tracking.

Prevent duplicate examples and accidental dataset corruption.

## Training data splitting

Create training, validation and test datasets.

Split by complete correspondence or source document, not randomly by individual image crops.

This is essential to prevent handwriting from the same letter leaking into both training and evaluation datasets.

Keep the test dataset isolated from training.

Never use test examples for model fine-tuning.

# 7. SPECIALIZED TAGALOG HANDWRITING MODEL TRAINING

Develop a separate training pipeline.

Python and PyTorch may be used for model development and fine-tuning if they offer the most mature and reliable ecosystem.

The Rust application remains responsible for production inference.

Implement:

- Dataset loading.
- Image preprocessing.
- Model initialization.
- Fine-tuning.
- Checkpoint management.
- Training logs.
- Validation.
- Evaluation.
- Model export.
- Model versioning.

Investigate handwriting-specific augmentation techniques, such as:

- Small rotations.
- Brightness and contrast variation.
- Mild blur.
- Noise.
- Perspective variation.
- Background variation.

Do not apply augmentations that destroy the legibility or historical characteristics of handwriting.

Use appropriate sequence recognition and text decoding strategies.

Evaluate the model's ability to recognize:

- Tagalog vocabulary.
- Historical spelling.
- Filipino names.
- Proper nouns.
- Spanish-derived words.
- Mixed-language text.
- Punctuation.
- Numbers and dates.
- Different handwriting styles.

Avoid introducing a language correction mechanism that silently changes what is actually written.

Any language-model assistance must be optional, separately identifiable and constrained by the original handwriting evidence.

# 8. MODEL EVALUATION AND GRADUATION

Create a formal model evaluation system.

Evaluate against independently human-verified reference transcripts.

Track:

1. Character Error Rate (CER).
2. Word Error Rate (WER).
3. Exact transcription accuracy.
4. Accuracy by document.
5. Accuracy by handwriting category where labels are available.
6. Performance on previously unseen letters.
7. Inference speed.
8. Memory consumption.

Establish a Gemini reference baseline using the same held-out evaluation samples.

Compare:

- Gemini output.
- Current embedded model output.
- Human-verified reference transcript.

Use consistent text normalization rules when computing evaluation metrics.

Report both normalized and original-text results where useful.

Do not rely on a single overall accuracy score.

Implement configurable graduation criteria.

A model may be promoted only when:

- It achieves the configured CER/WER targets.
- It meets or exceeds the selected Gemini baseline on the agreed evaluation metrics.
- It does not significantly regress on important handwriting categories.
- It passes all inference and integration tests.
- Its model artifact is validated and reproducible.

Do not falsely report that the student model has surpassed Gemini merely because it performs well on its training data.

# 9. RUST PRODUCTION INTEGRATION

Integrate the trained model into the existing Rust application.

Requirements:

- Local model inference.
- No Gemini dependency during ordinary transcription.
- Offline operation.
- Efficient image preprocessing.
- Batch transcription.
- Progress reporting.
- Cancellation support.
- Error handling.
- Model version identification.
- Model integrity checks.
- Configurable inference settings.

Use an appropriate Rust inference runtime, investigating ONNX Runtime compatibility where applicable.

Package model artifacts appropriately.

Do not require users to install Python or a development environment just to run the production application.

# 10. HUMAN-IN-THE-LOOP CONTINUOUS IMPROVEMENT

Implement a controlled learning workflow.

During normal use:

1. The embedded model transcribes a letter.
2. The user reviews the original image and transcript.
3. The user corrects mistakes.
4. The application saves the corrected transcription.
5. The correction is associated with its original image.
6. The example is marked as reviewed.
7. Eligible examples enter the training candidate dataset.
8. A separate training process can use these examples in a future training run.
9. The new model is evaluated against the existing model.
10. The new model is promoted only if it passes evaluation.

Implement model rollback.

Maintain previous working model versions.

Never automatically replace a production model with an untested model.

Never train on unverified AI-generated predictions as if they were correct.

Provide a clear distinction between saving a correction, adding an example to training data and actually training a new model.

# 11. APPLICATION USER EXPERIENCE

Build an intuitive, professional transcription interface.

Include:

- Document library.
- PDF import.
- Automatic segmentation.
- Manual segmentation.
- Letter detail view.
- Original handwriting viewer.
- Editable transcription editor.
- Side-by-side comparison.
- Uncertainty highlighting.
- Review status.
- Gemini reference comparison.
- Local AI transcription.
- Batch processing.
- Search and filtering.
- Export functionality.
- Dataset management.
- Model management.
- Training and evaluation dashboard.

Prioritize document readability, minimal mouse travel, keyboard shortcuts, responsive layouts and efficient proofreading.

Preserve the visual consistency of the existing application unless there is a compelling reason to improve it.

# 12. DATA STORAGE AND EXPORT

Design a reliable local storage architecture.

Store:

- Original PDFs.
- Original page images.
- Individual letter images.
- Transcription records.
- Reference transcripts.
- Human corrections.
- Dataset metadata.
- Model artifacts.
- Training history.
- Evaluation reports.

Use a transactional database where appropriate.

Keep large image and model artifacts outside the database when practical, using reliable references.

Implement backup and recovery procedures.

Support exporting individual transcriptions and complete datasets in appropriate formats, including TXT, DOCX, PDF, JSON and CSV where applicable.

Preserve source document references and transcription provenance.

# 13. SECURITY, PRIVACY AND RELIABILITY

- Protect API credentials.
- Do not expose credentials in logs.
- Avoid sending documents to external services without explicit user awareness and authorization.
- Clearly distinguish local processing from cloud processing.
- Handle interrupted jobs safely.
- Prevent duplicate imports.
- Validate files before processing.
- Protect against malformed PDF files.
- Implement reliable error reporting.
- Avoid silent data loss.
- Maintain database consistency.
- Implement backup and restore testing.

# 14. DEVELOPMENT WORKFLOW

Implement this project incrementally.

Do not attempt to implement everything in one uncontrolled operation.

Use these milestones:

MILESTONE 1: Existing project audit and architecture.

MILESTONE 2: PDF ingestion and individual letter segmentation.

MILESTONE 3: Gemini reference transcription pipeline.

MILESTONE 4: Dataset management and human verification.

MILESTONE 5: Pretrained handwriting model evaluation and fine-tuning.

MILESTONE 6: Model evaluation and graduation system.

MILESTONE 7: Rust local inference integration.

MILESTONE 8: Human-in-the-loop learning pipeline.

MILESTONE 9: Complete UI integration and production hardening.

MILESTONE 10: End-to-end testing, packaging and release preparation.

At the end of every milestone:

- Run relevant automated tests.
- Check for regressions.
- Verify that existing features still work.
- Update technical documentation.
- Report completed functionality.
- Report outstanding issues.
- Identify the next milestone.

Do not mark incomplete functionality as finished.

# 15. FINAL ACCEPTANCE CRITERIA

The project is considered production-ready only when:

- Original PDFs can be imported reliably.
- Individual correspondence can be automatically separated and manually corrected.
- Gemini can generate reference transcriptions.
- Reference transcripts and human corrections are preserved.
- A specialized handwriting model can be trained from the prepared dataset.
- The local model can be evaluated against independent references.
- The trained model can be integrated into the Rust application.
- Local transcription works without Gemini or internet connectivity.
- User corrections can be collected as future training examples.
- New models can be trained, evaluated, promoted and rolled back.
- All critical application workflows pass end-to-end tests.
- Data integrity, backup and recovery are verified.
- Production builds do not contain development credentials, test data or unnecessary development dependencies.

## MOST IMPORTANT INSTRUCTION

Think like an engineer building a real historical document transcription product, not a developer merely adding an OCR feature.

Accuracy, source preservation, reproducibility, data provenance and long-term model improvement are more important than superficial implementation speed.

If a technical assumption is incorrect, challenge it and propose a better approach.

If a proposed model cannot realistically learn the required Tagalog handwriting characteristics from the available dataset, identify the limitation and recommend the most practical solution.

Do not fabricate training results, accuracy scores, model capabilities or completed functionality.

Begin with the project audit and implementation roadmap. After presenting the findings, proceed milestone by milestone, maintaining a working and testable application throughout development.

# AMENDMENT 1 (OWNER, 2026-11-29): AI TRAINING PHASE BEFORE PRODUCTION DEPLOYMENT

Recorded verbatim as supplied by the owner. It takes precedence over any conflicting requirement above and in the previous documentation.

## AI Training Phase — Before Production Deployment

The AI training phase must be completed before deploying the application to production.

### 1. Document Analysis and Dataset Preparation
- Use Antigravity Desktop to analyze handwritten documents, PDFs, and images.
- Extract and transcribe handwritten Tagalog text from these documents.
- Create a structured, high-quality OCR training dataset containing handwritten images paired with their corresponding verified transcriptions.
- Review, correct, and validate the dataset before training.

### 2. Specialized AI Model Training
- Select a lightweight Vision-Language (VL) AI model suitable for the available hardware.
- Fine-tune the model using the prepared handwritten Tagalog dataset.
- Continuously evaluate, refine, and retrain the model until it achieves near-100% transcription accuracy on independent, previously unseen test documents.
- Optimize the trained model for local inference, low memory consumption, and efficient processing.

### 3. AI Model Integration
- Embed the trained and validated AI model into the production build of the application.
- Ensure that the application can transcribe handwritten Tagalog documents independently without relying on Antigravity, Gemini API, or other external AI services.
- Ensure that production transcription works entirely offline.

### 4. Production Deployment
- Deploy the application only after the embedded AI model has passed the required accuracy, performance, reliability, and integration tests.
- The production application must contain the necessary inference components and trained model artifacts without requiring users to install AI training tools or development dependencies.

### Important Architectural Requirement

The AI training environment and the production application must remain separate. Antigravity Desktop, dataset preparation tools, and AI training dependencies are intended for the pre-production development and training phases only.

The final production application must be lightweight, self-contained, and capable of performing accurate handwritten Tagalog transcription using its embedded AI model.

Near-100% accuracy is the target, not an assumed or guaranteed result. Actual accuracy must be demonstrated through independent evaluation.

Update the existing project plan, architecture, technical documentation, and development milestones to reflect this revised workflow. This adjustment must take precedence over any conflicting requirements in the previous documentation.

# CLARIFICATION OF AMENDMENT 1 (OWNER, 2026-11-30)

Recorded verbatim as supplied by the owner. The owner's problem report and the investigation it requested are in TASKS.md ("Gemini restoration investigation — 2026-11-30").

## Clarification of My Original Intent

My instruction was to introduce a separate pre-production AI training pipeline, not to immediately remove or replace the existing working Gemini transcription functionality.

The existing application should continue working correctly throughout the development and AI training phases.

## Correct Implementation Sequence

### Phase 1 — Restore Existing Functionality

Restore and validate the previously working Gemini-based handwritten Tagalog transcription.

### Phase 2 — Dataset Preparation

Use Antigravity Desktop to analyze authorized handwritten documents, PDFs, and images.

Generate a structured OCR dataset and ensure all transcription labels are human-verified.

### Phase 3 — AI Training

Evaluate and select a suitable lightweight Vision-Language AI model.

Fine-tune the selected model using our verified handwritten Tagalog dataset.

Respect the NVIDIA RTX 3070 Laptop GPU with 8 GB VRAM and existing storage limitations.

### Phase 4 — Model Evaluation

Evaluate the trained model using independent, previously unseen handwritten Tagalog documents.

Target:

- Character Error Rate (CER) of 1% or lower.
- Word Error Rate (WER) of 3% or lower.
- Accurate recognition of legible names, dates, and numbers.
- Zero fabricated passages.

These are required evaluation targets, not assumed training results.

### Phase 5 — Production Integration

Only after the custom-trained model passes all approved evaluation and integration requirements should it replace Gemini as the production transcription engine.

Embed the validated model into the Rust production build and ensure fully offline inference.

The production application must not require Gemini API, Antigravity Desktop, Python training dependencies, or internet access.

## Important Restrictions

- Do not remove working functionality prematurely.
- Do not silently switch between transcription engines.
- Do not treat the pretrained English TrOCR model as our final trained Tagalog AI.
- Do not perform a destructive Git reset.
- Do not delete existing models, datasets, documents, or credentials.
- Do not transmit confidential documents to external services without authorization.
- Do not claim that AI training is complete without actual model artifacts and independent evaluation results.

The objective is to preserve the working application while independently developing our specialized Tagalog AI model for the final offline production release.
