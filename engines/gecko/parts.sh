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
  tools "$1" "$2/parts/tools"
}

# Firefox's developer tools, as they are, with their settings.
tools() {
  local at=chrome/en-US/locale/en-US/devtools; mkdir -p "$2"
  python3 -I "$here/jar.py" "$1/browser/omni.ja" "chrome/devtools/**=$2/" "chrome/devtools-startup/content/DevToolsShim.sys.mjs=$2/startup/" "$at/client/**=$2/locale/client/" "$at/shared/**=$2/locale/shared/" \
    "localization/en-US/devtools/**=$2/l10n/en-US/devtools/" "modules/AboutDevToolsToolboxRegistration.sys.mjs=$2/about.sys.mjs" "defaults/preferences/*=$2/settings/"
  python3 -I -c 'import re, sys
for file in sys.argv[1:]:
    for setting in re.findall(r"^ *(pref\(.*?\);)", open(file).read(), re.M | re.S):
        if setting.startswith("pref(\"devtools."): print(setting)' "$2/settings/"*.js > "$2/tools.js"
  rm -r "$2/settings"
}

# number LAYER VERSION: gives our layer the engine's version, which extensions and their store go by, and a build number that
# follows from its content: another one makes the engine forget what it has kept of our files in the user's profile.
number() {
  local id; id=$(cd "$1" && find . -type f ! -name application.ini | LC_ALL=C sort | xargs cat | cksum)
  sed -e "s/^BuildID=.*/BuildID=$(printf '2%013d' "${id%% *}")/" -e "s/^Version=.*/Version=${2%esr}/" "$1/application.ini" > "$1/application.new" && mv "$1/application.new" "$1/application.ini"
}
