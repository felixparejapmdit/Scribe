# Internal interfaces

Use typed Rust commands/services appropriate to existing framework; no mandatory REST API. Contracts: import, segment/revise, teacher request, local inference, review/approve, snapshot/export, train/evaluate, activate/rollback, cancel/status. Validate inputs and permissions at service boundary. Job IDs, durable states, idempotency, bounded retries and progress. Python training exchanges versioned manifests and checksummed artifacts, not arbitrary executable commands.
