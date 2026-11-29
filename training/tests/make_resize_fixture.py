"""Writes crates/scribe-core/tests/fixtures/pil_bilinear.json: SHA-256 of Pillow's BILINEAR resize of
formula-generated images (no files needed on either side). The Rust runtime must reproduce these bytes
exactly (infer::resize_like_pil), so line images reach the model as they do in Python training.

With --check-processor it also confirms that the TrOCR processor's pixel values are exactly this resize,
rescaled and normalized.
  training/.venv/Scripts/python training/tests/make_resize_fixture.py --check-processor
"""
import hashlib
import json
import pathlib
import sys

import numpy as np
from PIL import Image

REPO = pathlib.Path(__file__).resolve().parents[2]
# Wide line crops, a portrait (vertical pass first), a square tie (horizontal first), and no-op sizes.
CASES = [(300, 50), (1000, 40), (1600, 60), (200, 500), (250, 700), (500, 500), (384, 200), (384, 384)]


def pattern(w: int, h: int) -> Image.Image:
    """Same formula as `pattern` in crates/scribe-core/src/infer.rs."""
    y, x = np.mgrid[0:h, 0:w].astype(np.int64)
    rgb = np.stack([(x * 7 + y * 13) % 256, (x * x + y * 3) % 256, ((x ^ y) * 5) % 256], axis=-1)
    return Image.fromarray(rgb.astype(np.uint8), "RGB")


def main() -> int:
    cases = []
    for w, h in CASES:
        resized = pattern(w, h).resize((384, 384), Image.BILINEAR)
        cases.append({"width": w, "height": h, "sha256": hashlib.sha256(resized.tobytes()).hexdigest()})
    if "--check-processor" in sys.argv:
        sys.path.insert(0, str(REPO / "training"))
        from scribe_train import model_cache  # noqa: F401
        from train import load

        processor, _ = load("microsoft/trocr-base-handwritten", "eaacaf452b06415df8f10bb6fad3a4c11e609406")
        for w, h in CASES:
            img = pattern(w, h)
            got = processor(images=img, return_tensors="np").pixel_values[0]
            want = ((np.asarray(img.resize((384, 384), Image.BILINEAR), dtype=np.float32) / 255.0 - 0.5) / 0.5).transpose(2, 0, 1)
            assert np.abs(got - want).max() < 1e-6, f"processor differs from Pillow BILINEAR for {w}x{h}"
        print("the TrOCR processor equals Pillow BILINEAR + rescale + normalize on every case")
    out = REPO / "crates" / "scribe-core" / "tests" / "fixtures" / "pil_bilinear.json"
    out.write_text(json.dumps({"filter": "Pillow Image.BILINEAR to 384x384", "pillow": Image.__version__, "cases": cases}, indent=1) + "\n")
    print(f"wrote {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
