"""jar.py ARCHIVE NAME=FILE...: takes files out of one of the engine's archives. "NAME*=FOLDER/": all that begin with NAME;
"NAME/**=FOLDER/": all that is in NAME, with its folders."""
import os, struct, sys, zlib
source, wanted = sys.argv[1], dict(w.rsplit("=", 1) for w in sys.argv[2:])
# A zip file, but with its list of files at the beginning: Python's own module refuses it.
data = open(source, "rb").read()
end = data.rindex(b"PK\5\6"); count, size, start = struct.unpack("<HII", data[end + 10:end + 20]); at = start
found = set()
for _ in range(count):
    how, packed, full, name, extra, comment, place = *struct.unpack("<H", data[at + 10:at + 12]), *struct.unpack("<II", data[at + 20:at + 28]), *struct.unpack("<HHH", data[at + 28:at + 34]), *struct.unpack("<I", data[at + 42:at + 46])
    file = data[at + 46:at + 46 + name].decode()
    at += 46 + name + extra + comment
    for want, to in wanted.items():
        if file == want or want.endswith("*") and file.startswith(want[:-1]):
            found.add(want)
            to = os.path.join(to, os.path.basename(file)) if to.endswith("/") else to
        elif want.endswith("/**") and file.startswith(want[:-2]) and not file.endswith("/"):
            found.add(want)
            to = os.path.join(to, file[len(want) - 2:])
        else:
            continue
        os.makedirs(os.path.dirname(to) or ".", exist_ok=True)
        body = place + 30 + sum(struct.unpack("<HH", data[place + 26:place + 30]))
        packed_data = data[body:body + packed]
        with open(to, "wb") as out:
            out.write(zlib.decompress(packed_data, -15) if how == 8 else packed_data)
if missing := set(wanted) - found:
    sys.exit(f"not in {source}: {', '.join(sorted(missing))}")
