//! Storage guardrails (docs/STORAGE.md): measured usage per category, a free-space reserve that
//! blocks heavy jobs, and a cleanup that only ever touches the disposable render cache.

use crate::error::{request, Result};
use crate::store::Store;
use serde::Serialize;
use std::path::Path;

pub const GB: f64 = 1e9;
/// Minimum free space that heavy jobs (import, snapshot, training, backup) must leave on the volume.
pub const RESERVE_GB: f64 = 30.0;
/// Default cumulative budget for Scribe's data folder (initial development + training).
pub const DEFAULT_BUDGET_GB: f64 = 50.0;

pub fn free_bytes(path: &Path) -> Result<u64> {
    Ok(fs4::available_space(path)?)
}

/// Fails if writing about `needed` bytes would leave less than the reserve free.
pub fn ensure_headroom(path: &Path, needed: u64, what: &str) -> Result<()> {
    let (free, needed) = (free_bytes(path)? as f64, needed as f64);
    let left = free - needed;
    if left < RESERVE_GB * GB {
        return Err(request(format!(
            "{what} needs about {:.1} GB, which would leave {:.1} GB free; Scribe keeps at least {RESERVE_GB:.0} GB free",
            needed / GB,
            left / GB
        )));
    }
    Ok(())
}

fn dir_size(path: &Path) -> u64 {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
            Err(_) => 0,
        })
        .sum()
}

#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    pub categories: Vec<(String, u64)>,
    pub total: u64,
    pub budget: u64,
    pub free: u64,
    pub reserve: u64,
    pub warnings: Vec<String>,
}

pub const CATEGORIES: [&str; 9] = ["originals", "cache", "db", "datasets", "models", "checkpoints", "exports", "backups", "logs"];

pub fn budget(store: &Store) -> Result<f64> {
    Ok(store.setting("storage.budget_gb")?.and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_BUDGET_GB))
}

pub fn usage(store: &Store) -> Result<Usage> {
    let categories: Vec<(String, u64)> = CATEGORIES.iter().map(|c| (c.to_string(), dir_size(&store.root().join(c)))).collect();
    let total = categories.iter().map(|c| c.1).sum();
    let budget = (budget(store)? * GB) as u64;
    let free = free_bytes(store.root())?;
    let mut warnings = Vec::new();
    if total as f64 >= budget as f64 * 0.8 {
        warnings.push(format!("Scribe uses {:.1} GB, {:.0}% of its {:.0} GB budget", total as f64 / GB, total as f64 * 100.0 / budget as f64, budget as f64 / GB));
    }
    if (free as f64) < RESERVE_GB * GB {
        warnings.push(format!("only {:.1} GB free on this drive; heavy jobs are blocked below {RESERVE_GB:.0} GB", free as f64 / GB));
    }
    Ok(Usage { categories, total, budget, free, reserve: (RESERVE_GB * GB) as u64, warnings })
}

/// Blocks heavy jobs when the data folder is at its budget or the drive is near the reserve.
pub fn ensure_job_allowed(store: &Store, needed: u64, what: &str) -> Result<()> {
    let u = usage(store)?;
    if u.total + needed > u.budget {
        return Err(request(format!("{what} would exceed Scribe's {:.0} GB storage budget; free space in Settings first", u.budget as f64 / GB)));
    }
    ensure_headroom(store.root(), needed, what)
}

/// Deletes the disposable render cache only. Originals, datasets, models and backups are never touched.
pub fn clear_cache(store: &Store) -> Result<u64> {
    let cache = store.cache_dir();
    let freed = dir_size(&cache);
    for entry in std::fs::read_dir(&cache)?.flatten() {
        if entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(freed)
}
