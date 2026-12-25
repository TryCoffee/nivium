#!/bin/sh
# Installs Nivium on Linux. https://nivium.org/
#
#   curl -fsSL https://nivium.org/install.sh | sh
#   curl -fsSL https://nivium.org/install.sh | sh -s -- --remove
#
# On Arch, Fedora, Debian and what is made from them: adds the browser's signed package source and installs it from
# there, so that new versions come with the system's updates. Anywhere else, or with --appimage: the AppImage, for
# this user only. The signing key is checked against the fingerprint below before anything trusts it.
#
# Plain sh, not bash: on Debian `| sh` is dash. All of it is in functions, called by the last line, so that a
# download cut short runs nothing.
set -eu

KEY=367E3BD181C4C10E70FE0392DF732EEAF8FE6122
SITE=${NIVIUM_SITE:-https://nivium.org}
DOWNLOADS=https://github.com/TryCoffee/nivium/releases
SOURCE=$DOWNLOADS/download
ID=org.nivium.Nivium

PACMAN_CONF=/etc/pacman.conf
DNF_REPO=/etc/yum.repos.d/nivium.repo
DNF_KEY=/etc/pki/rpm-gpg/RPM-GPG-KEY-nivium
APT_SOURCE=/etc/apt/sources.list.d/nivium.sources
APT_KEY=/usr/share/keyrings/nivium.gpg
APPARMOR=/etc/apparmor.d/nivium-appimage

# Until version 0.1.2 it was called The Browser: what the installer left under that name is taken away.
OLD=the-browser
OLD_ID=io.github.trycoffee.TheBrowser

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
    e=$(printf '\033'); BOLD="$e[1m"; DIM="$e[2m"; TEAL="$e[38;5;79m"; RED="$e[38;5;203m"; YELLOW="$e[38;5;214m"; OFF="$e[0m"
else
    BOLD=; DIM=; TEAL=; RED=; YELLOW=; OFF=
fi
step() { printf '%s==>%s %s%s%s\n' "$TEAL" "$OFF" "$BOLD" "$*" "$OFF"; }
info() { printf '    %s%s%s\n' "$DIM" "$*" "$OFF"; }
warn() { printf '%s    %s%s\n' "$YELLOW" "$*" "$OFF"; }
die() { printf '\n%sNot installed:%s %s\n\n' "$RED" "$OFF" "$*" >&2; exit 1; }

usage() {
    cat <<EOF
Installs Nivium.

  curl -fsSL $SITE/install.sh | sh
  curl -fsSL $SITE/install.sh | sh -s -- OPTION

  --appimage   the AppImage, for this user only, whatever the distribution
  --remove     remove the browser, its package source and its key (your bookmarks and settings stay)
  --help       this text

Packages are signed with $KEY
EOF
}

have() { command -v "$1" > /dev/null 2>&1; }

# Root for the package manager's part only.
root() {
    if [ "$(id -u)" = 0 ]; then "$@"
    elif have sudo; then sudo "$@"
    elif have doas; then doas "$@"
    else die "installing a package needs root, and there is neither sudo nor doas. Run this as root, or add --appimage."
    fi
}

fetch() { curl -fsSL --retry 3 -o "$2" "$1" || die "could not download $1"; }

# The signing key, into $tmp/key.asc: only if the file holds that one key and no other.
get_key() {
    step "Checking the signing key"
    fetch "$SITE/nivium.asc" "$tmp/served.asc"
    mkdir -p -m 700 "$tmp/gpg"
    gpg --homedir "$tmp/gpg" --batch --quiet --import "$tmp/served.asc" 2> /dev/null || true
    found=$(gpg --homedir "$tmp/gpg" --batch --with-colons --list-keys 2> /dev/null | awk -F: '/^pub:/{p=1} /^fpr:/{if (p) print $10; p=0}')
    [ "$found" = "$KEY" ] || die "the signing key at $SITE is not the browser's. Please report this at https://github.com/TryCoffee/nivium/issues"
    gpg --homedir "$tmp/gpg" --batch --armor --export "$KEY" > "$tmp/key.asc"
    info "$KEY"
}

# --- Arch ---------------------------------------------------------------------------------------------------

arch_listed() { grep -qxF "[$1]" "$PACMAN_CONF"; }

arch_install() {
    get_key
    step "Adding the package source"
    root pacman-key --add "$tmp/key.asc" > /dev/null 2>&1 && root pacman-key --lsign-key "$KEY" > /dev/null 2>&1 \
        || die "pacman did not take the signing key. Try: sudo pacman-key --init"
    printf '[nivium]\nSigLevel = Required\nServer = %s/repodata\n' "$SOURCE" > "$tmp/repo"
    arch_unlist "$OLD"
    if arch_listed nivium; then info "already in $PACMAN_CONF"
    else { echo; cat "$tmp/repo"; } | root tee -a "$PACMAN_CONF" > /dev/null; info "$PACMAN_CONF"
    fi
    # Only our list is read anew: with all of them new and the system not updated, the next package installed
    # could need libraries this system does not have yet.
    { printf '[options]\nArchitecture = auto\n'; cat "$tmp/repo"; } > "$tmp/pacman.conf"
    root pacman -Sy --config "$tmp/pacman.conf" > /dev/null || die "pacman could not read the package source (see above)."
    step "Installing"
    if arch_has "$OLD"; then root pacman -R --noconfirm "$OLD"; fi
    root pacman -S --needed --noconfirm nivium \
        || die "pacman could not install it (see above). If a file was not found, update the system first (sudo pacman -Syu), then run this again."
}

# By its own name: pacman also finds nivium when asked for the old one, which it provides.
arch_has() { [ "$(pacman -Qq "$1" 2> /dev/null)" = "$1" ]; }

# Takes a section, and the empty line before it, out of pacman's settings.
arch_unlist() {
    arch_listed "$1" || return 0
    awk -v s="[$1]" '/^\[/{ours = ($0 == s)} ours{next} /^$/{blank = blank "\n"; next} {printf "%s%s\n", blank, $0; blank = ""}' \
        "$PACMAN_CONF" > "$tmp/without.conf"
    grep -q '^\[options\]' "$tmp/without.conf" || die "could not take the package source out of $PACMAN_CONF; please delete its [$1] section."
    root sh -c 'cat "$1" > "$2"' sh "$tmp/without.conf" "$PACMAN_CONF"
    root rm -f "/var/lib/pacman/sync/$1.db" "/var/lib/pacman/sync/$1.db.sig"
}

arch_remove() {
    listed=
    for n in nivium "$OLD"; do
        if arch_has "$n"; then root pacman -Rn --noconfirm "$n"; fi
        if arch_listed "$n"; then listed=yes; arch_unlist "$n"; fi
    done
    [ -z "$listed" ] || root pacman-key --delete "$KEY" > /dev/null 2>&1 || true
}

# --- Fedora -------------------------------------------------------------------------------------------------

fedora_install() {
    have gpg || root dnf install -y -q gnupg2 > /dev/null 2>&1 || die "checking the signing key needs gnupg2."
    get_key
    step "Adding the package source"
    # The key from this computer, never from the network: dnf takes whatever key that line names.
    root install -D -m 644 "$tmp/key.asc" "$DNF_KEY"
    root rpm --import "$DNF_KEY"
    printf '[nivium]\nname=Nivium\nbaseurl=%s\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=1\ngpgkey=file://%s\nmetadata_expire=8h\n' \
        "$SOURCE" "$DNF_KEY" | root tee "$DNF_REPO" > /dev/null
    root rm -f "/etc/yum.repos.d/$OLD.repo" "/etc/pki/rpm-gpg/RPM-GPG-KEY-$OLD"
    info "$DNF_REPO"
    step "Installing"
    # "install" leaves an older one, got by hand, as it is.
    if rpm -q nivium > /dev/null 2>&1; then set -- upgrade --refresh; else set -- install; fi
    root dnf "$@" -y nivium || die "dnf could not install it (see above). The AppImage may work: run this again with --appimage."
}

fedora_remove() {
    for n in nivium "$OLD"; do if rpm -q "$n" > /dev/null 2>&1; then root dnf remove -y "$n"; fi; done
    for f in "$DNF_REPO" "/etc/yum.repos.d/$OLD.repo"; do [ ! -e "$f" ] || root rm -f "$f"; done
    if [ -e "$DNF_KEY" ] || [ -e "/etc/pki/rpm-gpg/RPM-GPG-KEY-$OLD" ]; then
        key=$(printf %s "$KEY" | tr A-F a-f)
        # rpm 6 knows a key by its whole fingerprint, older ones by its last eight digits.
        root rpmkeys --delete "$key" > /dev/null 2>&1 \
            || rpm -q --qf '%{VERSION} gpg-pubkey-%{VERSION}-%{RELEASE}\n' gpg-pubkey 2> /dev/null \
                | awk -v k="$key" '$1 == k || $1 == substr(k, 33) {print $2}' | while read -r p; do root rpm -e "$p" < /dev/null || true; done
        root rm -f "$DNF_KEY" "/etc/pki/rpm-gpg/RPM-GPG-KEY-$OLD"
    fi
}

# --- Debian, Ubuntu -----------------------------------------------------------------------------------------

debian_fits() { apt-get install -s nivium > "$tmp/apt.log" 2>&1; }

debian_install() {
    if ! have gpg; then root apt-get update -qq || true; root apt-get install -y -qq gpg > /dev/null || die "checking the signing key needs gpg."; fi
    get_key
    step "Adding the package source"
    gpg --homedir "$tmp/gpg" --batch --export "$KEY" > "$tmp/key.gpg"
    root install -D -m 644 "$tmp/key.gpg" "$APT_KEY"
    mkdir "$tmp/apt"
    printf 'Types: deb\nURIs: %s/\nSuites: repodata/\nArchitectures: amd64\nSigned-By: %s\n' "$SOURCE" "$APT_KEY" > "$tmp/apt/nivium.sources"
    root install -m 644 "$tmp/apt/nivium.sources" "$APT_SOURCE"
    root rm -f "/etc/apt/sources.list.d/$OLD.sources" "/usr/share/keyrings/$OLD.gpg"
    info "$APT_SOURCE"
    # Only our list is read anew, so that another source's trouble is not ours. apt reads it as its own user.
    chmod 755 "$tmp" "$tmp/apt"
    root apt-get update -qq -o Dir::Etc::sourcelist=/dev/null -o Dir::Etc::sourceparts="$tmp/apt" -o APT::Get::List-Cleanup=0 \
        || die "apt could not read the package source (see above)."
    debian_fits || root apt-get update -qq || true
    if ! debian_fits; then
        root rm -f "$APT_SOURCE" "$APT_KEY"
        warn "The package needs newer libraries than ${PRETTY_NAME:-this system} has: installing the AppImage instead."
        # What the package would have brought, by Ubuntu 24.04's names (older ones lack the glibc for it anyway).
        root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq libnss3 libnspr4 libasound2t64 libcups2t64 libatk-bridge2.0-0t64 \
            libatspi2.0-0t64 libgbm1 libegl1 libsqlite3-0 libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libpango-1.0-0 libcairo2 \
            libgstreamer-gl1.0-0 libgstreamer-plugins-bad1.0-0 > "$tmp/apt.log" 2>&1 || true
        appimage_install; return
    fi
    step "Installing"
    root env DEBIAN_FRONTEND=noninteractive apt-get install -y nivium || die "apt could not install it (see above)."
    if debian_has "$OLD"; then root apt-get remove -y -qq "$OLD" > /dev/null; fi
}

debian_has() { dpkg-query -W -f='${Status}' "$1" 2> /dev/null | grep -q 'ok installed'; }

debian_remove() {
    for n in "$OLD" nivium; do if debian_has "$n"; then root apt-get remove -y "$n"; fi; done
    for f in "$APT_SOURCE" "$APT_KEY" "/etc/apt/sources.list.d/$OLD.sources" "/usr/share/keyrings/$OLD.gpg"; do [ ! -e "$f" ] || root rm -f "$f"; done
}

# --- The AppImage -------------------------------------------------------------------------------------------

appimage_places() {
    APP=$HOME/.local/bin/nivium
    SHARE=${XDG_DATA_HOME:-$HOME/.local/share}
    ENTRY=$SHARE/applications/$ID.desktop
}

appimage_install() {
    HOW=appimage; appimage_places
    [ "$(id -u)" != 0 ] || die "the AppImage is installed for one user: run this as yourself, without sudo."
    libc=$(getconf GNU_LIBC_VERSION 2> /dev/null | awk '{print $2}')
    [ -n "$libc" ] || die "it needs glibc, which ${PRETTY_NAME:-this system} does not use."
    [ "$(printf '%s\n2.39\n' "$libc" | sort -V | head -1)" = 2.39 ] || die "it needs glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40); ${PRETTY_NAME:-this system} has $libc."
    have gpg || die "checking the download needs gpg (GnuPG). Please install it, then run this again."
    get_key
    step "Downloading the AppImage"
    fetch "$DOWNLOADS/latest/download/SHA256SUMS" "$tmp/SHA256SUMS"
    fetch "$DOWNLOADS/latest/download/SHA256SUMS.asc" "$tmp/SHA256SUMS.asc"
    gpg --homedir "$tmp/gpg" --batch --quiet --trust-model always --verify "$tmp/SHA256SUMS.asc" "$tmp/SHA256SUMS" 2> /dev/null || die "the list of checksums is not signed by the browser's key."
    file=$(awk '$2 ~ /\.AppImage$/{print $2; exit}' "$tmp/SHA256SUMS")
    [ -n "$file" ] || die "the latest release has no AppImage."
    # Next to its place, so that putting it there is one step: a browser that runs keeps its own file.
    mkdir -p "$HOME/.local/bin" "$SHARE/applications" "$SHARE/icons/hicolor"
    part=$HOME/.local/bin/.nivium.part
    info "$file, about 300 MB"
    if [ -t 2 ]; then bar=--progress-bar; else bar=-sS; fi
    curl -fL $bar --retry 3 -o "$part" "$DOWNLOADS/latest/download/$file" || die "could not download $file"
    [ "$(sha256sum < "$part" | cut -d' ' -f1)" = "$(awk -v f="$file" '$2 == f{print $1}' "$tmp/SHA256SUMS")" ] || die "$file does not match its signed checksum."
    chmod 755 "$part"; mv -f "$part" "$APP"; part=
    if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2> /dev/null)" = 1 ]; then
        # Ubuntu lets only programs it has a profile for shut themselves in a sandbox of their own, which Chromium does
        # with every page. This is that profile, for this one file; it gives it nothing else.
        step "Allowing its sandbox (Ubuntu asks for that)"
        printf 'abi <abi/4.0>,\ninclude <tunables/global>\n\nprofile nivium-appimage "%s" flags=(unconfined) {\n  userns,\n}\n' "$APP" > "$tmp/profile"
        root install -m 644 "$tmp/profile" "$APPARMOR" && root apparmor_parser -r "$APPARMOR" || die "could not add $APPARMOR, without which the browser does not start here."
        info "$APPARMOR"
    fi
    step "Adding it to the menu"
    (cd "$tmp" && "$APP" --appimage-extract 'usr/share/*' > /dev/null 2>&1) || die "could not read the AppImage's own files."
    cp -r "$tmp/squashfs-root/usr/share/icons/hicolor/." "$SHARE/icons/hicolor/"
    # X-Nivium-Written: the browser knows by it that no package and no person wrote this entry.
    { sed "s,^Exec=[^ ]*,Exec=\"$APP\"," "$tmp/squashfs-root/usr/share/applications/$ID.desktop"; echo "X-Nivium-Written=true"; } > "$ENTRY"
    appimage_remove_old
    if have update-desktop-database; then update-desktop-database "$SHARE/applications" 2> /dev/null || true; fi
    info "$APP"
    have fusermount3 || have fusermount || warn "AppImages need FUSE: please install the package fuse3 (or fuse)."
    # What an AppImage takes from the system, which desktops have, nearly always.
    libs=$(PATH="$PATH:/sbin:/usr/sbin" ldconfig -p 2> /dev/null || true); lacks=
    for l in libnss3.so libnspr4.so libgbm.so.1 libasound.so.2 libcups.so.2 libatk-bridge-2.0.so.0 libxkbcommon.so.0 libsqlite3.so.0 libEGL.so.1 libXcomposite.so.1 libXdamage.so.1 libXrandr.so.2; do
        case $libs in "" | *"$l "*) ;; *) lacks="$lacks $l" ;; esac
    done
    if [ -n "$lacks" ]; then
        warn "It will not start yet: this system lacks$lacks."
        if have zypper; then warn "Install them with: sudo zypper install$(for l in $lacks; do printf " '%s()(64bit)'" "$l"; done)"
        else warn "Your package manager has them; NSS is the package with libnss3 and libnspr4."; fi
    fi
}

appimage_remove_old() {
    rm -f "$HOME/.local/bin/$OLD"
    old=/etc/apparmor.d/$OLD-appimage
    if [ -e "$old" ]; then root apparmor_parser -R "$old" 2> /dev/null || true; root rm -f "$old"; fi
    if grep -qs '^X-The-Browser-Written=true' "$SHARE/applications/$OLD_ID.desktop"; then
        rm -f "$SHARE/applications/$OLD_ID.desktop" "$SHARE"/icons/hicolor/*/apps/"$OLD_ID".png "$SHARE"/icons/hicolor/*/apps/"$OLD_ID".svg
    fi
}

appimage_remove() {
    appimage_places
    appimage_remove_old
    if [ -e "$APP" ]; then rm -f "$APP"; fi
    if [ -e "$APPARMOR" ]; then root apparmor_parser -R "$APPARMOR" 2> /dev/null || true; root rm -f "$APPARMOR"; fi
    if grep -qs '^X-Nivium-Written=true' "$ENTRY"; then
        rm -f "$ENTRY" "$SHARE"/icons/hicolor/*/apps/"$ID".png "$SHARE"/icons/hicolor/*/apps/"$ID".svg
        if have update-desktop-database; then update-desktop-database "$SHARE/applications" 2> /dev/null || true; fi
    fi
}

# --------------------------------------------------------------------------------------------------------------

main() {
    action=install; HOW=
    for a in "$@"; do
        case $a in
            --appimage) HOW=appimage ;;
            --remove) action=remove ;;
            --help | -h) usage; exit 0 ;;
            *) usage >&2; exit 64 ;;
        esac
    done
    [ "$(uname -s)" = Linux ] || die "it runs on Linux only for now."
    [ "$(uname -m)" = x86_64 ] || die "it is built for x86_64 (64-bit Intel and AMD) only for now; this is $(uname -m)."
    ID_=; ID_LIKE=; PRETTY_NAME=
    if [ -r /etc/os-release ]; then ID_=$(. /etc/os-release; echo "${ID:-}"); ID_LIKE=$(. /etc/os-release; echo "${ID_LIKE:-}"); PRETTY_NAME=$(. /etc/os-release; echo "${PRETTY_NAME:-}"); fi
    case " $ID_ $ID_LIKE " in
        *" nixos "*) die "NixOS runs neither packages of other systems nor plain AppImages. With appimage-run: $DOWNLOADS/latest" ;;
        *" steamos "*) family= ;;                              # its system partition is read-only
        *" arch "*) family=arch; have pacman || family= ;;
        *" fedora "* | *" rhel "*) family=fedora; have dnf || family= ;;
        *" debian "* | *" ubuntu "*) family=debian; have apt-get || family= ;;
        *) family= ;;
    esac
    [ ! -e /run/ostree-booted ] || family=                     # Silverblue, Kinoite, Bazzite: the same
    have curl || die "this needs curl."

    tmp=$(mktemp -d); part=
    trap 'have gpgconf && gpgconf --homedir "$tmp/gpg" --kill all > /dev/null 2>&1; rm -rf "$tmp" ${part:+"$part"}' EXIT
    trap 'exit 130' INT; trap 'exit 143' TERM

    if [ $action = remove ]; then
        step "Removing Nivium"
        [ -z "$family" ] || "${family}_remove"
        [ "$(id -u)" = 0 ] || appimage_remove
        printf '\nRemoved. Your bookmarks, history and settings are still in %s\n\n' "${XDG_DATA_HOME:-~/.local/share}/browser"
        return
    fi

    if [ "$HOW" = appimage ] || [ -z "$family" ]; then appimage_install; else "${family}_install"; fi

    printf '\n%sNivium is installed.%s Open it from your menu, or run: nivium\n' "$BOLD" "$OFF"
    if [ "$HOW" = appimage ]; then
        case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) info "(as $APP: ~/.local/bin is not in your PATH)" ;; esac
        info "The browser tells you when there is a new version, and gets it when you press Update."
    else info "New versions come with your system's updates."
    fi
    [ "${XDG_SESSION_TYPE:-wayland}" != x11 ] || warn "You are in an X11 session: the browser needs a Wayland one (choose it when you log in)."
    echo
}

main "$@"
