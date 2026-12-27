#!/bin/bash
# The Windows SDK for building our engine on Linux: win-sdk.sh [DIR] (default ../../../cef-build/win-sdk; 0.7 GB).
# Microsoft's own files, by its licence for its build tools; they do not go into this repository or a release.
# Laid out as Chromium's build scripts want it (build/vs_toolchain.py names the version of the SDK it needs).
set -euo pipefail
here=$(dirname "$(realpath "$0")"); out=$(realpath -m "${1:-$here/../../../cef-build/win-sdk}")
mkdir -p "${out%/*}"
XWIN=0.10.0 SUM=d870eb4b2f390878af6da1ccd3cf321d22fcb72720984853b4be732ae597fc88 SDK=10.0.28000
work=$(mktemp -d "$out.XXXXXX"); trap 'rm -rf "$work"' EXIT; cd "$work"   # beside it: xwin moves the files
name=xwin-$XWIN-x86_64-unknown-linux-musl
curl -fsSLO "https://github.com/Jake-Shadle/xwin/releases/download/$XWIN/$name.tar.gz"
echo "$SUM  $name.tar.gz" | sha256sum --quiet -c; tar xf "$name.tar.gz"
rm -rf "$out"; mkdir -p "$out"
"$name/xwin" --accept-license --manifest-version 18 --sdk-version $SDK --include-atl --http-retry 3 --log-level warn \
    splat --use-winsysroot-style --preserve-ms-arch-notation --output "$out"
# The headers of the debugging interface, which xwin leaves out, from the same list of packages.
python3 -I - "$out" .xwin-cache/dl/*.vsman <<'PY'
import hashlib, io, json, os, sys, urllib.parse, urllib.request, zipfile
out, packages = sys.argv[1], json.load(open(sys.argv[2]))['packages']
of = next(p for p in packages if p['id'] == 'Microsoft.VisualCpp.DIA.SDK')['payloads'][0]
data = urllib.request.urlopen(of['url'], timeout=60).read()
assert hashlib.sha256(data).hexdigest() == of['sha256'].lower()
with zipfile.ZipFile(io.BytesIO(data)) as z:
    for n in z.namelist():
        name = urllib.parse.unquote(n)
        if name.startswith('Contents/DIA SDK/') and not name.endswith('/') and '..' not in name and '/Samples/' not in name:
            to = os.path.join(out, name[len('Contents/'):])
            os.makedirs(os.path.dirname(to), exist_ok=True)
            open(to, 'wb').write(z.read(n))
PY
# What Chromium asks for: where headers and libraries lie, a compiler (it only looks whether there is one), and
# names in small letters, too: on Windows the case does not matter, and here the files' own names are mixed.
python3 - "$out" <<'PY'
import json, os, sys
out = sys.argv[1]
one = lambda *p: [*p, sorted(os.listdir(os.path.join(out, *p)))[-1]]
vc, include, lib = one('VC', 'Tools', 'MSVC'), one('Windows Kits', '10', 'Include'), one('Windows Kits', '10', 'Lib')
os.makedirs(os.path.join(out, 'Windows Kits', '10', 'bin'), exist_ok=True)
for cpu in ('x64', 'x86'):   # x86 is asked for, but nothing is built for it
    cl = [*vc, 'bin', 'Hostx64', cpu]
    os.makedirs(os.path.join(out, *cl), exist_ok=True)
    open(os.path.join(out, *cl, 'cl.exe'), 'w').close()
    env = {'VSINSTALLDIR': [['.']], 'VCINSTALLDIR': [['VC']], 'PATH': [cl],
           'INCLUDE': [[*vc, 'include'],
                       *[[*include, x] for x in ('ucrt', 'shared', 'um', 'winrt', 'cppwinrt')]],
           'LIB': [[*vc, 'lib', cpu], *[[*lib, x, cpu] for x in ('ucrt', 'um')]]}
    for part in env['LIB']:
        os.makedirs(os.path.join(out, *part), exist_ok=True)
    json.dump({'env': env}, open(os.path.join(out, 'Windows Kits', '10', 'bin', f'SetEnv.{cpu}.json'), 'w'), indent=1)
for top in (vc, include, lib):
    for folder, _, files in os.walk(os.path.join(out, *top)):
        there = set(files)
        for name in files:
            if name.lower() not in there:
                there.add(name.lower())
                os.symlink(name, os.path.join(folder, name.lower()))
# ... and in the other ways Chromium's sources write them.
USED = """Aclapi.h Combaseapi.h D3D11_1.h D3DCommon.h D3Dcompiler.h DXGI1_4.h DXGIDebug.h DXGIType.h Devpropdef.h Errors.h FontSub.h
Functiondiscoverykeys_devpkey.h MMDeviceAPI.h Math.h NCrypt.h ObjBase.h ObjIdl.h Objbase.h PowrProf.h SAPI.h Sddl.h Sensors.h Shlobj.h
Softpub.h T2EmbApi.h Threads.h Urlmon.h Vssym32.h WinInet.h WinVer.h Windows.Media.ClosedCaptioning.h Winsock2.h Winuser.h Ws2spi.h
Ws2tcpip.h XInput.h windows.graphics.directX.direct3d11.h windows.graphics.directX.direct3d11.interop.h Advapi32.lib Avrt.lib
Bthprops.lib Cfgmgr32.lib DbgEng.lib DbgHelp.lib DbgModel.lib FontSub.lib Gdi32.lib Ole32.lib OleAut32.lib OpenGL32.lib Pathcch.lib
Rtworkq.lib RuntimeObject.lib Shlwapi.lib User32.lib Usp10.lib Ws2_32.lib""".split()
for top in (vc, include, lib):
    for folder, _, files in os.walk(os.path.join(out, *top)):
        there = {name.lower(): name for name in files}
        for name in USED:
            if name.lower() in there and not os.path.lexists(os.path.join(folder, name)):
                os.symlink(there[name.lower()], os.path.join(folder, name))
PY
# The compiler of Direct3D's shaders, which ANGLE puts beside itself: Microsoft's file, as in CEF's own build for Windows.
mkdir -p "$out/Windows Kits/10/Redist/D3D/x64"
cp "${WIN_CEF:-$here/../../../nivium-win/cef}/d3dcompiler_47.dll" "$out/Windows Kits/10/Redist/D3D/x64/"
du -sh "$out"
