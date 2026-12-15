#!/bin/bash
# Packs the finished build into dist-fp/ (replacing the last one) for setup-cef.sh.
set -euo pipefail
cd "${CEF_BUILD:-$(dirname "$(realpath "$0")")/../../../cef-build}"; export DEPOT_TOOLS_UPDATE=0 PATH="$PWD/depot_tools:$PATH"
(cd chromium/src/cef/tools && python3 make_distrib.py --output-dir="$OLDPWD/dist-fp" --ninja-build --x64-build --minimal --no-symbols --no-docs --no-archive) > distrib.log 2>&1
echo "$PWD"/dist-fp/*; ls -la dist-fp/*/Release/libcef.so; cmp chromium/src/out/Release_GN_x64/libcef.so dist-fp/*/Release/libcef.so && echo "the packed one is the built one"
