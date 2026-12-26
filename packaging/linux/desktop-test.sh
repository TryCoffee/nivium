#!/bin/bash
# Runs a built package's browser on this computer, in the test kit's invisible desktop (with the GPU, which the
# containers of smoke-test.sh do not have: Chromium needs one): a page must load in every engine, and
# Chromium's page processes must be sandboxed.
#   packaging/linux/desktop-test.sh PACKAGE|APPIMAGE [WORK]
# The package is unpacked into WORK, not installed. Never the real profile, keyring or desktop (see testing/kit).
set -euo pipefail
pkg=$(realpath "$1"); root=$(cd "$(dirname "$0")/../.." && pwd)
export WORK=${2:-$(mktemp -d)} JOBS=1
mkdir -p "$WORK"; files=$WORK/files; rm -rf "$files"; mkdir -p "$files"
case $pkg in
*.deb) bsdtar -xOf "$pkg" 'data.tar.*' | bsdtar -xf - -C "$files"; B=$files/usr/lib/nivium/browser ;;
*.rpm|*.pkg.tar.zst) bsdtar -xf "$pkg" -C "$files"; B=$files/usr/lib/nivium/browser ;;
*.AppImage) B=$pkg ;;   # as it is: mounted by its own runtime (FUSE)
*) echo "usage: $0 PACKAGE|APPIMAGE [work]" >&2; exit 64 ;;
esac
export B
set +eu   # the kit is not written for these
. "$root/testing/kit/lib.sh"
serve; trap unserve EXIT
# Chromium's page processes (forked from its zygote, they keep its command line): in a sandbox of their own, a
# seccomp filter and namespaces of their own (from user namespaces or the setuid helper).
cat > "$WORK/sandbox" <<'EOF'
for p in $(pgrep -f -- '/nivium/browser --type='); do
  seccomp=$(awk '/^Seccomp:/ {print $2}' /proc/$p/status)
  pidns=$(awk '/^NSpid:/ {print (NF > 2) ? "own" : "same"}' /proc/$p/status)
  echo "seccomp=$seccomp pidns=$pidns"
done > "$WORK/sandboxed"
EOF
sed -i "s|\$WORK|$WORK|g" "$WORK/sandbox"
go a plain "until 20 cookie; wait 1500; do @/sandbox; shot @/chromium.raw" "$U/cookie.html"
sort "$WORK/sandboxed" | uniq -c
check "a page loads in Chromium" "$(times 'cookie before')" 1
check "Chromium's page processes are sandboxed" "$(grep -c 'seccomp=2 pidns=own' "$WORK/sandboxed" | sed 's/^[1-9][0-9]*$/yes/')" yes
for e in servo:Servo lady:Ladybird gecko:Gecko; do
  go a ${e%:*} "until 30 cookie; wait 1000; shot @/${e%:*}.raw" "$U/cookie.html?${e%:*}"
  check "a page loads in ${e#*:}" "$(times 'cookie before')" 1
done
rm -rf "$files" "$WORK"/*.raw
echo "$fails failed."; exit "$fails"
