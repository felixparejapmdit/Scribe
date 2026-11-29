//! Milestone 12 gate tests (directive Amendment 1): the Phase 5 production build is separate from Studio.
//! Until Phase 5 the production build adds the `gemini` feature (owner clarification, 2026-11-30, Option B);
//! `--no-default-features` alone is the final offline configuration these tests check.
//!
//! 1. The production dependency graph has no HTTP, TLS or credential-store crate, so the binary
//!    cannot contain network or key-handling code.
//! 2. The production workflow runs offline with the embedded model: import, segmentation review,
//!    local transcription, human correction, export, backup and restore.
//!
//! `cargo test --workspace --no-default-features` runs this against the production build itself.

mod common;

use common::*;
use scribe_core::transcript::{self, Line};
use scribe_core::{backup, edit, export, infer, lines, models, Store};
use std::fs;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

/// Crates that would put network, TLS or credential code into the binary.
const FORBIDDEN: [&str; 8] = ["ureq", "reqwest", "hyper", "rustls", "native-tls", "keyring", "tauri-plugin-http", "tauri-plugin-shell"];

fn normal_deps(package: &str, production: bool) -> Vec<String> {
    let mut args = vec!["tree", "--offline", "--package", package, "--edges", "normal", "--prefix", "none", "--format", "{p}"];
    if production {
        args.push("--no-default-features");
    }
    let out = Command::new(env!("CARGO")).args(&args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("cargo tree runs");
    assert!(out.status.success(), "cargo tree failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| l.split_whitespace().next()).map(str::to_owned).collect()
}

#[test]
fn production_build_has_no_network_or_credential_code() {
    for package in ["scribe-core", "scribe-app"] {
        let deps = normal_deps(package, true);
        assert!(deps.iter().any(|d| d == "candle-core"), "{package}: local inference is still there");
        for f in FORBIDDEN {
            assert!(!deps.iter().any(|d| d == f), "the {package} production build depends on {f}");
        }
    }
    // The check does see these crates: the Studio build has them.
    let studio = normal_deps("scribe-core", false);
    assert!(studio.iter().any(|d| d == "ureq") && studio.iter().any(|d| d == "keyring"), "{studio:?}");
}

#[test]
fn production_workflow_runs_offline_with_the_embedded_model() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<(String, Vec<String>)> = lib(&env).letters.iter().map(|l| (l.id.clone(), page_ids(l))).collect();
    for (id, pages) in &letters {
        edit::set_approval(&mut env.store, id, true).unwrap();
        for p in pages {
            let bands = lines::layout(&env.store, id, p).unwrap().bands;
            lines::save_layout(&env.store, id, p, &bands, "Ana").unwrap();
        }
    }
    let ids: Vec<String> = letters.into_iter().map(|l| l.0).collect();

    // The embedded model (a tiny random-weight stand-in with the built-in ID).
    let pkgs = tempfile::tempdir().unwrap();
    std::env::set_var("SCRIBE_BUILTIN_MODEL_DIR", tiny_package(pkgs.path(), models::BUILTIN_ID));
    let mut student = infer::load_model(&env.store, models::BUILTIN_ID).unwrap();
    #[cfg(not(feature = "studio"))]
    {
        let err = infer::load_model(&env.store, "any-other-model").err().expect("only the embedded model loads");
        assert!(err.to_string().contains("embedded"), "{err}");
    }
    let shared = Mutex::new(env.store);
    let report = infer::transcribe(&shared, &mut student, &ids, true, &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
    env.store = shared.into_inner().unwrap();
    assert_eq!((report.transcribed.len(), report.lines), (2, 60), "{report:?}");

    // A reviewer corrects the draft; the correction is what gets exported, backed up and restored.
    let draft = transcript::history(&env.store, &ids[0]).unwrap().remove(0);
    let mut fixed = draft.transcript.clone();
    fixed.pages[0].lines[0] = Line { text: "Mahal kong Ina,".into(), uncertain: vec![] };
    transcript::review(&env.store, draft.id, &fixed, "corrected", "Ana", None).unwrap();
    let out = tempfile::tempdir().unwrap();
    for ext in ["txt", "json", "docx", "pdf"] {
        export::export_letter(&env.store, &ids[0], &out.path().join(format!("letter.{ext}"))).unwrap();
    }
    assert!(fs::read_to_string(out.path().join("letter.txt")).unwrap().contains("Mahal kong Ina,"));
    let bdir = tempfile::tempdir().unwrap();
    let b = backup::create(&env.store, bdir.path(), "Ana").unwrap();
    let rdir = tempfile::tempdir().unwrap();
    let restored: Store = backup::restore(std::path::Path::new(&b.dir), &rdir.path().join("lib")).unwrap();
    let last = transcript::history(&restored, &ids[0]).unwrap().pop().unwrap();
    assert_eq!(last.transcript.pages[0].lines[0].text, "Mahal kong Ina,");
    std::env::remove_var("SCRIBE_BUILTIN_MODEL_DIR");
}
