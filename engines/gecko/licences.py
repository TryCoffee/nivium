"""licences.py ENGINE/omni.ja OUT: the licences of the engine (MPL-2.0) and of all it is made of, from its own page about them."""
import struct, sys, zlib
source, out = sys.argv[1:]
# A zip file, but with its list of files at the beginning: Python's own module refuses it.
data = open(source, "rb").read()
end = data.rindex(b"PK\5\6"); count, size, start = struct.unpack("<HII", data[end + 10:end + 20]); at = start
for _ in range(count):
    how, packed, full, name, extra, comment, place = *struct.unpack("<H", data[at + 10:at + 12]), *struct.unpack("<II", data[at + 20:at + 28]), *struct.unpack("<HHH", data[at + 28:at + 34]), *struct.unpack("<I", data[at + 42:at + 46])
    if data[at + 46:at + 46 + name].decode() == "chrome/toolkit/content/global/license.html":
        body = place + 30 + sum(struct.unpack("<HH", data[place + 26:place + 30]))
        page = data[body:body + packed]
        open(out, "wb").write(zlib.decompress(page, -15) if how == 8 else page)
        break
    at += 46 + name + extra + comment
else:
    sys.exit("the engine's licences were not found")
