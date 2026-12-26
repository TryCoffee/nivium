# Takes patches out of CEF's list, for those whose changes were made by hand (chromium-ports.patch):
# drop-patches.py PATCH_CFG NAME...
import re
import sys

path, wanted = sys.argv[1], sys.argv[2:]
text = open(path).read()
for name in wanted:
    text, count = re.subn(r"^  \{\n(?:    .*\n)*?    'name': '" + re.escape(name) + r"',?\n(?:    .*\n)*?  \},?\n", "", text, flags=re.M)
    if count != 1:
        sys.exit(f"{name}: found {count} times")
open(path, "w").write(text)
