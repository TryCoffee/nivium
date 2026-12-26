#!/bin/bash
# Our own CEF build (branch 8195 = Chromium 160), with H.264/AAC, Chrome's PGO profiles, our protection
# from fingerprinting (fingerprint.patch) and function names kept. usage: build.sh fetch | compile | all. Run it through start.sh, which puts it in a
# background service. For macOS (Apple's chips), after `fetch`, also on Linux: build.sh fetch-mac | compile-mac; the
# macOS SDK must be in mac-sdk/, laid out as in Xcode.app (Contents/version.plist
# and Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs), in the version build/config/mac/mac_sdk.gni names. Finished parts are kept: after a stop, `start.sh compile` goes on.
set -euo pipefail
here=$(dirname "$(realpath "$0")")
# The source and the result, 130 GB: needs CEF's automate-git.py and depot_tools in it.
cd "${CEF_BUILD:-$here/../../../cef-build}"
BRANCH=8195
COMMIT=3d1e9843ea4125303fc12b68a5205bcb8059d260
# The newest release of that Chromium branch: CEF itself still names an older one (160.0.8195.19).
CHROMIUM=refs/tags/160.0.8195.86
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
    # Those are in place now: `compile` must not try them again.
    python3 "$here/drop-patches.py" chromium/src/cef/patch/patch.cfg $(sed -n '/!!!! FAILED PATCHES/,$ s/^\([a-z0-9_]*\):$/\1/p' fetch.log)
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
  code=0; autoninja ${JOBS:+-j "$JOBS"} -C $OUT cefsimple chrome_sandbox > compile.log 2>&1 || code=$?
  say "compile exit $code, free $(df -h --output=avail . | tail -1)"
  return $code
}
fetch_mac() {
  export DEPOT_TOOLS_UPDATE=0
  say "fetch for macOS"
  grep -q target_os chromium/.gclient || printf "\ntarget_os = ['linux', 'mac']\n" >> chromium/.gclient   # CEF's tool leaves the last line open
  (cd chromium && gclient sync --nohooks --no-history --shallow
   cd src && python3 tools/update_pgo_profiles.py --target=mac-arm update --gs-url-base=chromium-optimization-profiles/pgo_profiles) > fetch-mac.log 2>&1
  # What CEF's build files do not expect: macOS as the target of another system.
  patch -p1 -R -s -f --dry-run -d chromium/src/cef < "$here/mac-cross.patch" > /dev/null || patch -p1 -d chromium/src/cef < "$here/mac-cross.patch"
  say "fetch for macOS done"
}
compile_mac() {
  export DEPOT_TOOLS_UPDATE=0 GN_OUT_CONFIGS=Release_GN_arm64 GN_DEFINES="${GN_DEFINES/use_sysroot=true/use_system_xcode=false enable_dsyms=false}"
  local out=out/Release_GN_arm64_mac code=0
  mkdir -p chromium/src/$out
  # An update of the source clears build/, so the SDK waits next to it, in mac-sdk/.
  local sdk=chromium/src/build/mac_files/xcode_binaries
  [ -e $sdk ] || { [ -d mac-sdk/Contents ] || { say "no macOS SDK in $PWD/mac-sdk"; return 1; }; mkdir -p "${sdk%/*}"; cp -a mac-sdk $sdk; }
  # Widevine's checks: the tools that run here would have to have them, too, and cannot.
  { python3 "$here/mac-args.py" chromium/src/cef
    printf '%s\n' 'target_os="mac"' 'enable_cdm_host_verification=false' 'enable_cdm_storage_id=false' 'alternate_cdm_storage_id_key=""'; } > args-mac.gn
  if ! cmp -s args-mac.gn chromium/src/$out/args.gn; then
    say "configure for macOS"; cp args-mac.gn chromium/src/$out/args.gn; (cd chromium/src && gn gen $out) > configure-mac.log 2>&1
  fi
  say "compile for macOS start"
  # On past failures: one run shows them all.
  autoninja ${JOBS:+-j "$JOBS"} -k 0 -C chromium/src/$out cef_framework > compile-mac.log 2>&1 || code=$?
  say "compile for macOS exit $code, free $(df -h --output=avail . | tail -1)"
  return $code
}
case "${1:-all}" in fetch) fetch;; compile) compile;; all) fetch; compile;; fetch-mac) fetch_mac;; compile-mac) compile_mac;; esac
