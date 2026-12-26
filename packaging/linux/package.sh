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
url=https://nivium.org
id=org.nivium.Nivium

case $fmt in
deb)
    d=$work/nivium
    cp -a "$tree" "$d"
    doc=$d/usr/share/doc/nivium
    mkdir -p "$doc" "$d/DEBIAN"
    cp "$lic"/* "$doc/"
    sed "s/@YEAR@/$(date +%Y)/" /src/packaging/linux/copyright > "$doc/copyright"
    # Chromium's sandbox helper, as Chrome's own package installs it: it is used where user namespaces are not
    # allowed.
    chmod 4755 "$d/usr/lib/nivium/chrome-sandbox"
    # The packages with the libraries the programs need, as Debian's own tools see it: Gecko on its own, whose
    # libraries have names that Chromium's engine wants from the system.
    mkdir -p "$work/debian"; printf 'Source: nivium\n\nPackage: nivium\nArchitecture: amd64\n' > "$work/debian/control"
    p=$d/usr/lib/nivium
    asks() {   # -lFOLDER... -- FILE...
        local own=(); while [ "$1" != -- ]; do own+=("$1"); shift; done; shift
        (cd "$work" && dpkg-shlibdeps -O --ignore-missing-info "${own[@]}" "${@/#/-e}") 2>"$work/shlibdeps.log" | sed -n 's/^shlibs:Depends=//p' \
            || { grep -v ': warning:' "$work/shlibdeps.log" >&2; return 1; }
    }
    mapfile -t files < <(find "$p" -path "$p/gecko" -prune -o -type f \( -name 'browser*' -o -name '*.so*' -o -name chrome-sandbox -o -path '*/ladybird/libexec/*' \) -print)
    mapfile -t gecko < <(find "$p/gecko" -type f \( -name '*.so' -o -name firefox-bin \))
    deps=$(asks "-l$p" "-l$p/ladybird/lib" -- "${files[@]}"); more=$(asks "-l$p/gecko/engine" -- "${gecko[@]}")
    [ -n "$deps" ] && [ -n "$more" ] || { echo "no libraries found for the .deb" >&2; exit 1; }
    deps=$(printf '%s, %s' "$deps" "$more" | sed 's/, */\n/g' | sort -u | paste -sd, | sed 's/,/, /g')
    cat > "$d/DEBIAN/control" <<EOF
Package: nivium
Version: $v
Architecture: amd64
Maintainer: $maintainer
Installed-Size: $(du -sk --exclude=DEBIAN "$d" | cut -f1)
Depends: $deps
Breaks: the-browser (<< 0.1.3)
Replaces: the-browser (<< 0.1.3)
Recommends: gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, libavcodec62 | libavcodec61 | libavcodec60, xdg-utils
Section: web
Priority: optional
Homepage: $url
Description: $summary
 Chromium for the sites that need it, Ladybird, Gecko or Servo where you prefer them, chosen per site;
 ads and trackers blocked before they load. For Linux with a Wayland desktop.
EOF
    dpkg-deb --root-owner-group -Zzstd -z19 --build "$d" "/out/nivium_${v}_amd64.deb"
    # Its name until 0.1.2, empty now: brings those who have it to the new one with their system's updates.
    o=$work/old; mkdir -p "$o/DEBIAN"
    cat > "$o/DEBIAN/control" <<EOF
Package: the-browser
Version: $v
Architecture: all
Maintainer: $maintainer
Depends: nivium
Section: oldlibs
Priority: optional
Homepage: $url
Description: The Browser is called Nivium now
 An empty package that installs the browser under its new name. It can be removed.
EOF
    dpkg-deb --root-owner-group -Zzstd --build "$o" "/out/the-browser_${v}_all.deb"
    ;;
rpm)
    top=$work/rpm
    mkdir -p "$top"/{SPECS,BUILD,RPMS,SOURCES}
    # Every file by name, the sandbox helper setuid root (see deb).
    (cd "$tree" && find . -mindepth 1 \( -type f -o -type l \) | sed 's,^\.,,' | sort) \
        | sed 's,^/usr/lib/nivium/chrome-sandbox$,%attr(4755\,root\,root) &,' > "$top/files"
    (cd "$tree" && find ./usr/lib/nivium -type d | sed 's,^\.,%dir ,') >> "$top/files"
    for f in "$lic"/*; do echo "%license /usr/share/licenses/nivium/$(basename "$f")" >> "$top/files"; done
    rpmbuild -bb --quiet --define "_topdir $top" --define "version_ $v" --define "tree $tree" --define "licenses $lic" \
        --define "files_list $top/files" \
        --define "bundled ^($(sed 's/[.+]/\\&/g' /out/build/bundled.txt | paste -sd'|'))" --define "gecko_needs $(sed 's/$/()(64bit)/' /out/build/needed-gecko.txt | paste -sd' ')" \
        /src/packaging/linux/nivium.spec
    cp "$top"/RPMS/x86_64/*.rpm /out/
    ;;
pkg)
    # makepkg runs as "builder" in /pkg; the packages for the libraries from pacman's file lists. -d: they need not be
    # installed here.
    pacman -Fy --noconfirm > /dev/null
    deps=$(while read -r so; do pacman -Fq "/usr/lib/$so" | head -1 | cut -d/ -f2; done < /out/build/needed.txt | sort -u | tr '\n' ' ')
    mkdir -p "$work/pkg"
    tar -C /out/build -cf "$work/pkg/nivium-$v-root.tar" root licenses
    sed -e "s/^pkgver=.*/pkgver=$v/" -e "s/^depends=.*/depends=($deps)/" /src/packaging/arch/PKGBUILD > "$work/pkg/PKGBUILD"
    chown -R builder "$work"
    # As small as the .deb and the .rpm (makepkg's default level is quick, not small).
    echo 'COMPRESSZST=(zstd -c -T0 -19 -)' >> /etc/makepkg.conf
    su builder -c "cd '$work/pkg' && makepkg -f -d --noconfirm --skipinteg" > "$work/makepkg.log" 2>&1 || { cat "$work/makepkg.log"; exit 1; }
    install -o "${OWNER%:*}" -g "${OWNER#*:}" -m 644 "$work"/pkg/nivium-"$v"-*.pkg.tar.zst /out/
    ;;
appimage)
    # Everything under usr/, as installed, but the setuid helper: an AppImage cannot have one, Chromium uses
    # user namespaces there.
    a=$work/AppDir
    cp -a "$tree" "$a"
    rm "$a/usr/lib/nivium/chrome-sandbox"
    cp "$a/usr/share/applications/$id.desktop" "$a/$id.desktop"
    cp "$a/usr/share/icons/hicolor/scalable/apps/$id.svg" "$a/$id.svg"
    cp "$a/usr/share/icons/hicolor/256x256/apps/$id.png" "$a/.DirIcon"
    mkdir -p "$a/usr/share/licenses/nivium"; cp "$lic"/* "$a/usr/share/licenses/nivium/"
    cat > "$a/AppRun" <<'EOF'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/lib/nivium/browser" "$@"
EOF
    chmod 755 "$a/AppRun"
    name=Nivium-$v-x86_64.AppImage
    cd "$work"
    ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 /tools/appimagetool --no-appstream --runtime-file /tools/runtime \
        -u "gh-releases-zsync|TryCoffee|nivium|latest|Nivium-*-x86_64.AppImage.zsync" "$a" "$name"
    cp "$name" "$name.zsync" /out/
    ;;
*) echo "usage: $0 deb|rpm|pkg|appimage" >&2; exit 64 ;;
esac
