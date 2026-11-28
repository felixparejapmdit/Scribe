# Engineering rules

The owner-supplied PROJECT_DIRECTIVE.md takes precedence over all earlier SulatAI plans and these supporting specifications. Preserve the existing Rust application; audit before selecting frameworks.

Preserve existing Rust framework and functioning components unless measured evidence justifies changes. Use typed interfaces, transactional persistence, bounded jobs, cancellation, safe paths, immutable source hashes, versioned artifacts, secure credentials, accessible desktop UI and reproducible builds. Keep Python training separate. Pin compatible dependencies after audit. No speculative installs, Docker initially, automatic grammar correction, or unverified labels as ground truth. Use synthetic fixtures in CI. Never commit secrets, letters, weights, datasets, caches or build outputs. Enforce storage limits and approval gates. Report actual test commands/results and limitations.
