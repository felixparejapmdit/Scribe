use crate::error::{Error, Result};
use crate::ingest::Kind;
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Ordered migrations; index + 1 is the schema version. Never edit a released entry.
const MIGRATIONS: &[&str] = &[SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4, SCHEMA_V5];
const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

const SCHEMA_V1: &str = r#"
CREATE TABLE import_batches (
  id INTEGER PRIMARY KEY,
  folder TEXT NOT NULL,
  started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE sources (
  id TEXT PRIMARY KEY,                       -- SHA-256 of the original bytes (hex)
  original_name TEXT NOT NULL,
  original_path TEXT NOT NULL,               -- where it was imported from (informational)
  stored_name TEXT NOT NULL,                 -- file name under originals/
  kind TEXT NOT NULL CHECK (kind IN ('pdf','image')),
  byte_size INTEGER NOT NULL,
  page_count INTEGER NOT NULL CHECK (page_count > 0),
  batch_id INTEGER NOT NULL REFERENCES import_batches(id),
  imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE pages (
  id TEXT PRIMARY KEY,                       -- <sha256[..16]>-p<0001>
  source_id TEXT NOT NULL REFERENCES sources(id),
  page_index INTEGER NOT NULL,               -- 0-based position in the source
  width REAL NOT NULL,                       -- PDF points, or pixels for image sources
  height REAL NOT NULL,
  features TEXT NOT NULL,                    -- JSON segment::PageFeatures
  UNIQUE (source_id, page_index)
);
CREATE TABLE edits (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,
  detail TEXT NOT NULL,                      -- JSON request
  before_state TEXT NOT NULL,                -- JSON snapshot of every affected letter
  after_state TEXT NOT NULL,
  undo_of INTEGER REFERENCES edits(id),
  undone_by INTEGER REFERENCES edits(id),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE letters (
  id TEXT PRIMARY KEY,
  status TEXT NOT NULL CHECK (status IN ('active','retired')),
  origin TEXT NOT NULL CHECK (origin IN ('auto','split')),
  split_from TEXT REFERENCES letters(id),
  merged_into TEXT REFERENCES letters(id),
  current_version INTEGER NOT NULL,
  approved_version INTEGER,
  confidence REAL,                           -- automatic proposals only
  reasons TEXT NOT NULL,                     -- JSON array of strings
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE letter_versions (
  letter_id TEXT NOT NULL REFERENCES letters(id),
  version INTEGER NOT NULL,
  pages TEXT NOT NULL,                       -- JSON [edit::PageRef]
  edit_id INTEGER REFERENCES edits(id),      -- NULL for import proposals
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (letter_id, version)
);
CREATE INDEX letters_status ON letters(status);

-- Source records, pages and letter versions are append-only.
CREATE TRIGGER sources_no_update BEFORE UPDATE ON sources BEGIN SELECT RAISE(ABORT, 'sources are immutable'); END;
CREATE TRIGGER sources_no_delete BEFORE DELETE ON sources BEGIN SELECT RAISE(ABORT, 'sources are immutable'); END;
CREATE TRIGGER pages_no_update BEFORE UPDATE ON pages BEGIN SELECT RAISE(ABORT, 'pages are immutable'); END;
CREATE TRIGGER pages_no_delete BEFORE DELETE ON pages BEGIN SELECT RAISE(ABORT, 'pages are immutable'); END;
CREATE TRIGGER versions_no_update BEFORE UPDATE ON letter_versions BEGIN SELECT RAISE(ABORT, 'letter versions are immutable'); END;
CREATE TRIGGER versions_no_delete BEFORE DELETE ON letter_versions BEGIN SELECT RAISE(ABORT, 'letter versions are immutable'); END;
CREATE TRIGGER letters_no_delete BEFORE DELETE ON letters BEGIN SELECT RAISE(ABORT, 'letters are retired, never deleted'); END;
"#;

/// M3: teacher (Gemini) authorizations and runs; M4 groundwork: transcript revisions.
const SCHEMA_V2: &str = r#"
CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE authorizations (
  id INTEGER PRIMARY KEY,
  letters TEXT NOT NULL,                     -- JSON [{letter, version}]
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  endpoint TEXT NOT NULL,
  purpose TEXT NOT NULL,
  pages INTEGER NOT NULL,
  estimated_input_tokens INTEGER NOT NULL,
  includes_test INTEGER NOT NULL DEFAULT 0,
  granted_by TEXT NOT NULL,
  granted_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE teacher_runs (
  id INTEGER PRIMARY KEY,
  authorization_id INTEGER NOT NULL REFERENCES authorizations(id),
  letter_id TEXT NOT NULL REFERENCES letters(id),
  letter_version INTEGER NOT NULL,
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  request_sha256 TEXT NOT NULL,              -- hash of prompt + images sent (never the key)
  status TEXT NOT NULL CHECK (status IN ('ok','failed')),
  attempts INTEGER NOT NULL,
  http_status INTEGER,
  raw_response TEXT,                         -- exactly as received
  error TEXT,
  input_tokens INTEGER,
  output_tokens INTEGER,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE transcripts (
  id INTEGER PRIMARY KEY,
  letter_id TEXT NOT NULL REFERENCES letters(id),
  letter_version INTEGER NOT NULL,
  origin TEXT NOT NULL CHECK (origin IN ('teacher','student','human')),
  teacher_run_id INTEGER REFERENCES teacher_runs(id),
  model_id TEXT,                             -- student model version
  parent_id INTEGER REFERENCES transcripts(id),
  body TEXT NOT NULL,                        -- JSON transcript::Transcript
  review_status TEXT NOT NULL CHECK (review_status IN ('raw','verified','corrected','rejected','ambiguous')),
  reviewer TEXT,
  note TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX transcripts_letter ON transcripts(letter_id, id);
CREATE TABLE letter_meta (
  letter_id TEXT PRIMARY KEY REFERENCES letters(id),
  writer_group TEXT,                         -- pseudonymous; fixed once the letter has a split
  categories TEXT NOT NULL DEFAULT '{}',     -- JSON labels, e.g. {"style":"cursive"}
  training_allowed INTEGER NOT NULL DEFAULT 0,
  updated_by TEXT,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE splits (
  group_key TEXT PRIMARY KEY,                -- writer group, or the letter ID when the writer is unknown
  split TEXT NOT NULL CHECK (split IN ('train','val','test')),
  assigned_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TRIGGER splits_immutable BEFORE UPDATE ON splits BEGIN SELECT RAISE(ABORT, 'split assignments are permanent'); END;
CREATE TRIGGER splits_no_delete BEFORE DELETE ON splits BEGIN SELECT RAISE(ABORT, 'split assignments are permanent'); END;
CREATE TRIGGER authorizations_immutable BEFORE UPDATE ON authorizations BEGIN SELECT RAISE(ABORT, 'authorizations are immutable'); END;
CREATE TRIGGER authorizations_no_delete BEFORE DELETE ON authorizations BEGIN SELECT RAISE(ABORT, 'authorizations are immutable'); END;
CREATE TRIGGER teacher_runs_immutable BEFORE UPDATE ON teacher_runs BEGIN SELECT RAISE(ABORT, 'teacher runs are immutable'); END;
CREATE TRIGGER teacher_runs_no_delete BEFORE DELETE ON teacher_runs BEGIN SELECT RAISE(ABORT, 'teacher runs are immutable'); END;
CREATE TRIGGER transcripts_immutable BEFORE UPDATE ON transcripts BEGIN SELECT RAISE(ABORT, 'transcripts are immutable'); END;
CREATE TRIGGER transcripts_no_delete BEFORE DELETE ON transcripts BEGIN SELECT RAISE(ABORT, 'transcripts are immutable'); END;
"#;

/// M4: human-verified line layouts and immutable dataset snapshots.
const SCHEMA_V3: &str = r#"
CREATE TABLE line_layouts (
  id INTEGER PRIMARY KEY,
  letter_id TEXT NOT NULL REFERENCES letters(id),
  letter_version INTEGER NOT NULL,
  page_id TEXT NOT NULL REFERENCES pages(id),
  bands TEXT NOT NULL,                       -- JSON [[y0, y1], ...] normalized on the rotated+cropped page
  created_by TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX line_layouts_page ON line_layouts(letter_id, letter_version, page_id, id);
CREATE TABLE dataset_snapshots (
  version INTEGER PRIMARY KEY,
  dir TEXT NOT NULL,
  manifest_sha256 TEXT NOT NULL,
  summary TEXT NOT NULL,                     -- JSON dataset::SnapshotSummary
  created_by TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TRIGGER line_layouts_immutable BEFORE UPDATE ON line_layouts BEGIN SELECT RAISE(ABORT, 'layouts are immutable'); END;
CREATE TRIGGER line_layouts_no_delete BEFORE DELETE ON line_layouts BEGIN SELECT RAISE(ABORT, 'layouts are immutable'); END;
CREATE TRIGGER snapshots_immutable BEFORE UPDATE ON dataset_snapshots BEGIN SELECT RAISE(ABORT, 'snapshots are immutable'); END;
CREATE TRIGGER snapshots_no_delete BEFORE DELETE ON dataset_snapshots BEGIN SELECT RAISE(ABORT, 'snapshots are immutable'); END;
"#;

/// M6-M8: student model registry, graduation evaluations, activation history, inference runs.
const SCHEMA_V4: &str = r#"
CREATE TABLE models (
  id TEXT PRIMARY KEY,
  dir TEXT NOT NULL,                         -- under models/, files never modified after registration
  package TEXT NOT NULL,                     -- JSON models::ModelPackage (provenance, file hashes)
  status TEXT NOT NULL CHECK (status IN ('candidate','approved','rejected')),
  registered_by TEXT NOT NULL,
  registered_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE evaluations (
  id INTEGER PRIMARY KEY,
  model_id TEXT NOT NULL REFERENCES models(id),
  passed INTEGER NOT NULL,
  report TEXT NOT NULL,                      -- JSON models::GraduationReport
  created_by TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE model_events (
  id INTEGER PRIMARY KEY,
  model_id TEXT REFERENCES models(id),       -- NULL for "no active model"
  event TEXT NOT NULL CHECK (event IN ('registered','approved','rejected','activated','rolled_back')),
  by TEXT NOT NULL,
  note TEXT,
  at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE inference_runs (
  id INTEGER PRIMARY KEY,
  model_id TEXT NOT NULL REFERENCES models(id),
  letters INTEGER NOT NULL,
  pages INTEGER NOT NULL,
  lines INTEGER NOT NULL,
  seconds REAL NOT NULL,
  peak_memory_mb REAL,
  device TEXT NOT NULL,
  experimental INTEGER NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TRIGGER evaluations_immutable BEFORE UPDATE ON evaluations BEGIN SELECT RAISE(ABORT, 'evaluations are immutable'); END;
CREATE TRIGGER evaluations_no_delete BEFORE DELETE ON evaluations BEGIN SELECT RAISE(ABORT, 'evaluations are immutable'); END;
CREATE TRIGGER model_events_immutable BEFORE UPDATE ON model_events BEGIN SELECT RAISE(ABORT, 'model history is immutable'); END;
CREATE TRIGGER model_events_no_delete BEFORE DELETE ON model_events BEGIN SELECT RAISE(ABORT, 'model history is immutable'); END;
CREATE TRIGGER models_no_delete BEFORE DELETE ON models BEGIN SELECT RAISE(ABORT, 'models are never deleted from the registry'); END;
"#;

/// M8: separate, logged training runs.
const SCHEMA_V5: &str = r#"
CREATE TABLE training_runs (
  id INTEGER PRIMARY KEY,
  snapshot_version INTEGER NOT NULL REFERENCES dataset_snapshots(version),
  out_dir TEXT NOT NULL,
  log_path TEXT NOT NULL,
  options TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('running','completed','failed','cancelled','interrupted')),
  exit_code INTEGER,
  model_id TEXT REFERENCES models(id),
  started_by TEXT NOT NULL,
  started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  finished_at TEXT
);
CREATE TRIGGER training_runs_no_delete BEFORE DELETE ON training_runs BEGIN SELECT RAISE(ABORT, 'training history is kept'); END;
"#;

fn root_config() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Scribe").join("data-root.txt"))
}

/// A new data folder is readable only by the current Windows account, SYSTEM and Administrators,
/// instead of inheriting "Users" access from the drive root.
#[cfg(windows)]
fn restrict_access(root: &Path) {
    let (Ok(domain), Ok(user)) = (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) else { return };
    // Best effort: if icacls fails the folder keeps inherited permissions; the data is still intact.
    let _ = std::process::Command::new("icacls")
        .arg(root)
        .args(["/inheritance:r", "/grant:r", &format!("{domain}\\{user}:(OI)(CI)F"), "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "/Q"])
        .output();
}

#[cfg(not(windows))]
fn restrict_access(_root: &Path) {}

/// Where a page's pixels come from.
#[derive(Debug, Clone)]
pub struct PageLocation {
    pub path: PathBuf,
    pub kind: Kind,
    pub index: u32,
}

pub struct Store {
    root: PathBuf,
    pub(crate) conn: Connection,
}

impl Store {
    /// `SCRIBE_DATA` if set, else the folder chosen in Settings (`%APPDATA%\Scribe\data-root.txt`),
    /// else `C:\ScribeData`.
    pub fn default_root() -> PathBuf {
        if let Some(p) = std::env::var_os("SCRIBE_DATA") {
            return p.into();
        }
        root_config()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ScribeData"))
    }

    /// Makes `root` the data folder used from the next start (e.g. after restoring a backup).
    pub fn set_default_root(root: &Path) -> Result<()> {
        Store::open(root)?; // must be a valid, openable library
        let file = root_config().ok_or_else(|| Error::Integrity("APPDATA is not set".into()))?;
        std::fs::create_dir_all(file.parent().expect("parent"))?;
        std::fs::write(file, root.display().to_string())?;
        Ok(())
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Store> {
        let root = root.into();
        let fresh = !root.exists();
        for dir in ["originals", "cache", "db"] {
            std::fs::create_dir_all(root.join(dir))?;
        }
        if fresh {
            restrict_access(&root);
        }
        let conn = Connection::open(root.join("db").join("scribe.sqlite"))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
        // FULL: a committed edit survives power loss (directive: avoid silent data loss).
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let store = Store { root, conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let version: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::Integrity(format!(
                "database schema v{version} is newer than this Scribe build (v{SCHEMA_VERSION})"
            )));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            self.conn.execute_batch(&format!("BEGIN; {sql} PRAGMA user_version = {}; COMMIT;", i + 1))?;
        }
        Ok(())
    }

    /// Current UTC time in the database's timestamp format.
    pub fn now(&self) -> Result<String> {
        Ok(self.conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| r.get(0))?)
    }

    /// Page size as stored at import (PDF points, or pixels for image sources).
    pub fn page_size(&self, page_id: &str) -> Result<(f64, f64)> {
        self.conn
            .query_row("SELECT width, height FROM pages WHERE id = ?1", [page_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("page {page_id}")))
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn originals_dir(&self) -> PathBuf {
        self.root.join("originals")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn has_source(&self, sha256: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT original_name FROM sources WHERE id = ?1", [sha256], |r| r.get(0))
            .optional()?)
    }

    pub fn page_location(&self, page_id: &str) -> Result<PageLocation> {
        self.conn
            .query_row(
                "SELECT s.stored_name, s.kind, p.page_index FROM pages p
                 JOIN sources s ON s.id = p.source_id WHERE p.id = ?1",
                [page_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, u32>(2)?)),
            )
            .optional()?
            .map(|(stored, kind, index)| PageLocation {
                path: self.originals_dir().join(stored),
                kind: if kind == "pdf" { Kind::Pdf } else { Kind::Image },
                index,
            })
            .ok_or_else(|| Error::NotFound(format!("page {page_id}")))
    }
}
