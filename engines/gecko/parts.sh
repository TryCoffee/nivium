# For layout.sh and layout-mac.sh: parts ENGINE_FOLDER OUT. The licences of the engine (MPL-2.0) and of all it is made of,
# from its own page about them; and of Firefox's interface, which is left out, the few files our layer uses for
# extensions, and Mozilla's list of harmful ones as it was when the engine was built.
parts() {
  local theirs=chrome/browser/content/browser
  python3 -I "$here/jar.py" "$1/omni.ja" "chrome/toolkit/content/global/license.html=$2/LICENSES.html"
  rm -rf "$2/parts"
  python3 -I "$here/jar.py" "$1/browser/omni.ja" "$theirs/child/ext-menus.js=$2/parts/child/" "$theirs/child/ext-tabs.js=$2/parts/child/" "$theirs/parent/ext-commands.js=$2/parts/parent/" \
    "$theirs/schemas/commands.json=$2/parts/schemas/" "$theirs/schemas/menus.json=$2/parts/schemas/" "$theirs/schemas/menus_child.json=$2/parts/schemas/" \
    "$theirs/schemas/tabs.json=$2/parts/schemas/" "$theirs/schemas/windows.json=$2/parts/schemas/" \
    "defaults/settings/blocklists/addons-bloomfilters*=$2/parts/blocked/"
}

# number LAYER VERSION: gives our layer the engine's version, which extensions and their store go by, and a build number that
# follows from its content: another one makes the engine forget what it has kept of our files in the user's profile.
number() {
  local id; id=$(cd "$1" && find . -type f ! -name application.ini | LC_ALL=C sort | xargs cat | cksum)
  sed -e "s/^BuildID=.*/BuildID=$(printf '2%013d' "${id%% *}")/" -e "s/^Version=.*/Version=${2%esr}/" "$1/application.ini" > "$1/application.new" && mv "$1/application.new" "$1/application.ini"
}
