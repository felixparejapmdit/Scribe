//! Student model packages: format, integrity checks, the embedded model and the active model.
//!
//! A model package (written by training/export_model.py) is copied into `models/<id>/` with every
//! file's SHA-256 checked, and re-verified before use. Registration, graduation, approval and
//! rollback live in `registry` (Studio only). Graduation compares the candidate with teacher
//! output and the current model on the same human-verified, held-out test letters. Promotion
//! needs a passing report AND a person's approval; nothing is ever promoted automatically.
//! A production build (no `studio` feature) uses only the model embedded in its installer.

use crate::error::{request, Error, Result};
use crate::store::Store;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const PACKAGE_FORMAT: &str = "scribe-model/1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPackage {
    pub format: String,
    pub id: String,
    pub architecture: String,
    pub base: String,
    pub base_revision: String,
    pub snapshot_sha256: String,
    pub synthetic_data: bool,
    /// Summary of training/run.json (hyperparameters, versions, validation metrics).
    #[serde(default)]
    pub training: serde_json::Value,
    /// Runtime-specific settings (preprocessing, token IDs, decoding limits).
    #[serde(default)]
    pub runtime: serde_json::Value,
    /// File name (relative to the package directory) -> SHA-256.
    pub files: BTreeMap<String, String>,
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    let mut f = std::fs::File::open(path)?;
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !id.starts_with('.')
}

fn verify_files(dir: &Path, pkg: &ModelPackage) -> Result<()> {
    if pkg.files.is_empty() {
        return Err(request("model package lists no files"));
    }
    for (name, expected) in &pkg.files {
        if name.contains("..") || Path::new(name).is_absolute() {
            return Err(request(format!("unsafe file name in package: {name}")));
        }
        let got = sha256_file(&dir.join(name)).map_err(|e| Error::Integrity(format!("{name}: {e}")))?;
        if &got != expected {
            return Err(Error::Integrity(format!("{name} does not match its recorded checksum")));
        }
    }
    Ok(())
}

pub fn read_package(dir: &Path) -> Result<ModelPackage> {
    let pkg: ModelPackage = serde_json::from_str(&std::fs::read_to_string(dir.join("model.json"))?)?;
    if pkg.format != PACKAGE_FORMAT {
        return Err(request(format!("unsupported model package format {}", pkg.format)));
    }
    if !valid_id(&pkg.id) {
        return Err(request("model ID may contain only letters, digits, '-', '_' and '.'"));
    }
    Ok(pkg)
}

/// The base model shipped with Scribe (scripts/fetch-model.ps1): Microsoft's published weights, never
/// fine-tuned on Scribe data and never in the registry, so it can only run in experimental mode.
pub const BUILTIN_ID: &str = "builtin-trocr-base-handwritten";

/// Folder of the built-in model: `SCRIBE_BUILTIN_MODEL_DIR`, else `models/builtin` beside the executable
/// (installed by the installer), else the dev checkout's copy (debug builds only). None if not installed.
pub fn builtin_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("SCRIBE_BUILTIN_MODEL_DIR") {
        Some(d) => PathBuf::from(d),
        None => {
            let installed = std::env::current_exe().ok()?.parent()?.join("models").join("builtin");
            if cfg!(debug_assertions) && !installed.join("model.json").exists() {
                crate::render::dev_path("../../third_party/trocr-base-handwritten")
            } else {
                installed
            }
        }
    };
    dir.join("model.json").exists().then_some(dir)
}

/// The built-in model's manifest, if installed (files are re-hashed by `verify_builtin` before use).
pub fn builtin() -> Option<ModelPackage> {
    read_package(&builtin_dir()?).ok().filter(|p| p.id == BUILTIN_ID)
}

fn verify_builtin() -> Result<(PathBuf, ModelPackage)> {
    let dir = builtin_dir().ok_or_else(|| Error::NotFound("the built-in model is not installed".into()))?;
    let pkg = read_package(&dir)?;
    if pkg.id != BUILTIN_ID {
        return Err(Error::Integrity(format!("{} does not hold the built-in model", dir.display())));
    }
    verify_files(&dir, &pkg)?;
    Ok((dir, pkg))
}

/// Re-checks every file of a registered model against its recorded checksum. The built-in model is
/// checked where it is installed, and recorded as a candidate on first use (inference runs, evaluations
/// and approval refer to registry rows), so it follows the same graduation rules as any other model.
pub fn verify(store: &Store, id: &str) -> Result<(PathBuf, ModelPackage)> {
    if id == BUILTIN_ID {
        let (dir, pkg) = verify_builtin()?;
        // shortcut: the row keeps the first-seen manifest; a future bundled revision needs a new BUILTIN_ID.
        let inserted = store.conn.execute(
            "INSERT OR IGNORE INTO models (id, dir, package, status, registered_by) VALUES (?1, ?2, ?3, 'candidate', 'Scribe (built-in)')",
            params![pkg.id, dir.display().to_string(), serde_json::to_string(&pkg)?],
        )?;
        if inserted == 1 {
            store.conn.execute("INSERT INTO model_events (model_id, event, by) VALUES (?1, 'registered', 'Scribe (built-in)')", [&pkg.id])?;
        }
        return Ok((dir, pkg));
    }
    if !cfg!(feature = "studio") {
        return Err(request("this production build transcribes only with the model embedded in it"));
    }
    let (dir, pkg): (String, String) = store
        .conn
        .query_row("SELECT dir, package FROM models WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("model {id}")))?;
    let pkg: ModelPackage = serde_json::from_str(&pkg)?;
    let dir = PathBuf::from(dir);
    verify_files(&dir, &pkg)?;
    Ok((dir, pkg))
}

/// The approved model that transcribes by default. A production build only ever uses its embedded
/// model, even with a database restored from Studio.
pub fn active(store: &Store) -> Result<Option<String>> {
    Ok(store.setting("models.active")?.filter(|s| !s.is_empty() && (cfg!(feature = "studio") || s == BUILTIN_ID)))
}

#[cfg(feature = "studio")]
mod registry;
#[cfg(feature = "studio")]
pub use registry::*;
