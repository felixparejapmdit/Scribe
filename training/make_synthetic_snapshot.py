"""Build a SYNTHETIC Scribe snapshot from handwriting-style system fonts, for pipeline smoke tests only.

It proves that training, evaluation and export run end to end within the GPU and disk budget.
Its numbers say nothing about accuracy on real handwritten letters, and the snapshot is marked
"synthetic": true so models trained on it can never graduate.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import pathlib
import random

from PIL import Image, ImageDraw, ImageFont

FONTS = ["Inkfree.ttf", "segoesc.ttf", "segoepr.ttf", "LHANDW.TTF"]
WORDS = (
    "mahal kong ina ama kapatid sumusulat po ako upang ipaalam na ay nasa mabuting kalagayan ang panahon dito mainit "
    "nagpapadala kaunting halaga para sa inyong pangangailangan bahay ikumusta ninyo itay huwag kayong mag-alala akin "
    "inyong anak tinanggap liham noong nakaraang linggo salamat mabuting balita lubos gumagalang kaibigan matagal "
    "nagkikita sana Maynila Batangas Cebu Iloilo Señor Señora Don Doña Jose Maria Juan Pedro niño cun mg̃a ñg"
).split()
MONTHS = "Enero Febrero Marzo Abril Mayo Junio Julio Agosto Septiembre Octubre Noviembre Diciembre".split()


def sentence(rng: random.Random) -> str:
    if rng.random() < 0.15:
        return f"{rng.choice(['Maynila', 'Batangas', 'Cebu'])}, ika-{rng.randint(1, 30)} ng {rng.choice(MONTHS)}, {rng.randint(1890, 1960)}"
    words = [rng.choice(WORDS) for _ in range(rng.randint(3, 8))]
    text = " ".join(words)
    text = text[0].upper() + text[1:]
    return text + rng.choice(["", ",", ".", ";", "."])


def render(text: str, font_path: str, rng: random.Random) -> Image.Image:
    font = ImageFont.truetype(font_path, rng.randint(30, 40))
    paper = tuple(rng.randint(225, 248) for _ in range(3))
    ink = (rng.randint(10, 50), rng.randint(10, 50), rng.randint(40, 110))
    w = int(font.getlength(text)) + 60
    img = Image.new("RGB", (w, 72), paper)
    ImageDraw.Draw(img).text((30, 12), text, font=font, fill=ink)
    return img.rotate(rng.uniform(-1, 1), resample=Image.BICUBIC, expand=False, fillcolor=paper)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True)
    ap.add_argument("--train", type=int, default=400)
    ap.add_argument("--val", type=int, default=50)
    ap.add_argument("--test", type=int, default=50)
    ap.add_argument("--seed", type=int, default=7)
    args = ap.parse_args()
    out = pathlib.Path(args.out)
    if out.exists():
        raise SystemExit(f"{out} exists; snapshots are never overwritten")
    (out / "crops").mkdir(parents=True)
    fonts = [str(p) for p in (pathlib.Path("C:/Windows/Fonts") / f for f in FONTS) if p.exists()]
    if not fonts:
        raise SystemExit("no handwriting-style fonts found")
    rng = random.Random(args.seed)
    counts, hasher = {}, hashlib.sha256()
    bodies = {}
    for split, n in (("train", args.train), ("val", args.val), ("test", args.test)):
        lines = []
        for i in range(n):
            # Each synthetic "letter" holds 10 lines and one font, so splits are grouped by letter like real data.
            letter = f"SYN-{split}-{i // 10:03d}"
            font = fonts[int(hashlib.sha256(letter.encode()).hexdigest(), 16) % len(fonts)]
            text = sentence(rng)
            buf = io.BytesIO()
            render(text, font, rng).save(buf, "PNG")
            sha = hashlib.sha256(buf.getvalue()).hexdigest()
            (out / "crops" / f"{sha[:24]}.png").write_bytes(buf.getvalue())
            lines.append(json.dumps({
                "id": f"{letter}/p1/{i % 10 + 1}", "image": f"crops/{sha[:24]}.png", "image_sha256": sha, "text": text,
                "uncertain": [], "review": "synthetic", "letter_id": letter, "letter_version": 1, "page_id": f"{letter}-p0001",
                "line": i % 10 + 1, "group": f"letter:{letter}", "categories": {"font": pathlib.Path(font).stem}, "split": split,
            }, ensure_ascii=False))
        bodies[split] = "".join(l + "\n" for l in lines)
        counts[split] = n
    for split in sorted(bodies):
        (out / f"{split}.jsonl").write_text(bodies[split], encoding="utf-8", newline="\n")
        hasher.update(split.encode())
        hasher.update(bodies[split].encode("utf-8"))
    manifest = {
        "schema": "scribe-dataset/1",
        "synthetic": True,
        "created_by": "make_synthetic_snapshot.py",
        "summary": {"version": 0, "dir": str(out), "manifest_sha256": hasher.hexdigest(), "samples": counts, "excluded": []},
        "rules": "SYNTHETIC smoke-test data: rendered with system fonts, not handwriting. Never use for accuracy claims.",
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"synthetic snapshot at {out}: {counts}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
