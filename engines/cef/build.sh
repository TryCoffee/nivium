#!/bin/bash
# Our own CEF build (branch 8195 = Chromium 160), with H.264/AAC, Chrome's PGO profiles, our protection
# from fingerprinting and what lets a tab sleep (both in fingerprint.patch), and function names kept. usage: build.sh fetch | compile | all. Run it through start.sh, which puts it in a
# background service. For Windows, after `fetch`, also on Linux: build.sh fetch-win | compile-win (Microsoft's files are
# downloaded from Microsoft, win-sdk.sh). For macOS (Apple's chips), likewise: build.sh fetch-mac | compile-mac; the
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
targets() {   # for which systems the source is fetched
  grep -q target_os chromium/.gclient || echo >> chromium/.gclient   # CEF's tool leaves the last line open
  sed -i '/^target_os/d' chromium/.gclient
  echo "target_os = ['linux', 'mac', 'win']" >> chromium/.gclient
}
fetch_mac() {
  export DEPOT_TOOLS_UPDATE=0
  say "fetch for macOS"
  targets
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
  # Widevine's checks: the tools that run here would have to have them, too, and cannot. And without them, there is no use
  # for RLZ, by which Google counts who brought it a user.
  { python3 "$here/cross-args.py" chromium/src/cef mac
    printf '%s\n' 'target_os="mac"' 'enable_cdm_host_verification=false' 'enable_cdm_storage_id=false' 'alternate_cdm_storage_id_key=""' 'enable_rlz=false'; } > args-mac.gn
  if ! cmp -s args-mac.gn chromium/src/$out/args.gn; then
    say "configure for macOS"; cp args-mac.gn chromium/src/$out/args.gn; (cd chromium/src && gn gen $out) > configure-mac.log 2>&1
  fi
  say "compile for macOS start"
  # On past failures: one run shows them all.
  autoninja ${JOBS:+-j "$JOBS"} -k 0 -C chromium/src/$out cef_framework > compile-mac.log 2>&1 || code=$?
  say "compile for macOS exit $code, free $(df -h --output=avail . | tail -1)"
  return $code
}
fetch_win() {
  export DEPOT_TOOLS_UPDATE=0 DEPOT_TOOLS_WIN_TOOLCHAIN=0
  say "fetch for Windows"
  targets
  (cd chromium && gclient sync --nohooks --no-history --shallow
   python3 src/third_party/depot_tools/download_from_google_storage.py --no_resume --bucket chromium-browser-clang/rc \
     -s src/build/toolchain/win/rc/linux64/rc.sha1
   cd src && python3 tools/update_pgo_profiles.py --target=win64 update --gs-url-base=chromium-optimization-profiles/pgo_profiles) > fetch-win.log 2>&1
  [ -d win-sdk ] || "$here/win-sdk.sh" "$PWD/win-sdk"
  patch -p1 -R -s -f --dry-run -d chromium/src/cef < "$here/mac-cross.patch" > /dev/null || patch -p1 -d chromium/src/cef < "$here/mac-cross.patch"
  patch -p1 -R -s -f --dry-run -d chromium/src < "$here/win-cross.patch" > /dev/null || patch -p1 -d chromium/src < "$here/win-cross.patch"
  say "fetch for Windows done"
}
compile_win() {
  export DEPOT_TOOLS_UPDATE=0 GN_OUT_CONFIGS=Release_GN_x64 GYP_MSVS_VERSION=2026 GN_DEFINES="${GN_DEFINES/use_sysroot=true/}"
  local out=out/Release_GN_x64_win code=0 sdk=$PWD/win-sdk
  mkdir -p chromium/src/$out
  # Where our copy of Microsoft's files is, as Chromium's own tool would write it.
  printf '{"path": "%s", "version": "2026", "win_sdk": "%s", "wdk": "", "runtime_dirs": ["%s", "%s", "%s"]}\n' \
    "$sdk" "$sdk/Windows Kits/10" "$sdk/runtime/x64" "$sdk/runtime/x86" "$sdk/runtime/arm64" > chromium/src/build/win_toolchain.json
  { python3 "$here/cross-args.py" chromium/src/cef windows
    printf '%s\n' 'target_os="win"' 'enable_cdm_host_verification=false' 'enable_cdm_storage_id=false' 'alternate_cdm_storage_id_key=""' 'enable_rlz=false'; } > args-win.gn
  if ! cmp -s args-win.gn chromium/src/$out/args.gn || [ ! -f chromium/src/$out/build.ninja ]; then
    say "configure for Windows"; cp args-win.gn chromium/src/$out/args.gn; (cd chromium/src && gn gen $out) > configure-win.log 2>&1
  fi
  say "compile for Windows start"
  autoninja ${JOBS:+-j "$JOBS"} -k 0 -C chromium/src/$out libcef bootstrap > compile-win.log 2>&1 || code=$?
  say "compile for Windows exit $code, free $(df -h --output=avail . | tail -1)"
  return $code
}
case "${1:-all}" in fetch) fetch;; compile) compile;; all) fetch; compile;; fetch-mac) fetch_mac;; compile-mac) compile_mac;;
  fetch-win) fetch_win;; compile-win) compile_win;; esac
