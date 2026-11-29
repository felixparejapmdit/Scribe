#!/bin/sh
# Scribe repository guard (docs/REPOSITORY.md): blocks model weights and adapters, large files, letters
# and other documents or images, datasets and databases, private and build folders, and secrets.
#   guard.sh staged   run by .githooks/pre-commit on the staged changes
#   guard.sh push     run by .githooks/pre-push on every new object being pushed (reads git's pre-push input)
# Enable once per clone:  git config core.hooksPath .githooks
# A reviewed false positive may be committed with --no-verify; explain why in the commit message.
set -u

max_kb=${SCRIBE_GUARD_MAX_KB:-1024}
blocked_ext='\.(safetensors|bin|pt|pth|ckpt|onnx|gguf|ggml|h5|tflite|npz|npy|pkl|pickle|sqlite3?|sqlite-[a-z]+|db|jsonl|parquet|arrow|pdf|tiff?|jpe?g|png|heic|webp|bmp|gif|docx?|xlsx?|zip|7z|rar|tar|gz|exe|msi|dll|pdb|pem|key|pfx|p12|log)$'
blocked_dir='(^|/)(\.hf-cache|\.venv|node_modules|target|third_party|datasets|checkpoints|exchange|originals|ScribeData|test-results)(/|$)'
allowed='^app/src-tauri/icons/[^/]+\.(png|ico|icns)$'
secrets='AIza[0-9A-Za-z_-]{35}|-----BEGIN [A-Z ]*PRIVATE KEY-----|gh[pousr]_[0-9A-Za-z]{36}|github_pat_[0-9A-Za-z_]{40,}|sk-[A-Za-z0-9_-]{32,}|xox[abprs]-[0-9A-Za-z-]{10,}|(api[_-]?key|secret|password|token)["'"'"']?[[:space:]]*[:=][[:space:]]*["'"'"'][^"'"'"'[:space:]]{16,}["'"'"']'

fail=0
problem() {
  echo "scribe-guard: $1" >&2
  fail=1
}

check_file() { # <path> <size in bytes>
  if printf '%s\n' "$1" | grep -Eq "$allowed"; then
    return
  fi
  if printf '%s\n' "$1" | grep -Eiq "$blocked_ext"; then
    problem "$1: this file type stays out of git (models, data, documents, images, archives, binaries, keys)"
  fi
  if printf '%s\n' "$1" | grep -Eq "$blocked_dir"; then
    problem "$1: this folder stays out of git"
  fi
  if printf '%s\n' "$1" | grep -Eq '(^|/)\.env(\.|$)'; then
    problem "$1: environment files can hold secrets"
  fi
  if [ "$2" -gt $((max_kb * 1024)) ]; then
    problem "$1: $(($2 / 1024)) KB is over the ${max_kb} KB limit"
  fi
}

check_secrets() { # reads a patch on stdin; only added lines count
  found=$(grep -E '^\+' | grep -v '^+++' | grep -Eio "$secrets" | cut -c1-12 | sort -u)
  if [ -n "$found" ]; then
    problem "possible secret in the changes (starts with: $(echo "$found" | tr '\n' ' '))"
  fi
}

list=$(mktemp)
patch=$(mktemp)
trap 'rm -f "$list" "$patch"' EXIT
# Checks read from files, not pipes: a function at the end of a pipe runs in a subshell and loses `fail`.
case "${1:-}" in
  staged)
    git -c core.quotePath=false diff --cached --name-only --diff-filter=ACMR >"$list"
    while IFS= read -r path; do
      check_file "$path" "$(git cat-file -s ":$path")"
    done <"$list"
    git diff --cached -U0 --diff-filter=ACMR >"$patch"
    check_secrets <"$patch"
    ;;
  push)
    zero=0000000000000000000000000000000000000000
    while read -r _local_ref local_sha _remote_ref remote_sha; do
      [ "$local_sha" = "$zero" ] && continue
      if [ "$remote_sha" = "$zero" ]; then
        set -- "$local_sha" --not --remotes
      else
        set -- "$remote_sha..$local_sha"
      fi
      git rev-list --objects "$@" | git -c core.quotePath=false cat-file --batch-check='%(objecttype) %(objectsize) %(rest)' >"$list"
      while read -r kind size path; do
        [ "$kind" = blob ] && [ -n "$path" ] && check_file "$path" "$size"
      done <"$list"
      git log -p --format= "$@" >"$patch"
      check_secrets <"$patch"
    done
    ;;
  *)
    echo "usage: guard.sh staged|push" >&2
    exit 2
    ;;
esac

if [ "$fail" -ne 0 ]; then
  echo "scribe-guard: blocked. Large models, datasets, letters and secrets belong outside git (docs/REPOSITORY.md)." >&2
  exit 1
fi
exit 0
