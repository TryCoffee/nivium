#!/bin/sh
# Nivium.app as a disk image to download, with a link to Applications beside it: packaging/macos/dmg.sh APP OUT.dmg
# The app is not signed by a registered developer: macOS wants the user's leave the first time (docs/INSTALL.md).
set -e
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
cp -R "$1" "$work/Nivium.app"
ln -s /Applications "$work/Applications"
codesign --verify --deep --strict "$work/Nivium.app"
rm -f "$2"
hdiutil create -quiet -volname Nivium -srcfolder "$work" -fs HFS+ -format ULMO "$2"
hdiutil verify -quiet "$2"
ls -l "$2"; shasum -a 256 "$2"
