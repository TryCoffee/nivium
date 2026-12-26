#!/bin/bash
# Builds Nivium's Linux packages:
#   packaging/linux/build.sh [arch|debian|fedora|appimage|all] [OUTDIR]
# The browser and its Servo helper are compiled once, in a Debian 13 container (the oldest C library of the
# systems the packages are for), and the same files go into every package. OUTDIR (default dist/) gets the
# packages, nivium-VERSION-debug.tar.zst (the programs' debug data) and build/ (the laid-out tree).
# Needs docker and our own CEF build: CEF=DIR (default: the one ./cef points to, see setup-cef.sh).
# The images (nivium-build, -arch, -fedora) are built on first use; cargo's downloads and the build
# folders stay in target-pkg/ for the next time.
set -euo pipefail
what=${1:-all}
case $what in arch|debian|fedora|appimage|all) ;; *) echo "usage: $0 [arch|debian|fedora|appimage|all] [outdir]" >&2; exit 64 ;; esac
root=$(cd "$(dirname "$0")/../.." && pwd)
here=$root/packaging/linux
out=$(mkdir -p "${2:-$root/dist}" && cd "${2:-$root/dist}" && pwd)
cef=${CEF:-$(dirname "$(dirname "$(readlink -f "$root/cef/libcef.so")")")}
[ -f "$cef/Release/libcef.so" ] && [ -d "$cef/Resources" ] || { echo "no CEF build at $cef (set CEF=DIR)" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/ui/Cargo.toml" | head -1)
[ -n "$version" ] || { echo "no version in ui/Cargo.toml" >&2; exit 1; }
user="$(id -u):$(id -g)"
# The user plays games on this computer: nothing heavy starts during one.
no_game() { while pgrep -f '[W]in64-Shipping|[e]asyanticheat|[s]team_app' > /dev/null; do echo "a game is running, waiting" >&2; sleep 30; done; }
image() { no_game; docker build -q --network host -t "nivium-$1" -f "$here/Dockerfile.$1" "$here" > /dev/null; }

# The programs, once; build/root is the tree all packages install.
compile() {
    "$root/engines/servo/patch.sh"
    image build
    mkdir -p "$root/target-pkg/cargo" "$root/target-pkg/build" "$out/build"
    # Ladybird, unless a built one is named (LADYBIRD=DIR).
    ladybird=${LADYBIRD:-}
    if [ -z "$ladybird" ]; then
        no_game
        "$root/packaging/ladybird/build.sh" "$root/target-pkg/ladybird/out"
        ladybird=$root/target-pkg/ladybird/out/ladybird
    fi
    [ -x "$ladybird/bin/browser-ladybird" ] || { echo "no Ladybird build at $ladybird" >&2; exit 1; }
    # Gecko: Mozilla's own build, with our layer.
    "$root/engines/gecko/layout.sh" "$root/target-pkg/gecko/laid-out"
    no_game
    docker run --rm --network host --user "$user" -e HOME=/tmp -v "$ladybird:/ladybird:ro" -v "$root/target-pkg/gecko/laid-out:/gecko:ro" \
        -v "$root:/src:ro" -v "$cef:/cef:ro" -v "$root/target-pkg/cargo:/cargo" -v "$root/target-pkg/build:/target" -v "$out/build:/out" \
        nivium-build bash /src/packaging/linux/build-in-container.sh
    tar -C "$out/build/debug" --zstd -cf "$out/nivium-$version-debug.tar.zst" .
}

# Each package from build/root, in a container of its own system (their tools also say what it needs).
debian() {
    no_game
    docker run --rm --network none --user "$user" -e HOME=/tmp -e VERSION="$version" \
        -v "$root:/src:ro" -v "$out:/out" nivium-build bash /src/packaging/linux/package.sh deb
}
fedora() {
    image fedora
    docker run --rm --network none --user "$user" -e HOME=/tmp -e VERSION="$version" \
        -v "$root:/src:ro" -v "$out:/out" nivium-fedora bash /src/packaging/linux/package.sh rpm
}
arch() {
    image arch
    # makepkg runs as "builder"; pacman's file lists say which packages have the libraries (needs the network).
    docker run --rm --network host -e OWNER="$user" -e VERSION="$version" \
        -v "$root:/src:ro" -v "$out:/out" nivium-arch bash /src/packaging/linux/package.sh pkg
}
appimage() {
    no_game
    docker run --rm --network none --user "$user" -e HOME=/tmp -e VERSION="$version" \
        -v "$root:/src:ro" -v "$out:/out" -v "$root/target-pkg/tools:/tools:ro" nivium-build bash /src/packaging/linux/package.sh appimage
}

# appimagetool and its runtime, pinned, from their official releases.
tools() {
    local t=$root/target-pkg/tools
    mkdir -p "$t"
    fetch() {   # NAME URL SHA256
        [ -f "$t/$1" ] && echo "$3  $t/$1" | sha256sum --status -c && return
        curl -fsSLo "$t/$1.part" "$2"
        echo "$3  $t/$1.part" | sha256sum --status -c || { echo "$1: wrong SHA-256" >&2; rm -f "$t/$1.part"; exit 1; }
        mv "$t/$1.part" "$t/$1"; chmod 755 "$t/$1"
    }
    fetch appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
        ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    fetch runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
        2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
}

compile
case $what in
all) debian; fedora; arch; tools; appimage ;;
appimage) tools; appimage ;;
*) "$what" ;;
esac
ls -l "$out"
