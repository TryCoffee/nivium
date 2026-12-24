#!/bin/bash
# Servo's crates that we change (servo.patch, under Servo's own licence, MPL-2.0), as released plus our
# changes, in patched/: Cargo.toml takes them from there. Build scripts call this; it does nothing if all
# is in place.
#   patch.sh         lays them out
#   patch.sh save    writes changes made in patched/ back to servo.patch
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
VERSION=0.9.0; CRATES="servo-net-traits servo-net servo-fonts servo-script"
released() {   # CRATE DIR: as published
  local from; from=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$1-$VERSION" 2>/dev/null | head -1 || true)
  mkdir -p "$2"
  if [ -n "$from" ]; then cp -r "$from/." "$2/"; else
    curl -fsSL "https://static.crates.io/crates/$1/$1-$VERSION.crate" | tar xz --strip-components=1 -C "$2"
  fi
  rm -rf "$2"/{tests,.cargo-ok,.cargo_vcs_info.json,Cargo.lock,Cargo.toml.orig}
}
if [ "${1:-}" = save ]; then
  t=$(mktemp -d); trap 'rm -rf "$t"' EXIT; mkdir "$t/b"
  for c in $CRATES; do released "$c" "$t/a/$c"; cp -r "patched/$c" "$t/b/$c"; done
  (cd "$t"; diff -urN a b | sed -E 's/^((---|\+\+\+) [^\t]+)\t.*/\1/; /^diff /d') > servo.patch || true
  sha256sum servo.patch patch.sh > patched/.from; grep -c '^+++ ' servo.patch; exit
fi
sha256sum --status -c patched/.from 2>/dev/null && exit
rm -rf patched.new; for c in $CRATES; do released "$c" "patched.new/$c"; done
[ ! -s servo.patch ] || patch -s -p1 -d patched.new < servo.patch
sha256sum servo.patch patch.sh > patched.new/.from
# Files that stay the same keep their time, so that cargo rebuilds only what changed.
mkdir -p patched; rsync -rc --delete patched.new/ patched/; rm -rf patched.new
echo "patched/ is servo $VERSION with servo.patch"
