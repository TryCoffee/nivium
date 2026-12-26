#!/bin/sh
# Installs a built package on a fresh container of its system and starts the browser in an invisible desktop:
#   packaging/linux/smoke-test.sh debian|fedora|arch PACKAGE [OUTDIR]
#   packaging/linux/smoke-test.sh debian|fedora|arch APPIMAGE NATIVE-PACKAGE [OUTDIR]
# With a package: its package manager installs it and what it needs; no library is missing; the sandbox
# helper is setuid root; desktop entry, icons and metadata are in place; the browser starts in a headless sway
# (software rendering) and opens its window with the app id of its desktop entry (Chromium needs a GPU, which the
# container has not: see desktop-test.sh); each of the other engines opens a page;
# screenshots OUTDIR/run-DISTRO-*.png; removing the package removes its
# files.
# With an AppImage: the native package brings what it needs and goes again, then the AppImage (extracted:
# no FUSE in a container) must start the same way.
# The containers need the network for their packages.
set -eu
distro=${1:-}; pkg=${2:-}
[ -f "$pkg" ] || { echo "usage: $0 debian|fedora|arch PACKAGE|APPIMAGE NATIVE [outdir]" >&2; exit 64; }
appimage=; case $pkg in *.AppImage) appimage=$(basename "$pkg"); native=${3:?the native package}; shift ;; *) native=$pkg ;; esac
dir() { cd "$(dirname "$1")" && pwd; }
[ "$(dir "$pkg")" = "$(dir "$native")" ] || { echo "the AppImage and the package must be in one folder" >&2; exit 64; }
pkgdir=$(dir "$native"); name=$(basename "$native")
out=$(mkdir -p "${3:-$pkgdir}" && cd "${3:-$pkgdir}" && pwd)
# The desktop for the test: sway on its own, without a GPU, and a font.
case $distro in
debian) image=debian:trixie
        install="apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq sway grim mesa-vulkan-drivers libgl1-mesa-dri fonts-dejavu-core desktop-file-utils /pkg/$name"
        remove="apt-get remove -y -qq nivium" ;;
fedora) image=fedora:45
        install="dnf -y -q install util-linux procps-ng sway grim mesa-dri-drivers mesa-vulkan-drivers dejavu-sans-fonts desktop-file-utils /pkg/$name"
        remove="dnf -y -q remove nivium" ;;
arch)   image=archlinux:latest
        install="pacman -Syu --noconfirm -q sway grim mesa vulkan-swrast ttf-dejavu desktop-file-utils && pacman -U --noconfirm /pkg/$name"
        remove="pacman -R --noconfirm nivium" ;;
*) echo "unknown distribution $distro" >&2; exit 64 ;;
esac
tag=$distro; [ -n "$appimage" ] && tag=$distro-appimage
# --network host: no bridge needed (works without the veth module).
docker run --rm --network host -v "$pkgdir:/pkg:ro" -v "$out:/out" -e OWNER="$(id -u):$(id -g)" \
    -e TAG="$tag" -e APPIMAGE_FILE="$appimage" "$image" sh -euc "
$install >/tmp/install.log 2>&1 || { tail -30 /tmp/install.log; exit 1; }
fail=0
ok() { echo \"PASS  \$1\"; }
bad() { echo \"FAIL  \$1\"; fail=1; }
lib=/usr/lib/nivium; id=org.nivium.Nivium
if [ -n \"\$APPIMAGE_FILE\" ]; then
    $remove >/dev/null 2>&1 || rpm -e --nodeps nivium
    [ ! -e \$lib ] && ok 'the package is gone, what it needed stays' || bad 'package not removed'
    useradd -m tester
    cp /pkg/\$APPIMAGE_FILE /home/tester/app.AppImage; chmod 755 /home/tester/app.AppImage
    run='/home/tester/app.AppImage --appimage-extract-and-run'
else
    missing=\$(for f in \$lib/browser \$lib/browser-servo \$lib/*.so* \$lib/ladybird/bin/* \$lib/ladybird/libexec/* \$lib/ladybird/lib/*.so*; do [ -f \$f ] || continue; ldd \$f | grep 'not found' | sed \"s,^,\$f: ,\"; done
        # Gecko opens its own ones by itself; the system's must be there.
        for f in \$lib/gecko/engine/firefox-bin \$lib/gecko/engine/*.so; do LD_LIBRARY_PATH=\$lib/gecko/engine ldd \$f | grep 'not found' | sed \"s,^,\$f: ,\"; done)
    [ -z \"\$missing\" ] && ok 'no library missing' || bad \"missing libraries: \$missing\"
    [ \"\$(stat -c '%a %U' \$lib/chrome-sandbox)\" = '4755 root' ] && ok 'chrome-sandbox is setuid root' || bad \"chrome-sandbox: \$(stat -c '%a %U' \$lib/chrome-sandbox)\"
    [ \"\$(readlink -f /usr/bin/nivium)\" = \$lib/browser ] && ok '/usr/bin/nivium' || bad '/usr/bin/nivium'
    desktop-file-validate /usr/share/applications/\$id.desktop && ok 'desktop entry valid' || bad 'desktop entry'
    [ -f /usr/share/icons/hicolor/scalable/apps/\$id.svg ] && [ -f /usr/share/icons/hicolor/512x512/apps/\$id.png ] && [ -f /usr/share/metainfo/\$id.metainfo.xml ] \
        && ok 'icons and metadata' || bad 'icons or metadata'
    ls /usr/share/licenses/nivium/LICENSE /usr/share/doc/nivium/copyright 2>/dev/null | grep -q . && ok 'licences' || bad 'licences'
    useradd -m tester
    run=nivium
fi
# The desktop, then the browser in it, as a user: Chromium does not run as root. run.sh NAME ADDRESS [ENGINE]
cat > /tmp/run.sh <<EOF
export XDG_RUNTIME_DIR=/tmp/rt-\\\$1 HOME=/home/tester WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
mkdir -p -m 700 \\\$XDG_RUNTIME_DIR; mkdir -p \\\$HOME/.config/browser
[ -z \"\\\$3\" ] || echo \"default_engine = '\\\$3'\" > \\\$HOME/.config/browser/settings.toml
/tmp/sway -c /dev/null > /tmp/sway.log 2>&1 &
for i in \\\$(seq 50); do [ -S \\\$XDG_RUNTIME_DIR/wayland-1 ] && break; sleep .2; done
export WAYLAND_DISPLAY=wayland-1 SWAYSOCK=\\\$(ls \\\$XDG_RUNTIME_DIR/sway-ipc.*.sock)
swaymsg 'output HEADLESS-1 mode 1600x1000' > /dev/null
\$run \\\$2 > /tmp/browser.log 2>&1 &
for i in \\\$(seq 25); do sleep 1; swaymsg -t get_tree > /tmp/tree.json; [ -n \"\\\$3\" ] && grep -q '\"name\": \"Nivium: ' /tmp/tree.json && break; done
[ -z \"\\\$3\" ] || sleep 3
grim /tmp/shot-\\\$1.png 2>/dev/null || true
ps -eo args > /tmp/ps.txt
swaymsg exit > /dev/null 2>&1 || true
EOF
# Arch's sway has file capabilities, which a container does not grant: a copy has none.
cp \$(command -v sway) /tmp/sway
chown tester /tmp/run.sh; runuser -u tester -- sh /tmp/run.sh first about:blank ''
grep -q \"\\\"app_id\\\": \\\"\$id\\\"\" /tmp/tree.json && ok \"its window, app id \$id\" || { bad 'no window with its app id'; tail -8 /tmp/sway.log; tail -8 /tmp/browser.log; }
grep -q '\"name\": \"about:blank - Nivium\"' /tmp/tree.json && ok 'window title' || bad 'window title'
# Chromium needs a GPU (buffers it hands to the desktop), which a container has not: it must say so and no
# more. desktop-test.sh runs it with one.
if grep -q 'Chromium is not available: the desktop cannot take GPU buffers' /tmp/browser.log; then
    ok 'without a GPU: Chromium says it is not available, the rest runs'
else
    grep -qE '^/[^ ]*/nivium/browser .*--type=zygote' /tmp/ps.txt && ok \"Chromium's processes run\" || { bad 'Chromium'; grep -i chromium /tmp/browser.log | head -3; }
fi
# The other engines need none: each opens our site.
for engine in Gecko Ladybird Servo; do
    sleep 1; runuser -u tester -- sh /tmp/run.sh \$engine https://nivium.org \$engine
    grep -q '\"name\": \"Nivium: .* - Nivium\"' /tmp/tree.json && ok \"\$engine opens a page\" || { bad \"\$engine\"; tail -8 /tmp/browser.log; }
done
for shot in /tmp/shot-*.png; do
    name=\${shot#/tmp/shot-}; [ -s \$shot ] && install -o \"\${OWNER%:*}\" -g \"\${OWNER#*:}\" -m 644 \$shot /out/run-\$TAG-\$name
done
if [ -z \"\$APPIMAGE_FILE\" ]; then
    $remove >/tmp/remove.log 2>&1 || { tail -20 /tmp/remove.log; bad 'package removal'; }
    [ ! -e /usr/bin/nivium ] && [ ! -e \$lib ] && ok 'removal removes it all' || bad 'files left after removal'
fi
exit \$fail
"
