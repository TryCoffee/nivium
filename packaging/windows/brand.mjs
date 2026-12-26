// CEF's starter program with our icon, name and version: node brand.mjs BOOTSTRAP.EXE ICON.ICO VERSION OUT.EXE
// Needs `resedit` (npm). The starter then loads the library of its own name beside it (Nivium.exe: Nivium.dll).
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
const from = createRequire(process.cwd() + "/");   // installed where this is started, not beside this file
const { NtExecutable, NtExecutableResource, Data, Resource } = await import(pathToFileURL(from.resolve("resedit")));
const [program, icon, version, out] = process.argv.slice(2);
const exe = NtExecutable.from(readFileSync(program), { ignoreCert: true });
const resources = NtExecutableResource.from(exe);
const language = 1033, unicode = 1200;
resources.entries = resources.entries.filter(e => ![3, 14, 16].includes(e.type));   // its icons and version
Resource.IconGroupEntry.replaceIconsForResource(resources.entries, 1, language, Data.IconFile.from(readFileSync(icon)).icons.map(i => i.data));
const info = Resource.VersionInfo.createEmpty();
const numbers = version.split(/[.-]/).slice(0, 3).map(Number);
info.setFileVersion(...numbers, 0, language);
info.setProductVersion(...numbers, 0, language);
info.setStringValues({ lang: language, codepage: unicode }, {
  FileDescription: "Nivium", ProductName: "Nivium", CompanyName: "Nivium", OriginalFilename: "Nivium.exe", LegalCopyright: "GPL-3.0",
  FileVersion: version, ProductVersion: version,
});
info.outputToResourceEntries(resources.entries);
resources.outputResource(exe);
writeFileSync(out, Buffer.from(exe.generate()));
