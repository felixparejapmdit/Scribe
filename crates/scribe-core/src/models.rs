//! Student model registry, graduation and rollback.
//!
//! A model package (written by training/export_model.py) is copied into `models/<id>/` with every
//! file's SHA-256 checked, and re-verified before use. Graduation compares the candidate with the
//! Gemini reference and the current model on the same human-verified, held-out test letters.
//! Promotion needs a passing report AND a person's approval; the previous model stays available
//! for rollback. Nothing is ever promoted automatically.

use crate::dataset;
use crate::error::{request, Error, Result};
use crate::metrics::{self, Counts, Mode, Rates};
use crate::store::Store;
use crate::transcript::Transcript;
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

/// Copies a verified package into the registry as a candidate.
pub fn register(store: &Store, package_dir: &Path, by: &str) -> Result<ModelPackage> {
    let pkg = read_package(package_dir)?;
    if pkg.id.starts_with("builtin-") {
        return Err(request("model IDs starting with 'builtin-' are reserved for the model shipped with Scribe"));
    }
    verify_files(package_dir, &pkg)?;
    let exists: bool = store.conn.query_row("SELECT EXISTS(SELECT 1 FROM models WHERE id = ?1)", [&pkg.id], |r| r.get(0))?;
    if exists {
        return Err(request(format!("model {} is already registered", pkg.id)));
    }
    let dest = store.root().join("models").join(&pkg.id);
    if dest.exists() {
        return Err(Error::Integrity(format!("{} already exists", dest.display())));
    }
    let tmp = store.root().join("models").join(format!(".{}.partial", pkg.id));
    let _ = std::fs::remove_dir_all(&tmp);
    for name in pkg.files.keys().map(String::as_str).chain(["model.json"]) {
        let target = tmp.join(name);
        std::fs::create_dir_all(target.parent().expect("parent"))?;
        std::fs::copy(package_dir.join(name), &target)?;
    }
    verify_files(&tmp, &pkg)?;
    std::fs::rename(&tmp, &dest)?;
    for name in pkg.files.keys() {
        let path = dest.join(name);
        let mut perms = std::fs::metadata(&path)?.permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms)?;
    }
    let tx = store.conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO models (id, dir, package, status, registered_by) VALUES (?1, ?2, ?3, 'candidate', ?4)",
        params![pkg.id, dest.display().to_string(), serde_json::to_string(&pkg)?, by],
    )?;
    tx.execute("INSERT INTO model_events (model_id, event, by) VALUES (?1, 'registered', ?2)", params![pkg.id, by])?;
    tx.commit()?;
    Ok(pkg)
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

pub fn active(store: &Store) -> Result<Option<String>> {
    Ok(store.setting("models.active")?.filter(|s| !s.is_empty()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraduationConfig {
    /// Maximum strict CER on the held-out test pages.
    pub max_cer: f64,
    pub max_wer: f64,
    /// Require Gemini output on every test letter and compare on the same letters.
    pub require_teacher_baseline: bool,
    /// Student CER may exceed the teacher's by at most this much (0 = meet or beat).
    pub teacher_margin: f64,
    /// Largest allowed CER increase in any labelled category versus the active model.
    pub max_category_regression: f64,
    pub min_test_letters: usize,
    pub min_test_lines: usize,
}

impl Default for GraduationConfig {
    /// Placeholders until the owner sets agreed targets; deliberately strict.
    fn default() -> Self {
        GraduationConfig {
            max_cer: 0.08,
            max_wer: 0.20,
            require_teacher_baseline: true,
            teacher_margin: 0.0,
            max_category_regression: 0.02,
            min_test_letters: 20,
            min_test_lines: 300,
        }
    }
}

impl GraduationConfig {
    pub fn load(store: &Store) -> Result<GraduationConfig> {
        Ok(match store.setting("graduation.config")? {
            Some(s) => serde_json::from_str(&s)?,
            None => GraduationConfig::default(),
        })
    }
    pub fn save(&self, store: &Store) -> Result<()> {
        if !(0.0..=1.0).contains(&self.max_cer) || !(0.0..=1.0).contains(&self.max_wer) || self.teacher_margin < 0.0 {
            return Err(request("thresholds must be between 0 and 1"));
        }
        store.set_setting("graduation.config", &serde_json::to_string(self)?)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SideBySide {
    pub student: Option<Rates>,
    pub teacher: Option<Rates>,
    pub previous: Option<Rates>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraduationReport {
    pub model_id: String,
    pub previous_model: Option<String>,
    pub normalization: String,
    pub config: GraduationConfig,
    pub test_letters: usize,
    pub test_lines: usize,
    /// Pages are compared as text (lines joined), over letters where all compared systems have output.
    pub strict: SideBySide,
    pub normalized: SideBySide,
    pub teacher_coverage: (usize, usize),
    pub by_letter: Vec<(String, Option<f64>, Option<f64>)>,
    pub by_category: BTreeMap<String, SideBySide>,
    pub synthetic_data: bool,
    pub checks: Vec<Check>,
    pub passed: bool,
    pub created_at: String,
}

fn latest_transcript(store: &Store, letter: &str, version: i64, origin: &str, model: Option<&str>) -> Result<Option<Transcript>> {
    let body: Option<String> = store
        .conn
        .query_row(
            "SELECT body FROM transcripts WHERE letter_id = ?1 AND letter_version IN (SELECT value FROM json_each(?2)) AND origin = ?3
               AND (?4 IS NULL OR model_id = ?4) ORDER BY id DESC LIMIT 1",
            params![letter, crate::transcript::same_pages_json(&store.conn, letter, version)?, origin, model],
            |r| r.get(0),
        )
        .optional()?;
    body.map(|b| Ok(serde_json::from_str(&b)?)).transpose()
}

/// A held-out test letter with its human-verified reference.
pub struct TestLetter {
    pub id: String,
    pub version: i64,
    pub reference: Transcript,
    pub categories: BTreeMap<String, String>,
}

pub fn test_letters(store: &Store) -> Result<Vec<TestLetter>> {
    let mut stmt = store
        .conn
        .prepare("SELECT id, current_version FROM letters WHERE status = 'active' AND approved_version = current_version ORDER BY id")?;
    let rows: Vec<(String, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, version) in rows {
        if dataset::split_of_letter(store, &id)?.as_deref() != Some("test") {
            continue;
        }
        if let Some((verdict, reference)) = dataset::human_reference(store, &id, version)? {
            if verdict == "verified" || verdict == "corrected" {
                let categories = dataset::meta(store, &id)?.categories;
                out.push(TestLetter { id, version, reference, categories });
            }
        }
    }
    Ok(out)
}

fn rates(c: Counts) -> Option<Rates> {
    (c.n > 0).then(|| c.into())
}

/// Builds and stores the graduation report for a candidate. Never changes which model is active.
pub fn graduate(store: &Store, model_id: &str, by: &str) -> Result<GraduationReport> {
    let cfg = GraduationConfig::load(store)?;
    let integrity = verify(store, model_id);
    let synthetic = integrity.as_ref().map(|(_, p)| p.synthetic_data).unwrap_or(false);
    let previous = active(store)?.filter(|a| a != model_id);
    let letters = test_letters(store)?;

    let mut checks = Vec::new();
    let mut check = |name: &str, passed: bool, detail: String| checks.push(Check { name: name.into(), passed, detail });

    let (mut student, mut teacher, mut prev) = ([Counts::default(); 2], [Counts::default(); 2], [Counts::default(); 2]);
    let mut categories: BTreeMap<String, [Counts; 3]> = BTreeMap::new();
    let (mut missing_student, mut with_teacher, mut lines) = (0, 0, 0);
    let mut by_letter = Vec::new();
    for TestLetter { id: letter, version, reference, categories: cats } in &letters {
        lines += reference.pages.iter().map(|p| p.lines.len()).sum::<usize>();
        let refs: Vec<String> = reference.pages.iter().map(page_text).collect();
        let s = latest_transcript(store, letter, *version, "student", Some(model_id))?;
        let t = latest_transcript(store, letter, *version, "teacher", None)?;
        let p = match &previous {
            Some(pm) => latest_transcript(store, letter, *version, "student", Some(pm))?,
            None => None,
        };
        let Some(s) = s else {
            missing_student += 1;
            continue;
        };
        // When the baseline is required, compare only letters the teacher also transcribed.
        if cfg.require_teacher_baseline && t.is_none() {
            continue;
        }
        with_teacher += usize::from(t.is_some());
        let score_all = |hyp: &Transcript, mode: Mode| -> Counts {
            let mut c = Counts::default();
            for (i, r) in refs.iter().enumerate() {
                let h = hyp.pages.get(i).map(page_text).unwrap_or_default();
                c.add(metrics::score(r, &h, mode));
            }
            c
        };
        let s_strict = score_all(&s, Mode::Strict);
        student[0].add(s_strict);
        student[1].add(score_all(&s, Mode::Normalized));
        let t_strict = t.as_ref().map(|t| score_all(t, Mode::Strict));
        if let Some(t) = &t {
            teacher[0].add(t_strict.unwrap_or_default());
            teacher[1].add(score_all(t, Mode::Normalized));
        }
        let p_strict = p.as_ref().map(|p| score_all(p, Mode::Strict));
        if let Some(p) = &p {
            prev[0].add(p_strict.unwrap_or_default());
            prev[1].add(score_all(p, Mode::Normalized));
        }
        by_letter.push((letter.clone(), Some(s_strict.cer()), t_strict.map(|c| c.cer())));
        for (k, v) in cats {
            let e = categories.entry(format!("{k}:{v}")).or_default();
            e[0].add(s_strict);
            if let Some(c) = t_strict {
                e[1].add(c);
            }
            if let Some(c) = p_strict {
                e[2].add(c);
            }
        }
    }

    let n_teacher = letters.iter().filter(|l| latest_transcript(store, &l.id, l.version, "teacher", None).ok().flatten().is_some()).count();
    check("integrity", integrity.is_ok(), integrity.as_ref().err().map(|e| e.to_string()).unwrap_or_else(|| "all files match their checksums".into()));
    check(
        "real data",
        !synthetic,
        if synthetic { "trained on synthetic data: pipeline test only, never promotable".into() } else { "trained on a Scribe dataset snapshot".into() },
    );
    check("test letters", letters.len() >= cfg.min_test_letters, format!("{} verified test letters (minimum {})", letters.len(), cfg.min_test_letters));
    check("test lines", lines >= cfg.min_test_lines, format!("{lines} reference lines (minimum {})", cfg.min_test_lines));
    check(
        "local transcriptions",
        missing_student == 0 && !letters.is_empty(),
        format!("{missing_student} test letter(s) not yet transcribed by this model"),
    );
    if cfg.require_teacher_baseline {
        check("Gemini baseline", n_teacher == letters.len() && !letters.is_empty(), format!("{n_teacher} of {} test letters have a Gemini transcript", letters.len()));
    }
    let s_rates = rates(student[0]);
    match s_rates {
        Some(r) => {
            check("CER target", r.cer <= cfg.max_cer, format!("strict CER {:.4} (target ≤ {:.4})", r.cer, cfg.max_cer));
            check("WER target", r.wer <= cfg.max_wer, format!("strict WER {:.4} (target ≤ {:.4})", r.wer, cfg.max_wer));
            if let Some(t) = rates(teacher[0]) {
                check(
                    "versus Gemini",
                    r.cer <= t.cer + cfg.teacher_margin,
                    format!("student CER {:.4} vs Gemini {:.4} on the same {} letters (margin {:.4})", r.cer, t.cer, r.n, cfg.teacher_margin),
                );
            } else if cfg.require_teacher_baseline {
                check("versus Gemini", false, "no comparable Gemini output".into());
            }
        }
        None => check("CER target", false, "no comparable test letters".into()),
    }
    let mut by_category = BTreeMap::new();
    for (k, [s, t, p]) in &categories {
        if let (Some(sr), Some(pr)) = (rates(*s), rates(*p)) {
            let worse = sr.cer - pr.cer;
            check(&format!("category {k}"), worse <= cfg.max_category_regression, format!("CER {:.4} vs active model {:.4}", sr.cer, pr.cer));
        }
        by_category.insert(k.clone(), SideBySide { student: rates(*s), teacher: rates(*t), previous: rates(*p) });
    }
    let passed = checks.iter().all(|c| c.passed);
    let report = GraduationReport {
        model_id: model_id.into(),
        previous_model: previous,
        normalization: metrics::NORMALIZATION.into(),
        config: cfg,
        test_letters: letters.len(),
        test_lines: lines,
        strict: SideBySide { student: rates(student[0]), teacher: rates(teacher[0]), previous: rates(prev[0]) },
        normalized: SideBySide { student: rates(student[1]), teacher: rates(teacher[1]), previous: rates(prev[1]) },
        teacher_coverage: (with_teacher, letters.len()),
        by_letter,
        by_category,
        synthetic_data: synthetic,
        checks,
        passed,
        created_at: store.now()?,
    };
    store.conn.execute(
        "INSERT INTO evaluations (model_id, passed, report, created_by) VALUES (?1, ?2, ?3, ?4)",
        params![model_id, passed, serde_json::to_string(&report)?, by],
    )?;
    Ok(report)
}

fn page_text(p: &crate::transcript::PageText) -> String {
    p.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}

pub fn latest_report(store: &Store, model_id: &str) -> Result<Option<GraduationReport>> {
    let r: Option<String> = store
        .conn
        .query_row("SELECT report FROM evaluations WHERE model_id = ?1 ORDER BY id DESC LIMIT 1", [model_id], |r| r.get(0))
        .optional()?;
    r.map(|s| Ok(serde_json::from_str(&s)?)).transpose()
}

fn event(store: &Store, model: Option<&str>, kind: &str, by: &str, note: Option<&str>) -> Result<()> {
    store.conn.execute("INSERT INTO model_events (model_id, event, by, note) VALUES (?1, ?2, ?3, ?4)", params![model, kind, by, note])?;
    Ok(())
}

/// Promotion: requires the latest graduation report to pass and a named approver.
pub fn approve_and_activate(store: &Store, model_id: &str, by: &str) -> Result<()> {
    if by.trim().is_empty() {
        return Err(request("the approving administrator is required"));
    }
    let report = latest_report(store, model_id)?.ok_or_else(|| request("run the graduation evaluation first"))?;
    if !report.passed {
        return Err(request("the latest graduation report did not pass; the model cannot be promoted"));
    }
    verify(store, model_id)?;
    let tx = store.conn.unchecked_transaction()?;
    tx.execute("UPDATE models SET status = 'approved' WHERE id = ?1", [model_id])?;
    event(store, Some(model_id), "approved", by, None)?;
    store.set_setting("models.active", model_id)?;
    event(store, Some(model_id), "activated", by, None)?;
    tx.commit()?;
    Ok(())
}

pub fn reject(store: &Store, model_id: &str, by: &str, note: &str) -> Result<()> {
    if active(store)?.as_deref() == Some(model_id) {
        return Err(request("roll back before rejecting the active model"));
    }
    let n = store.conn.execute("UPDATE models SET status = 'rejected' WHERE id = ?1", [model_id])?;
    if n == 0 {
        return Err(Error::NotFound(format!("model {model_id}")));
    }
    event(store, Some(model_id), "rejected", by, Some(note))
}

/// Re-activates the previously active approved model (or none, if there was none).
pub fn rollback(store: &Store, by: &str) -> Result<Option<String>> {
    let current = active(store)?.ok_or_else(|| request("no model is active"))?;
    let mut stmt = store.conn.prepare("SELECT model_id FROM model_events WHERE event IN ('activated', 'rolled_back') ORDER BY id DESC")?;
    let history: Vec<Option<String>> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let target = history
        .into_iter()
        .flatten()
        .find(|m| m != &current && store.conn.query_row("SELECT status FROM models WHERE id = ?1", [m], |r| r.get::<_, String>(0)).ok().as_deref() == Some("approved"));
    if let Some(t) = &target {
        verify(store, t)?;
    }
    let tx = store.conn.unchecked_transaction()?;
    store.set_setting("models.active", target.as_deref().unwrap_or(""))?;
    event(store, target.as_deref(), "rolled_back", by, Some(&format!("from {current}")))?;
    tx.commit()?;
    Ok(target)
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelSummary {
    pub id: String,
    pub status: String,
    pub active: bool,
    pub synthetic_data: bool,
    pub base: String,
    pub snapshot_sha256: String,
    pub registered_at: String,
    pub training: serde_json::Value,
    pub latest_report: Option<GraduationReport>,
}

pub fn list(store: &Store) -> Result<Vec<ModelSummary>> {
    let current = active(store)?;
    let mut stmt = store.conn.prepare("SELECT id, status, package, registered_at FROM models ORDER BY registered_at DESC")?;
    let rows: Vec<(String, String, String, String)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, status, pkg, at)| {
            let pkg: ModelPackage = serde_json::from_str(&pkg)?;
            Ok(ModelSummary {
                active: current.as_deref() == Some(id.as_str()),
                latest_report: latest_report(store, &id)?,
                id,
                status,
                synthetic_data: pkg.synthetic_data,
                base: pkg.base,
                snapshot_sha256: pkg.snapshot_sha256,
                registered_at: at,
                training: pkg.training,
            })
        })
        .collect()
}
