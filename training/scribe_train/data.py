"""Reading Scribe dataset snapshots (schema scribe-dataset/1) and handwriting-safe augmentation."""

from __future__ import annotations

import hashlib
import json
import pathlib
import random

from PIL import Image, ImageEnhance, ImageFilter

SCHEMA = "scribe-dataset/1"
SPLITS = ("train", "val", "test")


class Snapshot:
    def __init__(self, path: str | pathlib.Path):
        self.dir = pathlib.Path(path)
        self.manifest = json.loads((self.dir / "manifest.json").read_text(encoding="utf-8"))
        if self.manifest.get("schema") != SCHEMA:
            raise ValueError(f"{self.dir} is not a {SCHEMA} snapshot")
        self.synthetic = bool(self.manifest.get("synthetic", False))
        self.content_sha256 = self._content_hash()
        expected = self.manifest["summary"]["manifest_sha256"]
        if self.content_sha256 != expected:
            raise ValueError(f"snapshot content hash {self.content_sha256} does not match manifest {expected}; it was modified")

    def _content_hash(self) -> str:
        # Same construction as dataset.rs: split name then file bytes, splits in sorted order.
        h = hashlib.sha256()
        for split in sorted(SPLITS):
            h.update(split.encode())
            h.update((self.dir / f"{split}.jsonl").read_bytes())
        return h.hexdigest()

    def rows(self, split: str, *, allow_test: bool = False) -> list[dict]:
        if split == "test" and not allow_test:
            raise PermissionError("the test split is evaluation-only and never used for training or tuning")
        if split not in SPLITS:
            raise ValueError(split)
        text = (self.dir / f"{split}.jsonl").read_text(encoding="utf-8")
        return [json.loads(line) for line in text.splitlines() if line.strip()]

    def image(self, row: dict) -> Image.Image:
        return Image.open(self.dir / row["image"]).convert("RGB")


def augment(img: Image.Image, rng: random.Random) -> Image.Image:
    """Mild variation only: the writing must stay legible and its letterforms unchanged."""
    bg = img.getpixel((0, 0))
    if rng.random() < 0.6:
        img = img.rotate(rng.uniform(-1.5, 1.5), resample=Image.BICUBIC, expand=True, fillcolor=bg)
    if rng.random() < 0.4:
        shear = rng.uniform(-0.04, 0.04)
        w, h = img.size
        img = img.transform((w + int(abs(shear) * h), h), Image.AFFINE, (1, shear, -min(0, shear) * h, 0, 1, 0), resample=Image.BICUBIC, fillcolor=bg)
    if rng.random() < 0.6:
        img = ImageEnhance.Brightness(img).enhance(rng.uniform(0.88, 1.12))
        img = ImageEnhance.Contrast(img).enhance(rng.uniform(0.85, 1.15))
    if rng.random() < 0.2:
        img = img.filter(ImageFilter.GaussianBlur(rng.uniform(0.2, 0.6)))
    if rng.random() < 0.2:
        noise = Image.effect_noise(img.size, rng.uniform(4, 10)).convert("RGB")
        img = Image.blend(img, noise, 0.06)
    return img
