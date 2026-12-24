#!/bin/bash
# Runs website/install.sh as a visitor would (curl | sh, as a user with sudo) in a fresh container, with the real
# package source: packaging/repository/test-install.sh IMAGE [appimage]
#   debian:trixie ubuntu:26.04 ubuntu:24.04 fedora:45 fedora:44 archlinux:latest opensuse/tumbleweed
# A wrong key is refused and changes nothing; the install; no library missing; the browser opens its window in an
# invisible desktop; the system's own update command takes the source; --remove leaves /etc as it was.
# SITE=https://trycoffee.github.io/the-browser tests the published site; without it, the one in this folder.
set -euo pipefail
image=${1:?usage: test-install.sh IMAGE [appimage]}; option=${2:+--$2}
here=$(cd "$(dirname "$0")/../.." && pwd); out=${OUT:-$(mktemp -d)}; name=${image//[:\/]/-}${2:+-$2}
if [ -z "${SITE:-}" ]; then
    port=$((20000 + RANDOM % 20000)); python3 -m http.server -b 127.0.0.1 -d "$here/website" $port > /dev/null 2>&1 & trap 'kill %1' EXIT
    SITE=http://127.0.0.1:$port
fi
case $image in
    debian* | ubuntu*) prepare='export DEBIAN_FRONTEND=noninteractive; apt-get update -qq; apt-get install -y -qq sudo curl ca-certificates sway grim mesa-vulkan-drivers libgl1-mesa-dri fonts-dejavu-core'
        update='apt-get update -qq 2>&1 && apt-cache policy the-browser' ;;
    fedora*) prepare='dnf -y -q install sudo util-linux procps-ng findutils sway grim mesa-dri-drivers mesa-vulkan-drivers dejavu-sans-fonts'
        update='dnf -y upgrade --refresh the-browser && dnf repoquery the-browser' ;;
    archlinux*) prepare='pacman-key --init; pacman-key --populate; pacman -Syu --noconfirm -q sudo sway grim mesa vulkan-swrast ttf-dejavu'
        update='pacman -Syu --noconfirm && pacman -Si the-browser' ;;
    opensuse*) prepare='zypper -q -n install sudo curl gpg2 gawk sway grim Mesa-dri Mesa-libEGL1 Mesa-libGL1 dejavu-fonts procps util-linux libsqlite3-0 libxkbcommon0 libglib-2_0-0'
        update=true ;;
esac
docker run --rm --network host -v "$out:/out" -e SITE="$SITE" -e THE_BROWSER_SITE="$SITE" -e OPTION="$option" -e NAME="$name" -e OWNER="$(id -u):$(id -g)" \
    -e PREPARE="$prepare" -e UPDATE="$update" "$image" bash -uc '
fail=0; ok() { echo "PASS  $NAME: $1"; }; bad() { echo "FAIL  $NAME: $1"; fail=1; }
(eval "$PREPARE") > /tmp/prepare.log 2>&1 || { echo "FAIL  $NAME: the container itself"; tail -15 /tmp/prepare.log; exit 1; }
id tester > /dev/null 2>&1 || useradd -m tester; echo "tester ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/tester
printf "\nDefaults env_keep += THE_BROWSER_SITE\n" >> /etc/sudoers.d/tester
state() { (cd /etc && find . -type f \( -path "./apt/*" -o -path "./yum.repos.d/*" -o -path "./pki/rpm-gpg/*" -o -name pacman.conf \) -exec sha256sum {} + | sort -k2; ls /usr/share/keyrings 2>/dev/null; rpm -q gpg-pubkey 2>/dev/null | sort); }
as() { sudo -u tester --preserve-env=THE_BROWSER_SITE,SITE,OPTION -H sh -c "cd; $1"; }
state > /tmp/before
# Somebody else'\''s key in the place of ours.
mkdir /tmp/bad; curl -fsS "$SITE/install.sh" > /tmp/bad/install.sh
command -v gpg > /dev/null || (eval "command -v apt-get && apt-get install -y -qq gpg || dnf install -y -q gnupg2") > /dev/null 2>&1
gpg --batch --quiet --passphrase "" --quick-gen-key "Somebody <a@example.com>" rsa2048 sign never 2>/dev/null
{ curl -fsS "$SITE/the-browser.asc"; gpg --armor --export a@example.com; } > /tmp/bad/the-browser.asc
chmod -R a+rX /tmp/bad
if as "THE_BROWSER_SITE=file:///tmp/bad sh /tmp/bad/install.sh $OPTION" > /tmp/bad.log 2>&1; then bad "took a wrong key"; else
    grep -q "is not the browser" /tmp/bad.log && [ "$(state)" = "$(cat /tmp/before)" ] && ok "a second key in the key file is refused, nothing changed" || { bad "wrong key"; cat /tmp/bad.log; }; fi
# As on the page.
if as "curl -fsSL $SITE/install.sh | sh -s -- $OPTION" > /tmp/install.log 2>&1; then ok "installed: $(grep -vE "^ *$" /tmp/install.log | tail -2 | head -1 | sed "s/^ *//")"; else bad install; tail -30 /tmp/install.log; exit 1; fi
cp /tmp/install.log "/out/$NAME.log"
if [ -x /usr/bin/the-browser ]; then
    lib=/usr/lib/the-browser; run="the-browser about:blank"; how=package
    (eval "$UPDATE") > /tmp/update.log 2>&1 && grep -qi "the-browser\|0\.1" /tmp/update.log && ok "the system updates from the source" || { bad "system update"; tail -8 /tmp/update.log; }
else
    # What the installer says is missing, installed with the command it gives.
    if grep -q "will not start yet" /tmp/install.log; then
        c=$(sed -n "s/.*Install them with: //p" /tmp/install.log); c=${c/zypper/zypper -n}
        [ -n "$c" ] && (eval "$c") > /tmp/lacks.log 2>&1 && ok "says what the system lacks, and its command installs it" || { bad "missing libraries"; grep -A2 "will not start" /tmp/install.log; tail -n 5 /tmp/lacks.log; }
    fi
    lib=/tmp/x/squashfs-root/usr/lib/the-browser; run="/home/tester/.local/bin/the-browser --appimage-extract-and-run about:blank"; how=AppImage
    mkdir /tmp/x; (cd /tmp/x && /home/tester/.local/bin/the-browser --appimage-extract > /dev/null)
    e=/home/tester/.local/share/applications/io.github.trycoffee.TheBrowser.desktop
    grep -q "^Exec=\"/home/tester/.local/bin/the-browser\" %u$" $e && [ -s /home/tester/.local/share/icons/hicolor/256x256/apps/io.github.trycoffee.TheBrowser.png ] && ok "menu entry and icon" || { bad "menu entry"; cat $e; }
fi
missing=$(for f in $lib/browser $lib/*.so*; do ldd $f 2>/dev/null | grep "not found"; done | sort -u)
[ -z "$missing" ] && ok "$how: no library missing" || bad "$how: missing $missing"
helper=$(ldd -r $lib/browser-servo 2>/dev/null | sed -n "s/^[[:space:]]*\(.*\) => not found/\1/p; s/^undefined symbol: \([^[:space:]]*\).*/\1/p" | sort -u | head -3 | tr "\n" " "); [ -z "$helper" ] || echo "NOTE  $NAME: Servo tabs lack $helper"
cat > /tmp/run.sh <<END
export XDG_RUNTIME_DIR=/tmp/rt HOME=/home/tester WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
mkdir -p -m 700 /tmp/rt; /tmp/sway --unsupported-gpu -c /dev/null > /tmp/sway.log 2>&1 &
for i in \$(seq 50); do [ -S /tmp/rt/wayland-1 ] && break; sleep .2; done
export WAYLAND_DISPLAY=wayland-1 SWAYSOCK=\$(ls /tmp/rt/sway-ipc.*.sock); swaymsg "output HEADLESS-1 mode 1600x1000" > /dev/null
$run > /tmp/browser.log 2>&1 &
for i in \$(seq 40); do sleep 1; swaymsg -t get_tree > /tmp/tree.json; grep -q TheBrowser /tmp/tree.json && break; done; sleep 4; grim /tmp/shot.png 2>/dev/null; swaymsg exit > /dev/null 2>&1
END
cp $(command -v sway) /tmp/sway; chmod 755 /tmp/run.sh; runuser -u tester -- bash /tmp/run.sh > /dev/null 2>&1
grep -q "\"app_id\": \"io.github.trycoffee.TheBrowser\"" /tmp/tree.json && ok "opens its window" || { bad "no window"; tail -n 5 /tmp/sway.log; tail -n 5 /tmp/browser.log; }
[ -s /tmp/shot.png ] && install -o "${OWNER%:*}" -g "${OWNER#*:}" -m 644 /tmp/shot.png "/out/$NAME.png"
as "curl -fsSL $SITE/install.sh | sh -s -- --remove" > /tmp/remove.log 2>&1 || { bad remove; tail -20 /tmp/remove.log; }
left=$(ls -d /usr/bin/the-browser /usr/lib/the-browser /home/tester/.local/bin/the-browser /home/tester/.local/share/applications/io.github* 2>/dev/null)
[ -z "$left" ] && [ "$(state)" = "$(cat /tmp/before)" ] && ok "--remove leaves nothing, /etc is as before" || { bad "left behind: $left"; diff /tmp/before <(state); }
chown "$OWNER" /out/*.log 2>/dev/null; exit $fail
'
