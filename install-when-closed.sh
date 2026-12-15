#!/bin/bash
# Installs a finished, tested build as soon as the browser is closed, without building in its place.
# usage: install-when-closed.sh BROWSER SERVO_HELPER   (copies are made at once; the engine stays)
set -eu
cd "$(dirname "$(realpath "$0")")"
open() { pgrep -f "^$PWD/target/release/browser" > /dev/null; }
cp --reflink=auto "$1" target/release/browser.new
cp --reflink=auto "$2" target/release/browser-servo.new
while open; do sleep 2; done
sleep 1
while open; do sleep 2; done
mv target/release/browser-servo.new target/release/browser-servo
mv target/release/browser.new target/release/browser
echo "installed $(date '+%F %T')"
