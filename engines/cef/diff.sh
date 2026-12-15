#!/bin/bash
# Renews fingerprint.patch after changes to Chromium's source: what is different from Chromium with
# CEF's own patches. usage: diff.sh [FILE...]: files (from chromium/src) that were not in it before.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); src=$(realpath "${CEF_BUILD:-$here/../../../cef-build}")/chromium/src
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT; mkdir "$t/a" "$t/b"
mapfile -t files < <({ grep '^diff ' "$here/fingerprint.patch" | awk '{print substr($NF, 3)}'; printf '%s\n' "$@"; } | sed '/^$/d' | sort -u)
include=()
for f in "${files[@]}"; do
  mkdir -p "$t/a/$(dirname "$f")" "$t/b/$(dirname "$f")"; cp "$src/$f" "$t/b/$f"; include+=(--include "$f")
  if [[ $f = cef/* ]]; then git -C "$src/cef" show "HEAD:${f#cef/}"; else git -C "$src" show "HEAD:$f"; fi > "$t/a/$f" 2>/dev/null || rm "$t/a/$f"
done
cd "$t/a"; for p in "$src"/cef/patch/patches/*.patch; do git apply -p0 "${include[@]}" "$p" 2>/dev/null || true; done
cd "$t"; diff -urN a b | sed -E 's/^((---|\+\+\+) [^\t]+)\t.*/\1/' > "$here/fingerprint.patch" || true
patch -p1 -R -s -f --dry-run -d "$src" < "$here/fingerprint.patch" && echo "${#files[@]} files, $(wc -l < "$here/fingerprint.patch") lines"
