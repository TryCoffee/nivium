#!/bin/bash
# Runs inside the build image (Dockerfile.build, see build.sh): builds the browser and its Servo helper once,
# and lays out what every package installs.
#   /src   the source tree (read-only; engines/servo/patched laid out by patch.sh beforehand)
#   /cef   our CEF build: Release/, Resources/, include/ ... (read-only)
#   /ladybird  Ladybird's engine as packaging/ladybird/build.sh lays it out (read-only)
#   /gecko     Gecko as engines/gecko/layout.sh lays it out (read-only)
#   /cargo cargo's downloads, kept between builds
#   /target the build folders, kept between builds
#   /out   gets root/ (the installed tree, under /usr), debug/ and needed.txt (the libraries it needs)
set -euo pipefail
export CARGO_HOME=/cargo CEF_PATH=/tmp/cef
mkdir -p "$CEF_PATH"
ln -sf /cef/Release/* /cef/Resources/* /cef/include /cef/cmake /cef/libcef_dll /cef/CMakeLists.txt "$CEF_PATH/"
# The version the cef crate asks for, whatever this one is: newer ones still offer its API (as setup-cef.sh).
printf '{"type":"minimal","name":"cef_binary_158.0.7","sha1":""}\n' > "$CEF_PATH/archive.json"

cd /src
CARGO_TARGET_DIR=/target/ui nice cargo build --release --locked
CARGO_TARGET_DIR=/target/servo nice cargo build --release --locked --manifest-path engines/servo/Cargo.toml

root=/out/root; lib=$root/usr/lib/nivium
rm -rf /out/root /out/debug; mkdir -p "$lib/locales" /out/debug "$root/usr/bin"
# The programs, without their debug information; that goes into debug/, found by its build id.
for p in /target/ui/release/browser /target/servo/release/browser-servo; do
    name=$(basename "$p")
    objcopy --only-keep-debug --compress-debug-sections=zstd "$p" "/out/debug/$name.debug"
    objcopy --strip-debug --strip-unneeded --add-gnu-debuglink="/out/debug/$name.debug" "$p" "$lib/$name"
done
# Chromium's engine as our CEF build has it. Its function names (half of its size) go into debug/ as well.
objcopy --only-keep-debug /cef/Release/libcef.so /out/debug/libcef.so.debug
objcopy --strip-unneeded --add-gnu-debuglink=/out/debug/libcef.so.debug /cef/Release/libcef.so "$lib/libcef.so"
cp /cef/Release/{libvk_swiftshader.so,libvulkan.so.1,vk_swiftshader_icd.json,v8_context_snapshot.bin,chrome-sandbox} "$lib/"
strip --strip-unneeded "$lib/libvk_swiftshader.so" "$lib/libvulkan.so.1" "$lib/chrome-sandbox"
cp /cef/Resources/{icudtl.dat,resources.pak,chrome_100_percent.pak,chrome_200_percent.pak} "$lib/"
cp /cef/Resources/locales/*.pak "$lib/locales/"
chmod 755 "$lib"/browser "$lib"/browser-servo "$lib"/*.so* "$lib"/chrome-sandbox
chmod 644 "$lib"/*.json "$lib"/*.bin "$lib"/*.dat "$lib"/*.pak "$lib"/locales/*.pak
ln -s ../lib/nivium/browser "$root/usr/bin/nivium"

# Ladybird, with the libraries of its own; the browser looks for its helper beside itself.
cp -a /ladybird "$lib/ladybird"
ln -s ladybird/bin/browser-ladybird "$lib/browser-ladybird"
# Gecko, likewise; Mozilla's files as they are.
cp -a /gecko "$lib/gecko"; rm -r "$lib/gecko/LICENSES.html" "$lib/gecko/parts"
ln -s gecko/browser-gecko "$lib/browser-gecko"

# Desktop entry, icons, AppStream metadata.
share=$root/usr/share; id=org.nivium.Nivium
install -Dm644 packaging/linux/$id.desktop "$share/applications/$id.desktop"
install -Dm644 packaging/linux/$id.metainfo.xml "$share/metainfo/$id.metainfo.xml"
install -Dm644 docs/images/icon.svg "$share/icons/hicolor/scalable/apps/$id.svg"
for s in 16 24 32 48 64 128 256 512; do
    mkdir -p "$share/icons/hicolor/${s}x$s/apps"
    rsvg-convert -w $s -h $s docs/images/icon.svg -o "$share/icons/hicolor/${s}x$s/apps/$id.png"
done
desktop-file-validate "$share/applications/$id.desktop"
appstreamcli validate --no-net --pedantic "$share/metainfo/$id.metainfo.xml" || appstreamcli validate --no-net "$share/metainfo/$id.metainfo.xml"

# The licences: ours, CEF's (BSD-3-Clause) and Chromium's third-party ones.
mkdir -p /out/licenses
cp LICENSE /out/licenses/LICENSE
cp /cef/LICENSE.txt /out/licenses/CEF-LICENSE.txt
cp /cef/CREDITS.html /out/licenses/CHROMIUM-CREDITS.html
# Ladybird's (BSD-2-Clause) with those of what it is built of, and Qt's (LGPL-3.0), which comes with it.
cp /src/packaging/ladybird/LICENSES-Qt.txt /out/licenses/QT-LICENSE.txt
cp "$lib/ladybird/LICENSES.txt" /out/licenses/LADYBIRD-CREDITS.txt
# Gecko's (MPL-2.0), and where its source is.
cp /gecko/LICENSES.html /out/licenses/GECKO-LICENSES.html
sed "s/@VERSION@/$(cat /gecko/VERSION)/g" /src/engines/gecko/SOURCE.txt > /out/licenses/GECKO-SOURCE.txt

# The libraries the programs need from the system: all but our own and the C library's loader. Gecko's count for Gecko
# alone: it brings some (NSS) under the same names as those of the system that Chromium's engine needs.
needs() {   # FOLDER [FOLDER to leave out]
    find "$1" -path "${2:--}" -prune -o -type f \( -name '*.so*' -o -perm -u+x \) -exec sh -c 'file -b "$1" | grep -q ELF && readelf -d "$1"' _ {} \; \
        | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort -u | grep -vxFf <(find "$1" -path "${2:--}" -prune -o -name '*.so*' -printf '%f\n')
}
needs "$lib/gecko" > /out/needed-gecko.txt
needs "$lib" "$lib/gecko" | sort -u - /out/needed-gecko.txt > /out/needed.txt
# Those we bring ourselves, for all but Gecko.
find "$lib" -path "$lib/gecko" -prune -o -name '*.so*' -printf '%f\n' | sort -u > /out/bundled.txt
# The oldest C library the programs run on.
for f in "$lib"/browser "$lib"/browser-servo "$lib"/*.so* "$lib"/ladybird/{bin,libexec}/* "$lib"/ladybird/lib/*.so* "$lib"/gecko/engine/{firefox-bin,*.so}; do
    [ -f "$f" ] || continue
    echo "$(basename "$f") $(objdump -T "$f" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
done > /out/glibc.txt
cat /out/glibc.txt
