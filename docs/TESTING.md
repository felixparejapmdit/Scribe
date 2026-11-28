# Testing

Unit and integration tests for segmentation, source lineage, parsing, provenance, authorization, job recovery, dataset splits, model integrity and export. Mock Gemini in CI; approved live test separately. E2E folder import through verified export, training, graduation, Rust inference offline, correction and rollback. Test malformed files, interruption, disk limits, restore, clean-machine packaging and no Python dependency. Report measured CER/WER and resource usage; see MODEL_GRADUATION.md. No production release before all directive acceptance criteria pass.
