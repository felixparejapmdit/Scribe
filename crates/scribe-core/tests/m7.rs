//! Milestone 7 gate tests: offline Rust inference plumbing.
//!
//! Uses a tiny, randomly initialised TrOCR with the real architecture and file layout, so these
//! tests prove loading, integrity checks, preprocessing, the KV-cache decode loop, line cropping,
//! transcript storage, cancellation and the active-model rule. They say nothing about accuracy;
//! parity with the Python model is checked separately (training/parity.py) with real weights.

mod common;

use candle_core::{DType, Device};
use candle_nn::{VarBuilder, VarMap};
use candle_transformers::models::{trocr, vit};
use common::*;
use scribe_core::{infer, models, transcript};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

fn tiny_package(root: &Path, id: &str) -> PathBuf {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    let enc = json!({"hidden_size": 32, "num_hidden_layers": 1, "num_attention_heads": 2, "intermediate_size": 64, "hidden_act": "gelu",
        "layer_norm_eps": 1e-12, "image_size": 32, "patch_size": 16, "num_channels": 3, "qkv_bias": true});
    let dec = json!({"vocab_size": 12, "d_model": 32, "cross_attention_hidden_size": 32, "decoder_layers": 1, "decoder_attention_heads": 2,
        "decoder_ffn_dim": 64, "activation_function": "gelu", "max_position_embeddings": 64, "dropout": 0.0, "attention_dropout": 0.0,
        "activation_dropout": 0.0, "decoder_start_token_id": 2, "init_std": 0.02, "decoder_layerdrop": 0.0, "use_cache": true,
        "scale_embedding": false, "pad_token_id": 1, "bos_token_id": 0, "eos_token_id": 2, "decoder_vocab_size": null,
        "use_learned_position_embeddings": true, "tie_word_embeddings": true});
    let varmap = VarMap::new();
    let vb = VarBuilder::from_varmap(&varmap, DType::F32, &Device::Cpu);
    let ec: vit::Config = serde_json::from_value(enc.clone()).unwrap();
    let dc: trocr::TrOCRConfig = serde_json::from_value(dec.clone()).unwrap();
    trocr::TrOCRModel::new(&ec, &dc, vb).unwrap();
    varmap.save(dir.join("model.safetensors")).unwrap();
    fs::write(dir.join("config.json"), json!({"encoder": enc, "decoder": dec}).to_string()).unwrap();
    fs::write(dir.join("preprocessor_config.json"), json!({"size": {"height": 32, "width": 32}, "image_mean": [0.5, 0.5, 0.5], "image_std": [0.5, 0.5, 0.5]}).to_string()).unwrap();
    let vocab = json!({"<s>": 0, "<pad>": 1, "</s>": 2, "<unk>": 3, "M": 4, "a": 5, "h": 6, "l": 7, "Ġ": 8, "k": 9, "o": 10, "ng": 11});
    fs::write(dir.join("vocab.json"), vocab.to_string()).unwrap();
    let files: serde_json::Map<String, serde_json::Value> = ["config.json", "model.safetensors", "preprocessor_config.json", "vocab.json"]
        .iter()
        .map(|f| (f.to_string(), json!(scribe_core::ingest::sha256_file(&dir.join(f)).unwrap())))
        .collect();
    let pkg = json!({"format": "scribe-model/1", "id": id, "architecture": "trocr-vision-encoder-decoder", "base": "tiny-random",
        "base_revision": "none", "snapshot_sha256": "none", "synthetic_data": true, "runtime": {"max_new_tokens": 6}, "files": files});
    fs::write(dir.join("model.json"), pkg.to_string()).unwrap();
    dir
}

#[test]
fn decodes_byte_level_tokens() {
    let pkgs = tempfile::tempdir().unwrap();
    let dir = tiny_package(pkgs.path(), "tiny");
    let student = infer::Student::load(&dir, "tiny", 6).unwrap();
    assert_eq!(student.decode_tokens(&[0, 4, 5, 6, 5, 7, 8, 9, 10, 11, 2]), "Mahal kong");
}

#[test]
fn transcribes_letters_offline_with_integrity_and_active_model_rules() {
    let mut env = env();
    two_letter_pdf(&env.inbox.join("bundle.pdf"));
    import_all(&mut env);
    let letters: Vec<String> = lib(&env).letters.iter().map(|l| l.id.clone()).collect();
    let pkgs = tempfile::tempdir().unwrap();
    models::register(&env.store, &tiny_package(pkgs.path(), "tiny"), "Ana").unwrap();
    let mut student = infer::load_model(&env.store, "tiny").unwrap();
    let shared = Mutex::new(env.store);
    let no = AtomicBool::new(false);

    let err = infer::transcribe(&shared, &mut student, &letters, false, &|_, _, _| {}, &no).unwrap_err();
    assert!(err.to_string().contains("active"), "{err}");

    let report = infer::transcribe(&shared, &mut student, &letters, true, &|_, _, _| {}, &no).unwrap();
    assert_eq!(report.transcribed.len(), 2, "{report:?}");
    assert_eq!((report.pages, report.lines), (5, 60), "15 fixture lines per written page, none on the blank page");
    let store = shared.into_inner().unwrap();
    let t = transcript::history(&store, &letters[0]).unwrap().remove(0);
    assert_eq!((t.origin.as_str(), t.model_id.as_deref(), t.review_status.as_str()), ("student", Some("tiny"), "raw"));
    assert!(t.note.unwrap().contains("EXPERIMENTAL"));
    assert_eq!(t.transcript.pages.iter().map(|p| p.lines.len()).collect::<Vec<_>>(), [15, 15, 0]);
    let runs: i64 = rusqlite::Connection::open(store.root().join("db/scribe.sqlite"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM inference_runs WHERE experimental = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(runs, 1);

    // Cancellation before the first letter transcribes nothing.
    let shared = Mutex::new(store);
    let cancelled = infer::transcribe(&shared, &mut student, &letters, true, &|_, _, _| {}, &AtomicBool::new(true)).unwrap();
    assert_eq!((cancelled.transcribed.len(), cancelled.cancelled), (0, 2));
    let store = shared.into_inner().unwrap();

    // A modified weight file is refused before loading.
    let weights = store.root().join("models/tiny/model.safetensors");
    let mut perms = fs::metadata(&weights).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&weights, perms).unwrap();
    let mut bytes = fs::read(&weights).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    fs::write(&weights, bytes).unwrap();
    assert!(infer::load_model(&store, "tiny").is_err());
}
