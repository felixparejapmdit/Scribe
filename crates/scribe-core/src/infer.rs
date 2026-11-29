//! Offline transcription with the student model (TrOCR) using candle, a pure-Rust runtime.
//!
//! Why candle rather than ONNX Runtime (docs/RUST_INFERENCE.md): the fine-tuned `model.safetensors`
//! written by training/train.py loads directly, so there is no export step, no second copy of the
//! weights and no native runtime DLL; candle ships a TrOCR implementation with a KV cache.
//! Python parity is verified by training/parity.py before a model can graduate.

use crate::error::{request, Error, Result};
use crate::lines::{self, crop_band};
use crate::models;
use crate::store::Store;
use crate::transcript::{self, Line, NewTranscript, PageText, Transcript};
use candle_core::{DType, Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::{trocr, vit};
use image::{imageops::FilterType, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

impl From<candle_core::Error> for Error {
    fn from(e: candle_core::Error) -> Self {
        Error::Request(format!("model runtime: {e}"))
    }
}

#[derive(Deserialize)]
struct VisionEncoderDecoderConfig {
    encoder: vit::Config,
    decoder: trocr::TrOCRConfig,
}

/// GPT-2 / RoBERTa byte-level BPE: every byte is represented by a printable character.
fn byte_decoder() -> HashMap<char, u8> {
    let mut bytes: Vec<u32> = (b'!' as u32..=b'~' as u32).chain(0xA1..=0xAC).chain(0xAE..=0xFF).collect();
    let mut chars = bytes.clone();
    let mut n = 0;
    for b in 0..256u32 {
        if !bytes.contains(&b) {
            bytes.push(b);
            chars.push(256 + n);
            n += 1;
        }
    }
    bytes.into_iter().zip(chars).map(|(b, c)| (char::from_u32(c).expect("valid char"), b as u8)).collect()
}

fn read_json(path: &Path) -> Result<serde_json::Value> {
    Ok(serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| request(format!("{}: {e}", path.display())))?)?)
}

pub struct Student {
    pub id: String,
    model: trocr::TrOCRModel,
    start: u32,
    eos: u32,
    max_tokens: usize,
    size: u32,
    mean: [f32; 3],
    std: [f32; 3],
    vocab: Vec<String>,
    special: HashSet<u32>,
    bytes: HashMap<char, u8>,
    device: Device,
}

impl Student {
    /// Loads a model directory: config.json, model.safetensors, preprocessor_config.json and
    /// tokenizer vocabulary (vocab.json or tokenizer.json), as written by Hugging Face save_pretrained.
    pub fn load(dir: &Path, id: &str, max_tokens: usize) -> Result<Student> {
        let cfg: VisionEncoderDecoderConfig = serde_json::from_value(read_json(&dir.join("config.json"))?)?;
        let gen = read_json(&dir.join("generation_config.json")).unwrap_or(serde_json::Value::Null);
        // transformers < 5: preprocessor_config.json; 5.x: processor_config.json { "image_processor": {...} }.
        let pre = read_json(&dir.join("preprocessor_config.json"))
            .or_else(|_| read_json(&dir.join("processor_config.json")).map(|v| v["image_processor"].clone()))
            .unwrap_or(serde_json::Value::Null);
        let size = pre["size"]["height"].as_u64().or_else(|| pre["size"].as_u64()).unwrap_or(cfg.encoder.image_size as u64) as u32;
        let triple = |v: &serde_json::Value| -> [f32; 3] {
            let a: Vec<f32> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
            if a.len() == 3 { [a[0], a[1], a[2]] } else { [0.5; 3] }
        };

        let (map, special): (HashMap<String, u32>, HashSet<u32>) = if dir.join("vocab.json").exists() {
            let m: HashMap<String, u32> = serde_json::from_value(read_json(&dir.join("vocab.json"))?)?;
            let special = ["<s>", "<pad>", "</s>", "<unk>", "<mask>"].iter().filter_map(|t| m.get(*t).copied()).collect();
            (m, special)
        } else {
            let t = read_json(&dir.join("tokenizer.json"))?;
            let m: HashMap<String, u32> = serde_json::from_value(t["model"]["vocab"].clone())?;
            let special = t["added_tokens"].as_array().into_iter().flatten().filter_map(|a| a["id"].as_u64()).map(|i| i as u32).collect();
            (m, special)
        };
        let mut vocab = vec![String::new(); map.values().max().map_or(0, |m| *m as usize + 1)];
        for (tok, id) in map {
            vocab[id as usize] = tok;
        }

        let device = Device::Cpu;
        let weights = dir.join("model.safetensors");
        // SAFETY: the file is memory-mapped read-only and was integrity-checked by models::verify.
        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[weights], DType::F32, &device)? };
        let model = trocr::TrOCRModel::new(&cfg.encoder, &cfg.decoder, vb)?;
        Ok(Student {
            id: id.into(),
            model,
            start: gen["decoder_start_token_id"].as_u64().map(|v| v as u32).unwrap_or(cfg.decoder.decoder_start_token_id),
            eos: gen["eos_token_id"].as_u64().map(|v| v as u32).unwrap_or(cfg.decoder.eos_token_id),
            max_tokens,
            size,
            mean: triple(&pre["image_mean"]),
            std: triple(&pre["image_std"]),
            vocab,
            special,
            bytes: byte_decoder(),
            device,
        })
    }

    fn preprocess(&self, img: &RgbImage) -> Result<Tensor> {
        let s = self.size;
        let resized = image::imageops::resize(img, s, s, FilterType::Triangle);
        let n = (s * s) as usize;
        let mut data = vec![0f32; 3 * n];
        for (i, p) in resized.pixels().enumerate() {
            for c in 0..3 {
                data[c * n + i] = (p[c] as f32 / 255.0 - self.mean[c]) / self.std[c];
            }
        }
        Ok(Tensor::from_vec(data, (1, 3, s as usize, s as usize), &self.device)?)
    }

    pub fn decode_tokens(&self, ids: &[u32]) -> String {
        let bytes: Vec<u8> = ids
            .iter()
            .filter(|id| !self.special.contains(id))
            .filter_map(|id| self.vocab.get(*id as usize))
            .flat_map(|t| t.chars())
            .filter_map(|c| self.bytes.get(&c).copied())
            .collect();
        String::from_utf8_lossy(&bytes).trim().to_owned()
    }

    /// Greedy decoding of one text-line image.
    pub fn recognize(&mut self, line: &RgbImage) -> Result<String> {
        let x = self.preprocess(line)?;
        let encoded = self.model.encoder().forward(&x)?;
        let mut ids = vec![self.start];
        for step in 0..self.max_tokens {
            let from = if step == 0 { 0 } else { ids.len() - 1 };
            let input = Tensor::new(&ids[from..], &self.device)?.unsqueeze(0)?;
            let logits = self.model.decode(&input, &encoded, from)?.squeeze(0)?;
            let next = logits.i(logits.dim(0)? - 1)?.argmax(0)?.to_scalar::<u32>()?;
            if next == self.eos {
                break;
            }
            ids.push(next);
        }
        self.model.reset_kv_cache();
        Ok(self.decode_tokens(&ids[1..]))
    }
}

/// Loads a registered model, or the built-in one, after re-verifying its files.
pub fn load_model(store: &Store, model_id: &str) -> Result<Student> {
    let (dir, pkg) = models::verify(store, model_id)?;
    let max_tokens = pkg.runtime["max_new_tokens"].as_u64().unwrap_or(128) as usize;
    Student::load(&dir, model_id, max_tokens)
}

struct PageJob {
    page_id: String,
    crops: Vec<RgbImage>,
    layout: String,
}

fn prepare(store: &Store, letter: &str) -> Result<(i64, Vec<PageJob>)> {
    let version: i64 = store.conn.query_row("SELECT current_version FROM letters WHERE id = ?1 AND status = 'active'", [letter], |r| r.get(0))?;
    let refs: String = store
        .conn
        .query_row("SELECT pages FROM letter_versions WHERE letter_id = ?1 AND version = ?2", rusqlite::params![letter, version], |r| r.get(0))?;
    let refs: Vec<crate::edit::PageRef> = serde_json::from_str(&refs)?;
    let mut pages = Vec::new();
    for p in refs {
        let (_, _, img) = lines::page_in_letter(store, letter, &p.page_id)?;
        let (bands, layout) = match lines::saved_layout(store, letter, version, &p.page_id)? {
            Some(l) => (l.bands, "reviewer"),
            None => (lines::detect(&img), "automatic"),
        };
        pages.push(PageJob { page_id: p.page_id, crops: bands.iter().map(|b| crop_band(&img, *b)).collect(), layout: layout.into() });
    }
    Ok((version, pages))
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct InferenceReport {
    pub model_id: String,
    pub experimental: bool,
    pub transcribed: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: usize,
    pub pages: usize,
    pub lines: usize,
    pub seconds: f64,
}

/// Transcribes letters locally. Only the active model may be used unless `experimental` is set,
/// in which case the transcripts are clearly marked as coming from an unapproved model.
pub fn transcribe(
    store: &Mutex<Store>,
    student: &mut Student,
    letters: &[String],
    experimental: bool,
    progress: &dyn Fn(usize, usize, &str),
    cancel: &AtomicBool,
) -> Result<InferenceReport> {
    let lock = || store.lock().map_err(|_| Error::Integrity("storage lock poisoned".into()));
    {
        let s = lock()?;
        let active = models::active(&s)?;
        if !experimental && active.as_deref() != Some(student.id.as_str()) {
            return Err(request("only the active, approved model transcribes by default; choose experimental mode to try a candidate"));
        }
    }
    let started = Instant::now();
    let mut report = InferenceReport { model_id: student.id.clone(), experimental, ..Default::default() };
    for (i, letter) in letters.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            report.cancelled = letters.len() - i;
            break;
        }
        progress(i, letters.len(), letter);
        let job = {
            let s = lock()?;
            prepare(&s, letter)
        };
        let (version, pages) = match job {
            Ok(j) => j,
            Err(e) => {
                report.failed.push((letter.clone(), e.to_string()));
                continue;
            }
        };
        let mut out = Vec::new();
        let mut layouts = Vec::new();
        let mut failed = None;
        for page in pages {
            let mut lines_out = Vec::new();
            for crop in &page.crops {
                if cancel.load(Ordering::SeqCst) {
                    failed = Some("cancelled".to_string());
                    break;
                }
                match student.recognize(crop) {
                    Ok(text) => lines_out.push(Line { text, uncertain: vec![] }),
                    Err(e) => {
                        failed = Some(e.to_string());
                        break;
                    }
                }
            }
            if failed.is_some() {
                break;
            }
            report.lines += lines_out.len();
            report.pages += 1;
            layouts.push(page.layout);
            out.push(PageText { page_id: page.page_id, lines: lines_out });
        }
        if let Some(reason) = failed {
            report.failed.push((letter.clone(), reason));
            continue;
        }
        let note = format!(
            "{}line layout: {}",
            if experimental { "EXPERIMENTAL model, not approved for production; " } else { "" },
            layouts.join(", ")
        );
        let s = lock()?;
        transcript::insert(
            &s.conn,
            &NewTranscript {
                letter_id: letter,
                letter_version: version,
                origin: "student",
                teacher_run_id: None,
                model_id: Some(&student.id),
                parent_id: None,
                transcript: &Transcript { pages: out },
                review_status: "raw",
                reviewer: None,
                note: Some(&note),
            },
        )?;
        report.transcribed.push(letter.clone());
    }
    report.seconds = started.elapsed().as_secs_f64();
    progress(letters.len(), letters.len(), "");
    let s = lock()?;
    s.conn.execute(
        "INSERT INTO inference_runs (model_id, letters, pages, lines, seconds, device, experimental) VALUES (?1, ?2, ?3, ?4, ?5, 'cpu', ?6)",
        rusqlite::params![report.model_id, report.transcribed.len() as i64, report.pages as i64, report.lines as i64, report.seconds, experimental],
    )?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_level_decoding_restores_utf8() {
        let d = byte_decoder();
        assert_eq!(d.len(), 256);
        // "ñ" is bytes C3 B1, which byte-level BPE writes as "Ã±"; a space is "Ġ".
        let bytes: Vec<u8> = "MahalĠkongĠNiÃ±o".chars().map(|c| d[&c]).collect();
        assert_eq!(String::from_utf8(bytes).unwrap(), "Mahal kong Niño");
    }
}
