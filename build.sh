#!/bin/sh
# Builds the browser and lays out Gecko next to it, where it looks for it. Close the browser first: its program file is
# replaced.
set -eu
cd "$(dirname "$0")"
if pgrep -f "^$PWD/target/release/browser" > /dev/null; then
    echo "The browser is running; close it first." >&2
    exit 1
fi
cargo build --release
engines/gecko/layout.sh target/gecko
ln -sfn ../gecko/browser-gecko target/release/browser-gecko
