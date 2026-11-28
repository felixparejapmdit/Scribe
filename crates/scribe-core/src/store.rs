use crate::error::{Error, Result};
use crate::ingest::Kind;
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA_VERSION: i64 = 1;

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
    /// `SCRIBE_DATA` if set, otherwise `C:\ScribeData`.
    pub fn default_root() -> PathBuf {
        std::env::var_os("SCRIBE_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ScribeData"))
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Store> {
        let root = root.into();
        for dir in ["originals", "cache", "db"] {
            std::fs::create_dir_all(root.join(dir))?;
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
        if version < 1 {
            self.conn
                .execute_batch(&format!("BEGIN; {SCHEMA_V1} PRAGMA user_version = 1; COMMIT;"))?;
        }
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
