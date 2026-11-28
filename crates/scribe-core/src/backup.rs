//! Backup and verified restore.
//!
//! A backup is a folder holding a consistent copy of the database (SQLite online backup), the
//! original files, dataset snapshots and registered models, with a SHA-256 for every file.
//! Restore verifies every checksum and only ever writes into an empty folder.

use crate::edit::check_integrity;
use crate::error::{request, Error, Result};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub const FORMAT: &str = "scribe-backup/1";
/// What a backup contains besides the database. The render cache, checkpoints and logs are rebuildable or bulky.
const FOLDERS: [&str; 3] = ["originals", "datasets", "models"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub created_at: String,
    pub scribe_version: String,
    pub created_by: String,
    /// Relative path (forward slashes) -> SHA-256.
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupSummary {
    pub dir: String,
    pub files: usize,
    pub bytes: u64,
    /// Set when the backup sits on the same drive as the data (not disaster recovery).
    pub warning: Option<String>,
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue; // partial writes (.x.partial) are never backed up
        }
        if e.file_type()?.is_dir() {
            walk(&e.path(), base, out)?;
        } else {
            out.push(e.path().strip_prefix(base).expect("under base").to_path_buf());
        }
    }
    Ok(())
}

fn rel(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn drive(p: &Path) -> Option<String> {
    match p.components().next()? {
        Component::Prefix(x) => Some(x.as_os_str().to_string_lossy().to_uppercase()),
        _ => None,
    }
}

pub fn create(store: &Store, dest_parent: &Path, by: &str) -> Result<BackupSummary> {
    if by.trim().is_empty() {
        return Err(request("the person making the backup is required"));
    }
    std::fs::create_dir_all(dest_parent)?;
    let root = store.root().canonicalize()?;
    let dest_parent = dest_parent.canonicalize()?;
    if dest_parent.starts_with(&root) {
        return Err(request("choose a backup location outside Scribe's data folder"));
    }
    let mut files = Vec::new();
    for f in FOLDERS {
        walk(&root.join(f), &root, &mut files)?;
    }
    let bytes: u64 = files.iter().map(|f| std::fs::metadata(root.join(f)).map(|m| m.len()).unwrap_or(0)).sum::<u64>()
        + std::fs::metadata(root.join("db/scribe.sqlite")).map(|m| m.len()).unwrap_or(0);
    let free = crate::storage::free_bytes(&dest_parent)?;
    if free < bytes + bytes / 20 + 100_000_000 {
        return Err(request(format!("the backup needs about {:.1} GB; the destination has {:.1} GB free", bytes as f64 / 1e9, free as f64 / 1e9)));
    }

    let stamp = store.now()?.replace([':', '-'], "").replace('T', "-");
    let name = format!("scribe-backup-{}", &stamp[..15]);
    let dir = dest_parent.join(&name);
    let tmp = dest_parent.join(format!(".{name}.partial"));
    if dir.exists() {
        return Err(Error::Integrity(format!("{} already exists", dir.display())));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("db"))?;

    let mut manifest = Manifest {
        format: FORMAT.into(),
        created_at: store.now()?,
        scribe_version: env!("CARGO_PKG_VERSION").into(),
        created_by: by.into(),
        files: BTreeMap::new(),
    };
    {
        // Consistent snapshot of the live database, even while the app keeps running.
        let mut dst = rusqlite::Connection::open(tmp.join("db/scribe.sqlite"))?;
        rusqlite::backup::Backup::new(&store.conn, &mut dst)?.run_to_completion(256, Duration::ZERO, None)?;
    }
    manifest.files.insert("db/scribe.sqlite".into(), sha256_file(&tmp.join("db/scribe.sqlite"))?);
    for f in &files {
        let (src, dst) = (root.join(f), tmp.join(f));
        std::fs::create_dir_all(dst.parent().expect("parent"))?;
        std::fs::copy(&src, &dst)?;
        let (a, b) = (sha256_file(&src)?, sha256_file(&dst)?);
        if a != b {
            return Err(Error::Integrity(format!("{} changed while it was being copied", rel(f))));
        }
        manifest.files.insert(rel(f), b);
    }
    std::fs::write(tmp.join("manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;
    std::fs::rename(&tmp, &dir)?;
    let warning = (drive(&dir) == drive(&root) && drive(&root).is_some())
        .then(|| "this backup is on the same drive as the data; it will not survive a drive failure. Keep a copy on another drive.".to_string());
    Ok(BackupSummary { dir: dir.display().to_string(), files: manifest.files.len(), bytes, warning })
}

/// Re-hashes every file of a backup. Fails on any missing, extra-modified or tampered file.
pub fn verify(dir: &Path) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(dir.join("manifest.json"))?)?;
    if manifest.format != FORMAT {
        return Err(request(format!("not a Scribe backup ({})", manifest.format)));
    }
    if !manifest.files.contains_key("db/scribe.sqlite") {
        return Err(Error::Integrity("backup has no database".into()));
    }
    for (path, expected) in &manifest.files {
        if path.split('/').any(|c| c == ".." || c.is_empty()) {
            return Err(Error::Integrity(format!("unsafe path in manifest: {path}")));
        }
        let got = sha256_file(&dir.join(path)).map_err(|e| Error::Integrity(format!("{path}: {e}")))?;
        if &got != expected {
            return Err(Error::Integrity(format!("{path} does not match its checksum")));
        }
    }
    Ok(manifest)
}

/// Restores into `new_root`, which must not exist or be empty. Verifies the copy and the database.
pub fn restore(backup_dir: &Path, new_root: &Path) -> Result<Store> {
    let manifest = verify(backup_dir)?;
    if new_root.exists() && std::fs::read_dir(new_root)?.next().is_some() {
        return Err(request("restore needs an empty folder; existing data is never overwritten"));
    }
    for (path, expected) in &manifest.files {
        let dst = new_root.join(path);
        std::fs::create_dir_all(dst.parent().expect("parent"))?;
        std::fs::copy(backup_dir.join(path), &dst)?;
        if &sha256_file(&dst)? != expected {
            return Err(Error::Integrity(format!("{path} was not copied correctly")));
        }
        if path.starts_with("originals/") || path.starts_with("models/") {
            let mut perms = std::fs::metadata(&dst)?.permissions();
            perms.set_readonly(true);
            std::fs::set_permissions(&dst, perms)?;
        }
    }
    let store = Store::open(new_root)?;
    let ok: String = store.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(Error::Integrity(format!("restored database failed its integrity check: {ok}")));
    }
    check_integrity(&store.conn)?;
    Ok(store)
}
