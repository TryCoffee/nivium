#!/bin/bash
# Runs inside the image (see build.sh): builds the fork and lays out what the packages ship of it.
#   /work  the checkout and its build, kept between builds
#   /out   gets ladybird/ (bin/browser-ladybird, libexec/, lib/, share/)
set -euo pipefail
commit=$1
export HOME=/work/home PATH=$CARGO_HOME/bin:/opt/qt/6.10.3/gcc_64/bin:$PATH CMAKE_PREFIX_PATH=/opt/qt/6.10.3/gcc_64
mkdir -p "$HOME"
if [ ! -d /work/src/.git ]; then
    git init -q /work/src && git -C /work/src remote add origin https://github.com/TryCoffee/ladybird.git
fi
git -C /work/src fetch -q --depth 1 origin "$commit"
git -C /work/src checkout -q "$commit"
cd /work/src
python3 Meta/ladybird.py build --cc clang-22 --cxx clang++-22
rm -rf /out/ladybird
# The sources of the LGPL libraries it ships (not Qt's: LICENSES-Qt.txt points to them), to go with a release.
python3 Meta/generate-licenses.py --source-dir /work/src --vcpkg-installed-dir Build/release/vcpkg_installed \
    --vcpkg-triplet x64-linux-dynamic --vcpkg-root Build/vcpkg-release --third-party-sources /out/ladybird-third-party-sources.tar
cmake --install Build/release --prefix /out/ladybird --component ladybird_Runtime --strip
cp Build/release/LICENSES.txt /out/ladybird/
cd /out/ladybird
# Ladybird's own window and its driver are not shipped: the browser starts only its helper.
rm -rf bin/ladybird bin/WebDriver bin/ladybird-driver share/applications share/metainfo share/icons
# Qt: its libraries, and the parts it loads by name. They find one another beside them.
qt=/opt/qt/6.10.3/gcc_64
mkdir -p plugins/platforms
cp "$qt"/plugins/platforms/libqwayland*.so plugins/platforms/
for kind in wayland-shell-integration wayland-graphics-integration-client; do cp -r "$qt/plugins/$kind" plugins/; done
needed() { LD_LIBRARY_PATH=lib:$qt/lib ldd bin/* libexec/* lib/*.so* plugins/*/*.so 2>/dev/null; }
needed | awk -v qt="$qt/lib/" 'index($3, qt) == 1 { print $3 }' | sort -u | while read -r library; do cp -L "$library" lib/; done
for plugin in plugins/*/*.so; do patchelf --set-rpath '$ORIGIN/../../lib' "$plugin"; done
for library in lib/libQt6* lib/libicu*.so.73; do [ -f "$library" ] && patchelf --set-rpath '$ORIGIN' "$library"; done
printf '[Paths]\nPlugins = ../plugins\n' > bin/qt.conf
cp bin/qt.conf libexec/qt.conf
needed | grep 'not found' && { echo "libraries are missing" >&2; exit 1; }
du -sh .
