"""Runs with the standard library only: python -m unittest discover -s training/tests"""

import json
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "training"))

from scribe_train import metrics  # noqa: E402

FIXTURE = ROOT / "crates" / "scribe-core" / "tests" / "fixtures" / "metrics_cases.json"


class SharedFixture(unittest.TestCase):
    def test_matches_rust_expectations(self):
        fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
        self.assertEqual(fixture["normalization"], metrics.NORMALIZATION)
        for case in fixture["cases"]:
            for mode in ("strict", "normalized"):
                c = metrics.score(case["ref"], case["hyp"], mode)
                self.assertEqual([c.char_edits, c.ref_chars, c.word_edits, c.ref_words], case[mode], f"{mode} {case}")

    def test_punctuation_matches_rust_source(self):
        rust = (ROOT / "crates" / "scribe-core" / "src" / "metrics.rs").read_text(encoding="utf-8")
        line = next(l for l in rust.splitlines() if l.startswith("pub const PUNCTUATION"))
        rust_value = json.loads(line.split("=", 1)[1].strip().rstrip(";"))
        self.assertEqual(rust_value, metrics.PUNCTUATION)

    def test_report_micro_average_and_groups(self):
        r = metrics.Report()
        r.add("abcd", "abcd", ["letter:A"])
        r.add("ab", "xb", ["letter:B"])
        d = r.as_dict()
        self.assertAlmostEqual(d["overall"]["strict"]["cer"], 1 / 6)
        self.assertAlmostEqual(d["groups"]["letter:B"]["strict"]["cer"], 0.5)
        self.assertEqual(d["overall"]["strict"]["exact"], 0.5)


if __name__ == "__main__":
    unittest.main()
