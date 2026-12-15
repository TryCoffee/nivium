#!/bin/bash
# Lays CEF out in ./cef the way the cef-rs build script expects it. Links only; nothing is downloaded.
# usage: setup-cef.sh [DIR]: DIR is a build of our own (see README, "Our own CEF"); without it, Arch's
# `cef` package, which is slower and has no protection from fingerprinting. Both have H.264/AAC, the
# official builds do not.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
own=${1:+$(realpath "$1")}
rm -rf cef; mkdir cef
if [ -n "$own" ]; then
  ln -s "$own"/Release/* "$own"/Resources/* "$own/include" "$own/cmake" "$own/libcef_dll" "$own/CMakeLists.txt" cef/
  echo "cef/ -> $own"
else
  ln -s /usr/lib/cef/* cef/; ln -s /usr/include/cef/include cef/include
  echo "cef/ -> Arch's package, $(pacman -Q cef)"
fi
# The version the crate asks for, whatever this one is: newer ones still offer its API.
printf '{"type":"minimal","name":"cef_binary_158.0.7","sha1":""}\n' > cef/archive.json
