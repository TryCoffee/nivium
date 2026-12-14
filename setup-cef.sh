#!/bin/bash
# Lay the system CEF package (Arch `cef`) out the way the cef-rs build script expects it.
# Links only; nothing is downloaded. Arch's build includes H.264/AAC, the official one does not.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
ver=$(pacman -Q cef | awk '{print $2}'); ver=${ver%-*}
rm -rf cef; mkdir cef
ln -s /usr/lib/cef/* cef/
ln -s /usr/include/cef/include cef/include
printf '{"type":"minimal","name":"cef_binary_%s","sha1":""}\n' "$ver" > cef/archive.json
echo "cef/ -> system CEF $ver"
