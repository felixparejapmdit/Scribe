# Persistence

Audit existing storage; choose transactional database suitable for desktop and actual concurrency. SQLite candidate for single workstation; shared deployment requires separate design. Entities: source files/pages, correspondence and membership revisions, regions, raw teacher/student outputs, human revisions/reviews, dataset samples/versions/splits, model versions, jobs, evaluations, authorizations and audit records. Stable IDs, hashes, foreign keys, atomic writes, migration and restore tests. Large binaries outside DB. Preserve raw outputs and lineage.
