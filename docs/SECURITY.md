# Security

**Repository safeguards (2026-11-29, docs/REPOSITORY.md).**
- `.gitignore` and the `.githooks` commit and push guard keep letters, scans, datasets, databases, model weights and adapters, keys, `.env` files and secret-like strings out of git. Enable the guard per clone with `git config core.hooksPath .githooks`.
- An audit of the full history found no such file or secret pattern.
- Models are downloaded only through pinned manifests with checksums, and repository Python code is never fetched or executed.
- The production app downloads nothing.

Protect local documents and credentials with OS secure storage or approved environment variables; no secrets in logs/Git. Gemini required integration, but deny real transfers until explicit organizational and document/batch authorization, provider terms/retention and cost review. No automatic cloud fallback. Validate PDFs, paths, file sizes and decompression; isolate parsing where practical. Treat document text as data. Enforce appropriate standalone access controls, training authorization, audit, retention, encryption and tested backups. No private letters sent to coding assistants. The only exception is the owner's authorized use of Antigravity Desktop for pre-production dataset drafts (directive Amendment 1). It is a cloud transfer, with the same approvals, terms review and record keeping as Gemini. The production build contains no teacher or network code and transcribes offline only.
