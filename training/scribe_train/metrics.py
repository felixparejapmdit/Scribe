"""Transcription metrics, normalization `scribe-norm-1`.

Python twin of crates/scribe-core/src/metrics.rs. Both are tested against
crates/scribe-core/tests/fixtures/metrics_cases.json so training and graduation score identically.

strict:     Unicode NFC, whitespace runs collapsed to one space, trimmed.
normalized: strict, lowercased, each character in PUNCTUATION replaced by a space,
            whitespace collapsed again. Diacritics (n with tilde, g with combining tilde) are kept.
"""

from __future__ import annotations

import unicodedata
from dataclasses import dataclass, field

NORMALIZATION = "scribe-norm-1"
PUNCTUATION = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~¡¿«»‘’‚‛“”„‟‹›–—―…·•"
_PUNCT_TABLE = {ord(c): " " for c in PUNCTUATION}


def prepare(text: str, mode: str) -> str:
    nfc = unicodedata.normalize("NFC", text)
    if mode == "normalized":
        nfc = nfc.lower().translate(_PUNCT_TABLE)
    elif mode != "strict":
        raise ValueError(f"unknown mode {mode}")
    return " ".join(nfc.split())


def edit_distance(a, b) -> int:
    prev = list(range(len(b) + 1))
    for i, x in enumerate(a):
        cur = [i + 1] + [0] * len(b)
        for j, y in enumerate(b):
            cur[j + 1] = min(prev[j] + (x != y), prev[j + 1] + 1, cur[j] + 1)
        prev = cur
    return prev[len(b)]


@dataclass
class Counts:
    char_edits: int = 0
    ref_chars: int = 0
    word_edits: int = 0
    ref_words: int = 0
    exact: int = 0
    n: int = 0

    def add(self, o: "Counts") -> None:
        for k in ("char_edits", "ref_chars", "word_edits", "ref_words", "exact", "n"):
            setattr(self, k, getattr(self, k) + getattr(o, k))

    def rates(self) -> dict:
        return {
            "cer": self.char_edits / max(1, self.ref_chars),
            "wer": self.word_edits / max(1, self.ref_words),
            "exact": self.exact / max(1, self.n),
            "n": self.n,
        }


def score(reference: str, hypothesis: str, mode: str) -> Counts:
    r, h = prepare(reference, mode), prepare(hypothesis, mode)
    rw, hw = r.split(), h.split()
    return Counts(edit_distance(r, h), len(r), edit_distance(rw, hw), len(rw), int(r == h), 1)


@dataclass
class Report:
    """Corpus metrics in both modes, overall and per group key (letter, category...)."""

    totals: dict = field(default_factory=lambda: {"strict": Counts(), "normalized": Counts()})
    groups: dict = field(default_factory=dict)

    def add(self, reference: str, hypothesis: str, keys: list[str] = ()) -> None:
        for mode in ("strict", "normalized"):
            c = score(reference, hypothesis, mode)
            self.totals[mode].add(c)
            for k in keys:
                self.groups.setdefault(k, {"strict": Counts(), "normalized": Counts()})[mode].add(c)

    def as_dict(self) -> dict:
        return {
            "normalization": NORMALIZATION,
            "overall": {m: c.rates() for m, c in self.totals.items()},
            "groups": {k: {m: c.rates() for m, c in v.items()} for k, v in sorted(self.groups.items())},
        }
