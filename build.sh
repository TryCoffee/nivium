#!/bin/sh
# Builds the browser and its engine helpers, and puts the helpers next to it, where it looks for them.
# Close the browser first: its program file is replaced. The first build of Servo takes a while
# (about 8 minutes on 16 cores, 3 GB).
set -eu
cd "$(dirname "$0")"
if pgrep -f "^$PWD/target/release/browser" > /dev/null; then
    echo "The browser is running; close it first." >&2
    exit 1
fi
cargo build --release
engines/servo/patch.sh
cargo build --release --manifest-path engines/servo/Cargo.toml
cp --reflink=auto engines/servo/target/release/browser-servo target/release/
