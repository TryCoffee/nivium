#!/bin/bash
# Our own CEF build (branch 8195 = Chromium 160), with H.264/AAC, Chrome's PGO profiles, our protection
# from fingerprinting (fingerprint.patch) and function names kept. usage: build.sh fetch | compile | all. Run it through start.sh, which puts it in a
# background service. Finished parts are kept: after a stop, `start.sh compile` goes on.
set -euo pipefail
here=$(dirname "$(realpath "$0")")
# The source and the result, 130 GB: needs CEF's automate-git.py and depot_tools in it.
cd "${CEF_BUILD:-$here/../../../cef-build}"
BRANCH=8195
COMMIT=3d1e9843ea4125303fc12b68a5205bcb8059d260
# The newest release of that Chromium branch: CEF itself still names an older one (160.0.8195.19).
CHROMIUM=refs/tags/160.0.8195.83
OUT=chromium/src/out/Release_GN_x64
# symbol_level=0 still leaves the function names in an unstripped libcef.so: enough for stack traces.
export GN_DEFINES="is_official_build=true use_sysroot=true symbol_level=0 proprietary_codecs=true ffmpeg_branding=Chrome chrome_pgo_phase=2"
export CEF_ENABLE_AMD64=1 GN_OUT_CONFIGS=Release_GN_x64
export PATH="$PWD/depot_tools:$PATH"
say() { echo "$(date '+%F %T') $*" | tee -a progress.log; }

guard() {   # stops the whole service if the disk gets low
  while sleep 30; do
    free=$(df --output=avail -B1G . | tail -1 | tr -d ' ')
    if [ "$free" -lt 25 ]; then say "GUARD: only $free GB free, stopping"; kill -INT -- -$$; exit; fi
  done
}
guard & G=$!; trap 'kill $G 2>/dev/null || true' EXIT

fetch() {
  say "fetch start"
  python3 automate-git.py --download-dir="$PWD" --depot-tools-dir="$PWD/depot_tools" \
    --branch=$BRANCH --checkout=$COMMIT --chromium-checkout=$CHROMIUM --no-chromium-history --force-update --force-cef-update \
    --with-pgo-profiles --no-build --no-distrib > fetch.log 2>&1 || \
    grep -q 'ERROR: NEXT usage found\|FAILED PATCHES' fetch.log   # NEXT: the API version of 160 is not final yet
  # Where CEF's own patches do not fit the newer Chromium: the same changes, redone.
  if grep -q 'FAILED PATCHES' fetch.log; then
    patch -p1 -d chromium/src < "$here/chromium-ports.patch"
    find chromium/src/chrome chromium/src/ui -name '*.rej' -delete
  fi
  # The fetch puts changed files back, but leaves new ones.
  rm -f chromium/src/third_party/blink/renderer/platform/fingerprint.{cc,h}
  patch -p1 -d chromium/src < "$here/fingerprint.patch"
  say "fetch done, free $(df -h --output=avail . | tail -1)"
}
compile() {
  export DEPOT_TOOLS_UPDATE=0
  if ! patch -p1 -R -s -f --dry-run -d chromium/src < "$here/fingerprint.patch" > /dev/null; then
    say "the source does not match fingerprint.patch"; return 1
  fi
  if [ ! -f $OUT/args.gn ] || [ ! -f $OUT/build.ninja ]; then
    say "configure"; (cd chromium/src/cef && python3 tools/gclient_hook.py) > configure.log 2>&1
  fi
  say "compile start: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2), $(nproc) threads"
  code=0; autoninja -C $OUT cefsimple chrome_sandbox > compile.log 2>&1 || code=$?
  say "compile exit $code, free $(df -h --output=avail . | tail -1)"
  return $code
}
case "${1:-all}" in fetch) fetch;; compile) compile;; all) fetch; compile;; esac
