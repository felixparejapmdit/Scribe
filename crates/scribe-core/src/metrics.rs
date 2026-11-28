//! Transcription metrics with a versioned, explicit normalization (`scribe-norm-1`).
//! The Python twin is `training/scribe_train/metrics.py`; both are tested against
//! `tests/fixtures/metrics_cases.json`, so training and graduation score identically.
//!
//! strict:     Unicode NFC, whitespace runs collapsed to one space, trimmed.
//! normalized: strict, lowercased, every character in PUNCTUATION replaced by a space,
//!             whitespace collapsed again. Diacritics (ñ, g̃, á …) are always kept.
//! CER = character edits / reference characters (code points); WER likewise over words.
//! Corpus figures are micro-averages: total edits / total reference length.

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub const NORMALIZATION: &str = "scribe-norm-1";
pub const PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~¡¿«»‘’‚‛“”„‟‹›–—―…·•";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Strict,
    Normalized,
}

pub fn prepare(text: &str, mode: Mode) -> String {
    let nfc: String = text.nfc().collect();
    let collapse = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    match mode {
        Mode::Strict => collapse(&nfc),
        Mode::Normalized => {
            let lowered: String = nfc.to_lowercase().chars().map(|c| if PUNCTUATION.contains(c) { ' ' } else { c }).collect();
            collapse(&lowered)
        }
    }
}

pub fn edit_distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, x) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(x != y)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Raw counts for one reference/hypothesis pair.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub char_edits: usize,
    pub ref_chars: usize,
    pub word_edits: usize,
    pub ref_words: usize,
    pub exact: usize,
    pub n: usize,
}

impl Counts {
    pub fn add(&mut self, o: Counts) {
        self.char_edits += o.char_edits;
        self.ref_chars += o.ref_chars;
        self.word_edits += o.word_edits;
        self.ref_words += o.ref_words;
        self.exact += o.exact;
        self.n += o.n;
    }
    pub fn cer(&self) -> f64 {
        self.char_edits as f64 / self.ref_chars.max(1) as f64
    }
    pub fn wer(&self) -> f64 {
        self.word_edits as f64 / self.ref_words.max(1) as f64
    }
    pub fn exact_rate(&self) -> f64 {
        self.exact as f64 / self.n.max(1) as f64
    }
}

pub fn score(reference: &str, hypothesis: &str, mode: Mode) -> Counts {
    let (r, h) = (prepare(reference, mode), prepare(hypothesis, mode));
    let (rc, hc): (Vec<char>, Vec<char>) = (r.chars().collect(), h.chars().collect());
    let (rw, hw): (Vec<&str>, Vec<&str>) = (r.split(' ').filter(|w| !w.is_empty()).collect(), h.split(' ').filter(|w| !w.is_empty()).collect());
    Counts {
        char_edits: edit_distance(&rc, &hc),
        ref_chars: rc.len(),
        word_edits: edit_distance(&rw, &hw),
        ref_words: rw.len(),
        exact: usize::from(r == h),
        n: 1,
    }
}

/// Rates for reporting.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rates {
    pub cer: f64,
    pub wer: f64,
    pub exact: f64,
    pub n: usize,
}

impl From<Counts> for Rates {
    fn from(c: Counts) -> Rates {
        Rates { cer: c.cer(), wer: c.wer(), exact: c.exact_rate(), n: c.n }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_shared_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/metrics_cases.json")).expect("fixture");
        assert_eq!(fixture["normalization"], NORMALIZATION);
        for case in fixture["cases"].as_array().unwrap() {
            let (r, h) = (case["ref"].as_str().unwrap(), case["hyp"].as_str().unwrap());
            for (mode, key) in [(Mode::Strict, "strict"), (Mode::Normalized, "normalized")] {
                let c = score(r, h, mode);
                let got = [c.char_edits, c.ref_chars, c.word_edits, c.ref_words];
                let want: Vec<usize> = case[key].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
                assert_eq!(got.to_vec(), want, "{key} {r:?} vs {h:?}");
            }
        }
    }

    #[test]
    fn corpus_rates_are_micro_averaged() {
        let mut total = Counts::default();
        total.add(score("abcd", "abcd", Mode::Strict));
        total.add(score("ab", "xb", Mode::Strict));
        assert_eq!((total.char_edits, total.ref_chars), (1, 6));
        assert!((total.cer() - 1.0 / 6.0).abs() < 1e-12);
        assert!((total.exact_rate() - 0.5).abs() < 1e-12);
    }
}
