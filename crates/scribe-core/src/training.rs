//! Controlled retraining (M8). Training is a separate Python process launched on request; its output
//! is exported as a model package and registered as a *candidate*. Activation still requires
//! graduation and a person's approval (see `models`). Nothing here changes the active model.

use crate::dataset;
use crate::error::{request, Error, Result};
use crate::models;
use crate::storage;
use crate::store::Store;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Python interpreter and scripts: `SCRIBE_PYTHON` / `SCRIBE_TRAINING_DIR`, else the dev checkout's venv.
/// Training is an administrator task; end users never need Python.
pub fn environment() -> Result<(PathBuf, PathBuf)> {
    let scripts = std::env::var_os("SCRIBE_TRAINING_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::render::dev_path("../../training"));
    let python = std::env::var_os("SCRIBE_PYTHON").map(PathBuf::from).unwrap_or_else(|| scripts.join(".venv/Scripts/python.exe"));
    if !python.exists() || !scripts.join("train.py").exists() {
        return Err(request(
            "the training environment is not installed on this computer (see training/requirements.txt); training is an administrator task",
        ));
    }
    Ok((python, scripts))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrainOptions {
    pub epochs: u32,
    pub batch: u32,
    pub accum: u32,
    pub lr: f64,
    pub train_encoder: bool,
    /// 0 = no limit. Small values are for smoke tests.
    pub max_steps: u32,
}

impl Default for TrainOptions {
    fn default() -> Self {
        TrainOptions { epochs: 6, batch: 4, accum: 4, lr: 3e-5, train_encoder: false, max_steps: 0 }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TrainingRun {
    pub id: i64,
    pub snapshot_version: i64,
    pub out_dir: String,
    pub log_path: String,
    pub options: TrainOptions,
    pub status: String,
    pub exit_code: Option<i32>,
    pub model_id: Option<String>,
    pub started_by: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    /// training/run.json when present (metrics, peak VRAM, provenance).
    pub summary: Option<serde_json::Value>,
    pub log_tail: String,
}

/// Any run still marked running belongs to a previous session that ended; record it as interrupted.
pub fn recover(store: &Store) -> Result<usize> {
    Ok(store.conn.execute(
        "UPDATE training_runs SET status = 'interrupted', finished_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE status = 'running'",
        [],
    )?)
}

/// Starts `train.py` on a snapshot. Returns the run ID and the child process (the caller waits on it).
pub fn start(store: &Store, snapshot_version: i64, opts: &TrainOptions, by: &str) -> Result<(i64, Child)> {
    if by.trim().is_empty() {
        return Err(request("the person starting training is required"));
    }
    let running: bool = store.conn.query_row("SELECT EXISTS(SELECT 1 FROM training_runs WHERE status = 'running')", [], |r| r.get(0))?;
    if running {
        return Err(request("a training run is already in progress; one GPU job at a time"));
    }
    let snap = dataset::status(store)?
        .snapshots
        .into_iter()
        .find(|s| s.version == snapshot_version)
        .ok_or_else(|| Error::NotFound(format!("snapshot v{snapshot_version:04}")))?;
    if snap.samples.get("train").copied().unwrap_or(0) == 0 || snap.samples.get("val").copied().unwrap_or(0) == 0 {
        return Err(request("the snapshot needs training and validation samples"));
    }
    let (python, scripts) = environment()?;
    // best + latest checkpoints of TrOCR-base in fp32 are about 2.7 GB.
    storage::ensure_job_allowed(store, 3_000_000_000, "training")?;
    store.conn.execute(
        "INSERT INTO training_runs (snapshot_version, out_dir, log_path, options, status, started_by) VALUES (?1, '', '', ?2, 'running', ?3)",
        params![snapshot_version, serde_json::to_string(opts)?, by],
    )?;
    let id = store.conn.last_insert_rowid();
    let out = store.root().join("checkpoints").join(format!("run-{id:04}"));
    let logs = store.root().join("logs");
    std::fs::create_dir_all(&logs)?;
    let log_path = logs.join(format!("training-{id:04}.log"));
    store.conn.execute(
        "UPDATE training_runs SET out_dir = ?2, log_path = ?3 WHERE id = ?1",
        params![id, out.display().to_string(), log_path.display().to_string()],
    )?;
    let log = std::fs::File::create(&log_path)?;
    let mut cmd = Command::new(python);
    cmd.arg(scripts.join("train.py"))
        .arg("--snapshot")
        .arg(&snap.dir)
        .arg("--out")
        .arg(&out)
        .args(["--epochs", &opts.epochs.to_string(), "--batch", &opts.batch.to_string(), "--accum", &opts.accum.to_string()])
        .args(["--lr", &opts.lr.to_string(), "--max-steps", &opts.max_steps.to_string()])
        // The model cache (SCRIBE_MODEL_CACHE, default training/.hf-cache) and offline mode are set by
        // training/scribe_train/model_cache.py, so Studio and command-line runs use the same weights.
        .env("PYTHONUNBUFFERED", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    if opts.train_encoder {
        cmd.arg("--train-encoder");
    }
    match cmd.spawn() {
        Ok(child) => Ok((id, child)),
        Err(e) => {
            finish(store, id, None, false)?;
            Err(request(format!("could not start training: {e}")))
        }
    }
}

/// Records how a run ended. A run counts as completed only if train.py wrote status "completed".
pub fn finish(store: &Store, id: i64, exit_code: Option<i32>, cancelled: bool) -> Result<()> {
    let out: String = store.conn.query_row("SELECT out_dir FROM training_runs WHERE id = ?1", [id], |r| r.get(0))?;
    let completed = exit_code == Some(0) && read_summary(Path::new(&out)).is_some_and(|s| s["status"] == "completed");
    let status = if cancelled { "cancelled" } else if completed { "completed" } else { "failed" };
    store.conn.execute(
        "UPDATE training_runs SET status = ?2, exit_code = ?3, finished_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?1",
        params![id, status, exit_code],
    )?;
    Ok(())
}

fn read_summary(out: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(out.join("run.json")).ok()?).ok()
}

fn tail(path: &Path, max: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(max)..].join("\n")
}

pub fn list(store: &Store) -> Result<Vec<TrainingRun>> {
    let mut stmt = store.conn.prepare(
        "SELECT id, snapshot_version, out_dir, log_path, options, status, exit_code, model_id, started_by, started_at, finished_at
         FROM training_runs ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<i32>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, String>(9)?,
            r.get::<_, Option<String>>(10)?,
        ))
    })?;
    rows.map(|row| {
        let (id, snapshot_version, out_dir, log_path, options, status, exit_code, model_id, started_by, started_at, finished_at) = row?;
        Ok(TrainingRun {
            summary: read_summary(Path::new(&out_dir)),
            log_tail: tail(Path::new(&log_path), 12),
            options: serde_json::from_str(&options)?,
            id,
            snapshot_version,
            out_dir,
            log_path,
            status,
            exit_code,
            model_id,
            started_by,
            started_at,
            finished_at,
        })
    })
    .collect()
}

/// Exports a completed run as a model package and registers it as a candidate.
pub fn export_and_register(store: &Store, run_id: i64, by: &str) -> Result<String> {
    let (out, status, existing): (String, String, Option<String>) = store
        .conn
        .query_row("SELECT out_dir, status, model_id FROM training_runs WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("training run {run_id}")))?;
    if let Some(id) = existing {
        return Err(request(format!("this run was already registered as {id}")));
    }
    if status != "completed" {
        return Err(request(format!("only completed runs can be exported (this one is {status})")));
    }
    let (python, scripts) = environment()?;
    let stamp = store.now()?.replace([':', '-', '.'], "").replace('T', "-");
    let model_id = format!("student-{}", &stamp[..15]);
    let package = store.root().join("exports").join(&model_id);
    let output = Command::new(python)
        .arg(scripts.join("export_model.py"))
        .arg("--run")
        .arg(&out)
        .arg("--out")
        .arg(&package)
        .args(["--id", &model_id])
        .output()?;
    if !output.status.success() {
        return Err(request(format!("export failed: {}", String::from_utf8_lossy(&output.stderr).trim())));
    }
    models::register(store, &package, by)?;
    store.conn.execute("UPDATE training_runs SET model_id = ?2 WHERE id = ?1", params![run_id, model_id])?;
    Ok(model_id)
}
