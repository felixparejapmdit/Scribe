# Desktop packaging

**Amendment 1 (2026-11-29):** deploy the production build only after its embedded model has passed the accuracy, performance, reliability and integration gates (docs/RELEASE.md, M15). The production installer contains only the inference components and the validated model. It needs no Python, training tools, Antigravity or Gemini, and it makes no network calls. Scribe Studio stays on the pre-production workstation and is not distributed to end users.

Audit OS and existing Rust build. Native development, no Docker initially. Separate Python training environment from Rust release. Package supported runtime and approved model artifacts with checksums and licenses; no Python required for end users. Test clean Windows machine first if confirmed by audit, offline operation, install/update/rollback, GPU and CPU fallback if supported. No mandatory NUC/NAS or server; assess 6–20 user deployment and backup needs.
