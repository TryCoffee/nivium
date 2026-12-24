#!/bin/bash
# Makes one package of what build-in-container.sh laid out (/out/build), in a container of its system:
#   package.sh deb|rpm|pkg|appimage
# VERSION comes in the environment; /src is the source tree, /out the output folder, /tools (AppImage only)
# appimagetool and its runtime.
set -euo pipefail
fmt=$1; v=$VERSION
tree=/out/build/root; lic=/out/build/licenses
work=$(mktemp -d); trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
summary="A fast, private web browser where you choose the engine, site by site"
maintainer="TryCoffee <108859537+TryCoffee@users.noreply.github.com>"
url=https://github.com/TryCoffee/the-browser
id=io.github.trycoffee.TheBrowser

case $fmt in
deb)
    d=$work/the-browser
    cp -a "$tree" "$d"
    doc=$d/usr/share/doc/the-browser
    mkdir -p "$doc" "$d/DEBIAN"
    cp "$lic"/* "$doc/"
    sed "s/@YEAR@/$(date +%Y)/" /src/packaging/linux/copyright > "$doc/copyright"
    # Chromium's sandbox helper, as Chrome's own package installs it: it is used where user namespaces are not
    # allowed.
    chmod 4755 "$d/usr/lib/the-browser/chrome-sandbox"
    # The packages with the libraries the programs need, as Debian's own tools see it.
    mkdir -p "$work/debian"; printf 'Source: the-browser\n\nPackage: the-browser\nArchitecture: amd64\n' > "$work/debian/control"
    deps=$(cd "$work" && dpkg-shlibdeps -O --ignore-missing-info -l"$d/usr/lib/the-browser" -l"$d/usr/lib/the-browser/ladybird/lib" \
        $(find "$d/usr/lib/the-browser" -type f \( -name 'browser*' -o -name '*.so*' -o -name chrome-sandbox -o -path '*/ladybird/libexec/*' \) -printf '-e%p ') 2>"$work/shlibdeps.log" \
        | sed -n 's/^shlibs:Depends=//p') || { grep -v ': warning:' "$work/shlibdeps.log" >&2; exit 1; }
    cat > "$d/DEBIAN/control" <<EOF
Package: the-browser
Version: $v
Architecture: amd64
Maintainer: $maintainer
Installed-Size: $(du -sk --exclude=DEBIAN "$d" | cut -f1)
Depends: $deps
Recommends: gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, xdg-utils
Section: web
Priority: optional
Homepage: $url
Description: $summary
 Chromium for the sites that need it, Servo or Ladybird where you prefer them, chosen per site;
 ads and trackers blocked before they load. For Linux with a Wayland desktop.
EOF
    dpkg-deb --root-owner-group -Zzstd -z19 --build "$d" "/out/the-browser_${v}_amd64.deb"
    ;;
rpm)
    top=$work/rpm
    mkdir -p "$top"/{SPECS,BUILD,RPMS,SOURCES}
    # Every file by name, the sandbox helper setuid root (see deb).
    (cd "$tree" && find . -mindepth 1 \( -type f -o -type l \) | sed 's,^\.,,' | sort) \
        | sed 's,^/usr/lib/the-browser/chrome-sandbox$,%attr(4755\,root\,root) &,' > "$top/files"
    (cd "$tree" && find ./usr/lib/the-browser -type d | sed 's,^\.,%dir ,') >> "$top/files"
    for f in "$lic"/*; do echo "%license /usr/share/licenses/the-browser/$(basename "$f")" >> "$top/files"; done
    rpmbuild -bb --quiet --define "_topdir $top" --define "version_ $v" --define "tree $tree" --define "licenses $lic" \
        --define "files_list $top/files" \
        --define "bundled ^($(sed 's/[.+]/\\&/g' /out/build/bundled.txt | paste -sd'|'))" /src/packaging/linux/the-browser.spec
    cp "$top"/RPMS/x86_64/*.rpm /out/
    ;;
pkg)
    # makepkg runs as "builder" in /pkg; the packages for the libraries from pacman's file lists. -d: they need not be
    # installed here.
    pacman -Fy --noconfirm > /dev/null
    deps=$(while read -r so; do pacman -Fq "/usr/lib/$so" | head -1 | cut -d/ -f2; done < /out/build/needed.txt | sort -u | tr '\n' ' ')
    mkdir -p "$work/pkg"
    tar -C /out/build -cf "$work/pkg/the-browser-$v-root.tar" root licenses
    sed -e "s/^pkgver=.*/pkgver=$v/" -e "s/^depends=.*/depends=($deps)/" /src/packaging/arch/PKGBUILD > "$work/pkg/PKGBUILD"
    chown -R builder "$work"
    # As small as the .deb and the .rpm (makepkg's default level is quick, not small).
    echo 'COMPRESSZST=(zstd -c -T0 -19 -)' >> /etc/makepkg.conf
    su builder -c "cd '$work/pkg' && makepkg -f -d --noconfirm --skipinteg" > "$work/makepkg.log" 2>&1 || { cat "$work/makepkg.log"; exit 1; }
    install -o "${OWNER%:*}" -g "${OWNER#*:}" -m 644 "$work"/pkg/the-browser-"$v"-*.pkg.tar.zst /out/
    ;;
appimage)
    # Everything under usr/, as installed, but the setuid helper: an AppImage cannot have one, Chromium uses
    # user namespaces there.
    a=$work/AppDir
    cp -a "$tree" "$a"
    rm "$a/usr/lib/the-browser/chrome-sandbox"
    cp "$a/usr/share/applications/$id.desktop" "$a/$id.desktop"
    cp "$a/usr/share/icons/hicolor/scalable/apps/$id.svg" "$a/$id.svg"
    cp "$a/usr/share/icons/hicolor/256x256/apps/$id.png" "$a/.DirIcon"
    mkdir -p "$a/usr/share/licenses/the-browser"; cp "$lic"/* "$a/usr/share/licenses/the-browser/"
    cat > "$a/AppRun" <<'EOF'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/lib/the-browser/browser" "$@"
EOF
    chmod 755 "$a/AppRun"
    name=The_Browser-$v-x86_64.AppImage
    cd "$work"
    ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 /tools/appimagetool --no-appstream --runtime-file /tools/runtime \
        -u "gh-releases-zsync|TryCoffee|the-browser|latest|The_Browser-*-x86_64.AppImage.zsync" "$a" "$name"
    cp "$name" "$name.zsync" /out/
    ;;
*) echo "usage: $0 deb|rpm|pkg|appimage" >&2; exit 64 ;;
esac
