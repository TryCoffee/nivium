// The browser's switches for privacy, as settings of the engine.

import { share } from "chrome://nivium/content/vary.sys.mjs";

const { prefs, perms } = Services;
const ALLOWED = "trackingprotection";
const CLASSIFIER = "privacy.trackingprotection.content.protection";

/** Sites the user lets through: the engine then blocks neither trackers nor foreign cookies there. */
const allowed = { trackers: [], cookies: [] };
function allow() {
  const sites = new Set([...allowed.trackers, ...allowed.cookies]);
  perms.removeByType(ALLOWED);
  for (const site of sites) {
    for (const scheme of ["https", "http"]) {
      const principal = Services.scriptSecurityManager.createContentPrincipalFromOrigin(`${scheme}://${site}`);
      perms.addFromPrincipal(principal, ALLOWED, Ci.nsIPermissionManager.ALLOW_ACTION, Ci.nsIPermissionManager.EXPIRE_SESSION);
    }
  }
}

/** The browser's lists, all in one file. The engine has a blocker of its own that takes them, under the name it has
    for its tests; it reads them only when told to while it runs, and says when it has. */
let written = 0;
let on = false;
let reading = Promise.resolve();

/** Resolves once pages may load: with what must be blocked known. */
export const ready = () => reading;

/** Reads the lists again if they have changed. */
export function refresh() {
  const file = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  file.initWithPath(PathUtils.join(Services.env.get("NIVIUM_LISTS"), "gecko.txt"));
  const now = file.exists() ? file.lastModifiedTime : 0;
  if (!on || now === written) {
    return;
  }
  written = now;
  prefs.setStringPref(`${CLASSIFIER}.test_list_urls`, now ? Services.io.newFileURI(file).spec : "");
  reading = new Promise(resolve => {
    const done = () => {
      Services.obs.removeObserver(done, "test-content-classifier-filter-lists-loaded");
      timer.cancel();
      resolve();
    };
    Services.obs.addObserver(done, "test-content-classifier-filter-lists-loaded");
    const timer = Cc["@mozilla.org/timer;1"].createInstance(Ci.nsITimer);
    timer.initWithCallback(done, 5000, Ci.nsITimer.TYPE_ONE_SHOT);
    Cc["@mozilla.org/content-classifier-service;1"].getService(Ci.nsIContentClassifierService).onListsChanged(["test_block"], []);
  });
}

export function trackers(block, sites) {
  allowed.trackers = sites;
  allow();
  if (block !== on) {
    on = block;
    // Switched off, the engine forgets the lists.
    written = 0;
    prefs.setBoolPref(`${CLASSIFIER}.enabled`, on);
  }
  // Whether sites are told that the user does not want to be tracked, or their data sold.
  for (const name of ["globalprivacycontrol.enabled", "globalprivacycontrol.pbmode.enabled"]) {
    prefs.setBoolPref(`privacy.${name}`, on);
  }
  refresh();
}

/** Whether the user can have parts of this page hidden: that goes with the rest that blocking does. */
export const hides = url => on && /^https?:/.test(url) && !allowed.trackers.includes(URL.parse(url)?.host.replace(/^www\./, ""));

export function foreignCookies(block, sites) {
  allowed.cookies = sites;
  allow();
  // 1: none of other sites; 0: all.
  for (const name of ["network.cookie.cookieBehavior", "network.cookie.cookieBehavior.pbmode"]) {
    prefs.setIntPref(name, block ? 1 : 0);
  }
}

/** The fonts of the large distributions, as in our Chromium (`IsCommonFont` in ../../../cef/fingerprint.patch). The engine
    has such lists only for some distributions; elsewhere pages see every font there is. On macOS it knows the system's. */
const FONTS = ["Arial", "Courier", "Courier New", "Cousine", "DejaVu Sans", "DejaVu Sans Mono", "DejaVu Serif", "Helvetica", "Liberation Mono",
  "Liberation Sans", "Liberation Serif", "Noto Color Emoji", "Noto Sans", "Noto Sans CJK JP", "Noto Sans CJK KR", "Noto Sans CJK SC",
  "Noto Sans CJK TC", "Noto Sans Mono", "Noto Serif", "Times", "Times New Roman"];
const SCRIPTS = ["ar", "he", "th", "ja", "ko", "zh-CN", "zh-TW", "zh-HK", "x-armn", "x-beng", "x-cans", "x-devanagari", "x-ethi", "x-geor",
  "x-gujr", "x-guru", "x-khmr", "x-knda", "x-mlym", "x-orya", "x-sinh", "x-tamil", "x-telu", "x-tibt"];

/** Those, and what other scripts need, or their text would be boxes: a font that is not allowed does not exist for the
    engine. Noto comes with distributions; for a script it does not have here, all fonts that do. */
let fonts = null;
function commonFonts() {
  if (!fonts) {
    const system = Cc["@mozilla.org/gfx/fontenumerator;1"].createInstance(Ci.nsIFontEnumerator);
    const some = new Set([...FONTS, ...system.EnumerateAllFonts().filter(name => name.startsWith("Noto "))]);
    for (const script of SCRIPTS) {
      // With the names of kinds ("serif") among them, for every script.
      const able = system.EnumerateFonts(script, "").filter(name => name !== name.toLowerCase());
      if (!able.some(name => some.has(name))) {
        able.forEach(name => some.add(name));
      }
    }
    fonts = [...some].filter(name => !name.includes(",")).join(",");
  }
  return fonts;
}

export function fingerprinting(resist, sites) {
  for (const name of ["fingerprintingProtection", "fingerprintingProtection.pbmode", "baselineFingerprintingProtection"]) {
    prefs.setBoolPref(`privacy.${name}`, resist);
  }
  // More than the engine does by itself, as far as pages stay as they are: which fonts and voices are installed, and
  // how sound is computed. (Of the graphics card it names only a common one of its kind.) Its "efficient" way with
  // canvases leaves out what scripts read as pixels, and WebGL (Mozilla's bug 2013976).
  // Of the engine's own lists of fonts the one with those for other languages; none on Linux, where ours is the list.
  const linux = Services.appinfo.OS === "Linux";
  prefs.setStringPref("privacy.fingerprintingProtection.overrides", resist
    ? `-FontVisibilityBaseSystem,${linux ? "-" : "+"}FontVisibilityLangPack,+AudioContext,+AudioSampleRate,+JSMathFdlibm,+SpeechSynthesis,+WebGLRandomization,+CanvasRandomization,-EfficientCanvasRandomization` : "");
  prefs.setStringPref("privacy.resistFingerprinting.exemptedDomains", sites.flatMap(s => [s, `*.${s}`]).join(","));
  share(resist, sites);
  // For every page alike: the engine has no exceptions here.
  if (linux) {
    prefs.setStringPref("font.system.whitelist", resist ? commonFonts() : "");
  }
}
