#![cfg(feature = "studio")] // Studio-only tools (directive Amendment 1, M12)
//! Milestone 8 gate tests: corrections become training candidates only after human review,
//! retraining is a separate logged process, and its output only ever becomes a *candidate*.

mod common;

use common::*;
use scribe_core::dataset::{self, LetterMeta};
use scribe_core::training::{self, TrainOptions};
use scribe_core::transcript::{self, Line};
use scribe_core::{edit, lines, models, Store};
use std::fs;
use std::path::{Path, PathBuf};

fn db(store: &Store) -> rusqlite::Connection {
    rusqlite::Connection::open(store.root().join("db/scribe.sqlite")).unwrap()
}

/// Two approved letters with training permission, saved line layouts and a student draft each.
fn prepared() -> (Env, Vec<(String, Vec<String>)>) {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<(String, Vec<String>)> = lib(&env).letters.iter().map(|l| (l.id.clone(), page_ids(l))).collect();
    for (i, (id, pages)) in letters.iter().enumerate() {
        edit::set_approval(&mut env.store, id, true).unwrap();
        dataset::set_meta(&env.store, id, &LetterMeta { training_allowed: true, ..Default::default() }, "Ana").unwrap();
        db(&env.store).execute("INSERT INTO splits (group_key, split) VALUES (?1, ?2)", [format!("letter:{id}"), (if i == 0 { "train" } else { "val" }).to_string()]).unwrap();
        let mut draft = scribe_core::transcript::Transcript { pages: vec![] };
        for p in pages {
            let bands = lines::layout(&env.store, id, p).unwrap().bands;
            lines::save_layout(&env.store, id, p, &bands, "Ana").unwrap();
            draft.pages.push(transcript::PageText { page_id: p.clone(), lines: bands.iter().map(|_| Line { text: "machine guess".into(), uncertain: vec![] }).collect() });
        }
        let version: i64 = db(&env.store).query_row("SELECT current_version FROM letters WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        db(&env.store)
            .execute(
                "INSERT INTO transcripts (letter_id, letter_version, origin, model_id, body, review_status) VALUES (?1, ?2, 'student', 'm0', ?3, 'raw')",
                rusqlite::params![id, version, serde_json::to_string(&draft).unwrap()],
            )
            .unwrap();
    }
    (env, letters)
}

#[test]
fn corrected_student_output_becomes_training_data_only_after_review() {
    let (env, letters) = prepared();
    let before = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(before.samples.values().sum::<usize>(), 0, "raw model output is never a training target");

    let (a, _) = &letters[0];
    let draft = transcript::history(&env.store, a).unwrap().remove(0);
    let mut fixed = draft.transcript.clone();
    // Fixture pages 1 and 2 are pixel-identical, so their texts must differ (same image + same text = duplicate).
    for (n, p) in fixed.pages.iter_mut().enumerate() {
        for (i, l) in p.lines.iter_mut().enumerate() {
            l.text = format!("Pahina {} linya {}", n + 1, i + 1);
        }
    }
    transcript::review(&env.store, draft.id, &fixed, "corrected", "Ana", None).unwrap();
    let after = dataset::create_snapshot(&env.store, "Ana").unwrap();
    assert_eq!(after.samples["train"], 30, "both written pages of the corrected letter");
    let rows = fs::read_to_string(PathBuf::from(&after.dir).join("train.jsonl")).unwrap();
    assert!(rows.lines().all(|r| r.contains("\"review\":\"corrected\"") && !r.contains("machine guess")));
    assert_eq!(after.samples["val"], 0, "the second letter is still unreviewed");
}

fn system_python() -> Option<PathBuf> {
    let out = std::process::Command::new("python").args(["-c", "import sys; print(sys.executable)"]).output().ok()?;
    out.status.success().then(|| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
}

/// A stand-in train.py (standard library only) that writes what the real one writes.
const FAKE_TRAIN: &str = r#"
import argparse, hashlib, json, pathlib
ap = argparse.ArgumentParser(); ap.add_argument("--snapshot"); ap.add_argument("--out")
args, _ = ap.parse_known_args()
best = pathlib.Path(args.out) / "best"; best.mkdir(parents=True)
for name, body in {"config.json": "{}", "model.safetensors": "weights", "preprocessor_config.json": "{}", "vocab.json": "{}"}.items():
    (best / name).write_text(body)
sha = hashlib.sha256((best / "model.safetensors").read_bytes()).hexdigest()
manifest = json.loads((pathlib.Path(args.snapshot) / "manifest.json").read_text(encoding="utf-8"))
run = {"status": "completed", "base": "microsoft/trocr-base-handwritten", "base_revision": "x",
       "snapshot_sha256": manifest["summary"]["manifest_sha256"], "synthetic_data": False, "best_weights_sha256": sha, "best_val_cer_strict": 0.5}
(pathlib.Path(args.out) / "run.json").write_text(json.dumps(run))
print("fake training done")
"#;

#[test]
fn retraining_runs_separately_and_only_produces_candidates() {
    let Some(python) = system_python() else {
        eprintln!("skipped: no system python to stand in for the training environment");
        return;
    };
    let (env, letters) = prepared();
    for (id, _) in &letters {
        let draft = transcript::history(&env.store, id).unwrap().remove(0);
        let mut fixed = draft.transcript.clone();
        fixed.pages.iter_mut().flat_map(|p| p.lines.iter_mut()).for_each(|l| l.text = "Mahal kong Ina".into());
        transcript::review(&env.store, draft.id, &fixed, "corrected", "Ana", None).unwrap();
    }
    let snap = dataset::create_snapshot(&env.store, "Ana").unwrap();

    let scripts = tempfile::tempdir().unwrap();
    fs::write(scripts.path().join("train.py"), FAKE_TRAIN).unwrap();
    let real_export = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../training/export_model.py");
    fs::copy(real_export, scripts.path().join("export_model.py")).unwrap();
    std::env::set_var("SCRIBE_TRAINING_DIR", scripts.path());
    std::env::set_var("SCRIBE_PYTHON", &python);

    assert!(training::start(&env.store, snap.version, &TrainOptions::default(), "").is_err(), "who started it is recorded");
    let (run, mut child) = training::start(&env.store, snap.version, &TrainOptions { max_steps: 1, ..Default::default() }, "Ana").unwrap();
    assert!(training::start(&env.store, snap.version, &TrainOptions::default(), "Ana").is_err(), "one GPU job at a time");
    let code = child.wait().unwrap().code();
    training::finish(&env.store, run, code, false).unwrap();
    let listed = training::list(&env.store).unwrap();
    assert_eq!(listed[0].status, "completed", "{}", listed[0].log_tail);
    assert!(listed[0].log_tail.contains("fake training done"));

    let model = training::export_and_register(&env.store, run, "Ana").unwrap();
    assert!(training::export_and_register(&env.store, run, "Ana").is_err(), "registered once");
    let m = models::list(&env.store).unwrap().into_iter().find(|m| m.id == model).unwrap();
    assert_eq!((m.status.as_str(), m.active), ("candidate", false));
    assert_eq!(models::active(&env.store).unwrap(), None, "training never activates a model");

    // A run left "running" by a crash is recorded as interrupted on the next start.
    db(&env.store).execute("INSERT INTO training_runs (snapshot_version, out_dir, log_path, options, status, started_by) VALUES (?1, '', '', '{}', 'running', 'Ana')", [snap.version]).unwrap();
    assert_eq!(training::recover(&env.store).unwrap(), 1);
}
