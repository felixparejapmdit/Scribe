//! Shared synthetic fixtures for integration tests. No real letters.
#![allow(dead_code)]

use scribe_core::ingest::{self, ScanStatus};
use scribe_core::library::{library, LetterView, Library};
use scribe_core::Store;
use std::fs;
use std::path::{Path, PathBuf};

/// A synthetic letter page: paper fill plus optional "handwriting" strokes.
pub struct Page {
    pub w: f32,
    pub h: f32,
    pub paper: [f32; 3],
    pub ink: Option<[f32; 3]>,
}

pub const CREAM: [f32; 3] = [0.94, 0.92, 0.86];
pub const BLUE_PAPER: [f32; 3] = [0.78, 0.86, 0.94];
pub const DARK_INK: [f32; 3] = [0.08, 0.08, 0.25];

pub fn a4(paper: [f32; 3], ink: Option<[f32; 3]>) -> Page {
    Page { w: 595.0, h: 842.0, paper, ink }
}

/// Minimal valid PDF with a correct xref table.
pub fn write_pdf(path: &Path, pages: &[Page]) {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: String| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).into_bytes());
    };
    obj(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    obj(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    for (i, p) in pages.iter().enumerate() {
        obj(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents {} 0 R /Resources << >> >>",
                p.w,
                p.h,
                4 + 2 * i
            ),
        );
        let [r, g, b] = p.paper;
        let mut content = format!("{r} {g} {b} rg 0 0 {} {} re f\n", p.w, p.h);
        if let Some([r, g, b]) = p.ink {
            content += &format!("{r} {g} {b} rg\n");
            for line in 0..15 {
                content += &format!("60 {} {} 3 re f\n", p.h - 100.0 - line as f32 * 30.0, p.w - 120.0);
            }
        }
        obj(&mut out, format!("<< /Length {} >>\nstream\n{content}endstream", content.len()));
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).into_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).into_bytes());
    fs::write(path, out).unwrap();
}

/// Two letters separated by a blank page: [ink, ink, blank] on cream, then [ink, ink] on blue.
pub fn two_letter_pdf(path: &Path) {
    write_pdf(
        path,
        &[
            a4(CREAM, Some(DARK_INK)),
            a4(CREAM, Some(DARK_INK)),
            a4(CREAM, None),
            a4(BLUE_PAPER, Some(DARK_INK)),
            a4(BLUE_PAPER, Some(DARK_INK)),
        ],
    );
}

pub struct Env {
    pub _dir: tempfile::TempDir,
    pub inbox: PathBuf,
    pub store: Store,
}

pub fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("inbox");
    fs::create_dir(&inbox).unwrap();
    let store = Store::open(dir.path().join("data")).unwrap();
    Env { _dir: dir, inbox, store }
}

pub fn import_all(env: &mut Env) -> ingest::ImportReport {
    let preview = ingest::scan_folder(&env.store, &env.inbox).unwrap();
    let files: Vec<PathBuf> =
        preview.files.iter().filter(|f| f.status == ScanStatus::New).map(|f| PathBuf::from(&f.path)).collect();
    ingest::import_files(&mut env.store, &env.inbox, &files).unwrap()
}

pub fn lib(env: &Env) -> Library {
    library(&env.store).unwrap()
}

/// Gives the letter a writer group whose deterministic split is `want` ("train" lets tests send it
/// to the cloud teacher: future test letters are held back from AI drafts).
#[cfg(feature = "studio")]
pub fn writer_with_split(env: &Env, letter: &str, want: &str) {
    use scribe_core::dataset;
    for i in 0..1000 {
        let m = dataset::LetterMeta { writer_group: Some(format!("writer {i}")), ..Default::default() };
        dataset::set_meta(&env.store, letter, &m, "tester").unwrap();
        if dataset::planned_split(&env.store, letter).unwrap() == want {
            return;
        }
    }
    panic!("no writer group with split {want}");
}

pub fn page_ids(l: &LetterView) -> Vec<String> {
    l.pages.iter().map(|p| p.page_id.clone()).collect()
}


/// A request received by the mock Gemini server.
#[derive(Debug, Clone)]
pub struct Captured {
    pub head: String,
    pub body: String,
}

/// Local stand-in for the Gemini endpoint: answers each request with the next scripted
/// (status, body) pair. Returns the base URL and the captured requests.
pub fn mock_gemini(script: Vec<(u16, String)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Captured>>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for (status, reply) in script {
            let Ok((stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let len = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                .unwrap_or(0);
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            log.lock().unwrap().push(Captured { head, body: String::from_utf8(body).unwrap() });
            let mut out = stream;
            let _ = write!(
                out,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (url, seen)
}

/// A generateContent response whose text part is `transcription` (already JSON).
pub fn gemini_reply(transcription: &serde_json::Value) -> String {
    serde_json::json!({
        "candidates": [{ "content": { "role": "model", "parts": [{ "text": transcription.to_string() }] }, "finishReason": "STOP" }],
        "usageMetadata": { "promptTokenCount": 1234, "candidatesTokenCount": 56, "totalTokenCount": 1290 }
    })
    .to_string()
}

/// A tiny, randomly initialised TrOCR with the real architecture and file layout (plumbing tests only).
pub fn tiny_package(root: &Path, id: &str) -> PathBuf {
    use candle_core::{DType, Device};
    use candle_nn::{VarBuilder, VarMap};
    use candle_transformers::models::vit;
    use scribe_core::trocr; // the corrected TrOCR, so the tiny model has every tensor the real one has
    use serde_json::json;
    use std::fs;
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

