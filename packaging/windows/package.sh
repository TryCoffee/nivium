#!/bin/bash
# Nivium for Windows, from a finished build: packaging/windows/package.sh LIBRARY(nivium.dll) CEF_DIR OUT
#   LIBRARY   cargo build --release -p browser --features library --example nivium, for x86_64-pc-windows-msvc
#   CEF_DIR   an unpacked cef_binary_*_windows64_minimal
#   OUT       gets Nivium/ (the program's folder), nivium-VERSION-windows-x86_64.zip and nivium.iss for the installer
# Runs on Linux. Needs node with `resedit` (npm) in the folder it is started in, and zip.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$here/../..
library=$(realpath "$1") cef=$(realpath "$2") out=$(mkdir -p "$3" && realpath "$3")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/ui/Cargo.toml" | head -1)
app=$out/Nivium; rm -rf "$app"; mkdir -p "$app/locales" "$app/licenses"
# The program is a library; CEF's own starter loads it and locks in the page processes.
node "$here/brand.mjs" "$cef/Release/bootstrap.exe" "$here/nivium.ico" "$version" "$app/Nivium.exe"
cp "$library" "$app/Nivium.dll"
# It names the folders it was compiled in, for messages about failures: x's for the builder's name, as many as it has letters.
LC_ALL=C perl -pi -e 'BEGIN { ($as = $ENV{HOME}) =~ s#([^/]+)$#"x" x length($1)#e } s#\Q$ENV{HOME}\E/#$as/#g' "$app/Nivium.dll"
! grep -qaF "$HOME/" "$app/Nivium.dll"
cp "$cef"/Release/{libcef,chrome_elf,d3dcompiler_47,dxcompiler,vk_swiftshader,vulkan-1}.dll "$cef"/Release/{v8_context_snapshot.bin,vk_swiftshader_icd.json} "$app/"
for f in dxil libEGL libGLESv2; do [ ! -f "$cef/Release/$f.dll" ] || cp "$cef/Release/$f.dll" "$app/"; done
cp "$cef"/Resources/{icudtl.dat,resources.pak,chrome_100_percent.pak,chrome_200_percent.pak} "$app/"
cp "$cef"/Resources/locales/*.pak "$app/locales/"
cp "$root/LICENSE" "$app/licenses/Nivium.txt"; cp "$cef/LICENSE.txt" "$app/licenses/CEF.txt"; cp "$cef/CREDITS.html" "$app/licenses/Chromium.html"
cp "$here/nivium.iss" "$here/nivium.ico" "$out/"
rm -f "$out/nivium-$version-windows-x86_64.zip"; (cd "$out" && zip -q -r -9 "nivium-$version-windows-x86_64.zip" Nivium)
ls -la "$out"; du -sh "$app"
