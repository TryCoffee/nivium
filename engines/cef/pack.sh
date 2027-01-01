#!/bin/bash
# Packs the finished build into dist-fp/ (replacing the last one) for setup-cef.sh.
# `pack.sh mac`: the framework for macOS into mac-dist/, laid out as in CEF's own packages, for cef/own/ on the Mac.
# `pack.sh win`: the libraries for Windows into win-dist/, as in CEF's own packages.
set -euo pipefail
cd "${CEF_BUILD:-$(dirname "$(realpath "$0")")/../../../cef-build}"; export DEPOT_TOOLS_UPDATE=0 PATH="$PWD/depot_tools:$PATH"
if [ "${1:-}" = mac ]; then
  name="Chromium Embedded Framework"; rm -rf mac-dist; mkdir mac-dist
  cp -a "chromium/src/out/Release_GN_arm64_mac/$name.framework/Versions/A" "mac-dist/$name.framework"
  chromium/src/third_party/llvm-build/Release+Asserts/bin/llvm-nm -gU "mac-dist/$name.framework/$name" 2> /dev/null | grep _cef_set_page_script_source   # ours, not an official one
  # The licences: CEF's, and those of all that Chromium is made of (the list comes with the Linux package; `pack.sh` makes it first).
  cp dist-fp/*/LICENSE.txt dist-fp/*/CREDITS.html mac-dist/
  echo "$PWD/mac-dist"; exit
fi
if [ "${1:-}" = win ]; then
  # CEF's script, told that it is for Windows. The snapshot has another name where it could not be made with the page's
  # own objects in it (V8 does not do that for another system). We do not build the starter for consoles.
  tools=chromium/src/cef/tools; trap 'rm -f "$tools/distrib_win.py"' EXIT
  sed -e "s/^  platform = get_platform(sys.platform)$/  platform = 'windows'/" -e "s/'Release' + build_dir_suffix/&+ '_win'/" -e "s/v8_context_snapshot.bin/snapshot_blob.bin/" -e "/'bootstrapc.exe'/d" \
    $tools/make_distrib.py > $tools/distrib_win.py
  rm -rf win-dist; (cd $tools && python3 distrib_win.py --output-dir="$OLDPWD/win-dist" --ninja-build --x64-build --minimal --no-symbols --no-docs --no-archive) > distrib-win.log 2>&1
  strings -n 8 win-dist/*/Release/libcef.dll | grep cef_set_page_script_source | head -c 200   # ours, not an official one
  echo "$PWD"/win-dist/*; ls -la win-dist/*/Release; exit
fi
rm -rf dist-fp   # a new version has another name; then setup-cef.sh has to be told (the links in cef/)
(cd chromium/src/cef/tools && python3 make_distrib.py --output-dir="$OLDPWD/dist-fp" --ninja-build --x64-build --minimal --no-symbols --no-docs --no-archive) > distrib.log 2>&1
echo "$PWD"/dist-fp/*; ls -la dist-fp/*/Release/libcef.so; cmp chromium/src/out/Release_GN_x64/libcef.so dist-fp/*/Release/libcef.so && echo "the packed one is the built one"
