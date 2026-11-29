"""Model manifests and the shared model cache: the only sanctioned way to obtain model weights.

  python training/fetch_models.py list                    # manifests, and whether each model is cached and verified
  python training/fetch_models.py fetch <id>...           # download exactly the pinned files, within storage limits
  python training/fetch_models.py verify [<id>...]        # re-check every cached file against its manifest (offline)
  python training/fetch_models.py pin --id <id> --repo <org/name> --revision <commit> --include <file>... \
        --role "..." --approved "..."                     # write a manifest from the official repository metadata

Manifests (model-manifests/<id>.json, committed) pin the repository, the exact commit, the licence and
every file's size and checksum (SHA-256 for large files, the git blob SHA-1 for small ones), so a
download is reproducible and verifiable. Weights go to the shared cache (SCRIBE_MODEL_CACHE, default
training/.hf-cache), never into git. Only listed files are fetched: repository Python code is never
downloaded or executed.
Storage limits: the cache may not exceed SCRIBE_MODEL_CACHE_BUDGET_GB (default 15), and at least
30 GB must stay free on the drive after a download (the project-wide reserve, docs/STORAGE.md).
"""

from __future__ import annotations

import argparse
import datetime
import fnmatch
import hashlib
import json
import os
import pathlib
import shutil
import sys

os.environ["SCRIBE_ALLOW_DOWNLOADS"] = "1"  # this tool is the one place downloads are allowed
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from scribe_train import model_cache  # noqa: E402

FORMAT = "scribe-model-manifest/1"
RESERVE_BYTES = 30 * 10**9
BUDGET_BYTES = int(float(os.environ.get("SCRIBE_MODEL_CACHE_BUDGET_GB", "15")) * 10**9)


def manifests(ids: list[str] | None = None) -> list[dict]:
    found = {p.stem: json.loads(p.read_text(encoding="utf-8")) for p in sorted(model_cache.MANIFESTS.glob("*.json"))}
    unknown = [i for i in ids or [] if i not in found]
    if unknown:
        raise SystemExit(f"no manifest for: {', '.join(unknown)} (known: {', '.join(found)})")
    return [found[i] for i in ids] if ids else list(found.values())


def snapshot_dir(m: dict) -> pathlib.Path:
    return model_cache.HUB / f"models--{m['repo'].replace('/', '--')}" / "snapshots" / m["revision"]


def file_ok(path: pathlib.Path, spec: dict) -> str | None:
    """None if the file matches its manifest entry, else the reason."""
    if not path.is_file():
        return "missing"
    size = path.stat().st_size
    if size != spec["size"]:
        return f"size {size}, expected {spec['size']}"
    if "sha256" in spec:
        h = hashlib.sha256()
        expected = spec["sha256"]
    else:
        h = hashlib.sha1(f"blob {size}\0".encode())
        expected = spec["git_sha1"]
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return None if h.hexdigest() == expected else "checksum mismatch"


def check(m: dict) -> list[str]:
    snap = snapshot_dir(m)
    return [f"{name}: {why}" for name, spec in m["files"].items() if (why := file_ok(snap / name, spec))]


def cache_bytes() -> int:
    if not model_cache.HUB.exists():
        return 0
    return sum(p.stat().st_size for p in model_cache.HUB.rglob("*") if p.is_file() and not p.is_symlink())


def cmd_list(args) -> int:
    print(f"cache: {model_cache.CACHE} ({cache_bytes() / 1e9:.2f} GB of {BUDGET_BYTES / 1e9:.0f} GB budget)")
    for m in manifests():
        problems = check(m)
        state = "verified" if not problems else ("not downloaded" if all(p.endswith("missing") for p in problems) else "INCOMPLETE OR MODIFIED")
        print(f"  {m['id']:<26} {m['repo']}@{m['revision'][:12]}  {m['license']:<11} {m['total_bytes'] / 1e9:5.2f} GB  {state}")
    return 0


def cmd_verify(args) -> int:
    bad = 0
    for m in manifests(args.ids):
        problems = check(m)
        bad += bool(problems)
        print(f"{m['id']}: {'all files match the manifest' if not problems else '; '.join(problems)}")
    return 1 if bad else 0


def cmd_fetch(args) -> int:
    from huggingface_hub import snapshot_download

    chosen = manifests(args.ids)
    todo = [m for m in chosen if check(m)]
    need = sum(spec["size"] for m in todo for name, spec in m["files"].items() if file_ok(snapshot_dir(m) / name, spec) == "missing")
    model_cache.HUB.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(model_cache.HUB).free
    used = cache_bytes()
    print(f"to download: {need / 1e9:.2f} GB; cache {used / 1e9:.2f} GB (budget {BUDGET_BYTES / 1e9:.0f} GB); free on drive {free / 1e9:.1f} GB (reserve 30 GB)")
    if used + need > BUDGET_BYTES:
        raise SystemExit("refused: the model cache would exceed its budget (raise SCRIBE_MODEL_CACHE_BUDGET_GB only with approval)")
    if free - need < RESERVE_BYTES:
        raise SystemExit("refused: less than 30 GB would stay free on the drive")
    for m in todo:
        print(f"downloading {m['id']} ({m['repo']}@{m['revision']}) ...")
        snapshot_download(m["repo"], revision=m["revision"], allow_patterns=list(m["files"]), cache_dir=model_cache.HUB)
    bad = 0
    for m in chosen:
        problems = check(m)
        bad += bool(problems)
        print(f"{m['id']}: {'verified' if not problems else '; '.join(problems)}")
    return 1 if bad else 0


def cmd_pin(args) -> int:
    from huggingface_hub import HfApi

    info = HfApi().model_info(args.repo, revision=args.revision, files_metadata=True)
    if info.sha != args.revision:
        raise SystemExit(f"{args.repo}: revision resolves to {info.sha}, pin the full commit hash")
    files = {}
    for s in sorted(info.siblings, key=lambda s: s.rfilename):
        if not any(fnmatch.fnmatch(s.rfilename, pat) for pat in args.include):
            continue
        if s.rfilename.endswith(".py"):
            raise SystemExit(f"{s.rfilename}: repository code is never fetched")
        files[s.rfilename] = {"size": s.size, "sha256": s.lfs.sha256} if s.lfs else {"size": s.size, "git_sha1": s.blob_id}
    missing = [p for p in args.include if not any(fnmatch.fnmatch(f, p) for f in files)]
    if missing:
        raise SystemExit(f"not in the repository: {missing}")
    card = info.card_data.to_dict() if info.card_data else {}
    manifest = {
        "format": FORMAT,
        "id": args.id,
        "repo": args.repo,
        "revision": info.sha,
        "license": card.get("license", "unknown"),
        "license_source": f"model card metadata of {args.repo}@{info.sha[:12]}, read {datetime.date.today().isoformat()}",
        "role": args.role,
        "approved": args.approved,
        "total_bytes": sum(f["size"] for f in files.values()),
        "files": files,
        "download": f"python training/fetch_models.py fetch {args.id}",
    }
    out = model_cache.MANIFESTS / f"{args.id}.json"
    out.parent.mkdir(exist_ok=True)
    out.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out} ({len(files)} files, {manifest['total_bytes'] / 1e9:.2f} GB, licence {manifest['license']})")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("list")
    for name in ("fetch", "verify"):
        p = sub.add_parser(name)
        p.add_argument("ids", nargs="*" if name == "verify" else "+")
    p = sub.add_parser("pin")
    for flag in ("--id", "--repo", "--revision", "--role", "--approved"):
        p.add_argument(flag, required=True)
    p.add_argument("--include", nargs="+", required=True)
    args = ap.parse_args()
    return {"list": cmd_list, "fetch": cmd_fetch, "verify": cmd_verify, "pin": cmd_pin}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
