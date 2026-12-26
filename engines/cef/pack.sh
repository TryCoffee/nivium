#!/bin/bash
# Packs the finished build into dist-fp/ (replacing the last one) for setup-cef.sh.
# `pack.sh mac`: the framework for macOS into mac-dist/, laid out as in CEF's own packages, for cef/own/ on the Mac.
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
(cd chromium/src/cef/tools && python3 make_distrib.py --output-dir="$OLDPWD/dist-fp" --ninja-build --x64-build --minimal --no-symbols --no-docs --no-archive) > distrib.log 2>&1
echo "$PWD"/dist-fp/*; ls -la dist-fp/*/Release/libcef.so; cmp chromium/src/out/Release_GN_x64/libcef.so dist-fp/*/Release/libcef.so && echo "the packed one is the built one"
