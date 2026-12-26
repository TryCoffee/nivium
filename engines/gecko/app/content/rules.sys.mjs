// The browser's switches for privacy, as settings of the engine.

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
  file.initWithPath(`${Services.env.get("NIVIUM_LISTS")}/combined.txt`);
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
  refresh();
}

export function foreignCookies(block, sites) {
  allowed.cookies = sites;
  allow();
  // 1: none of other sites; 0: all.
  for (const name of ["network.cookie.cookieBehavior", "network.cookie.cookieBehavior.pbmode"]) {
    prefs.setIntPref(name, block ? 1 : 0);
  }
}

export function fingerprinting(resist, sites) {
  prefs.setBoolPref("privacy.fingerprintingProtection", resist);
  prefs.setBoolPref("privacy.fingerprintingProtection.pbmode", resist);
  // More than the engine does by itself, as far as pages stay as they are: which fonts and voices are installed, and
  // how sound is computed. (Of the graphics card it names only a common one of its kind.)
  prefs.setStringPref("privacy.fingerprintingProtection.overrides", resist
    ? "+FontVisibilityBaseSystem,+FontVisibilityLangPack,+AudioContext,+AudioSampleRate,+JSMathFdlibm,+SpeechSynthesis,+WebGLRandomization" : "");
  prefs.setStringPref("privacy.resistFingerprinting.exemptedDomains", sites.flatMap(s => [s, `*.${s}`]).join(","));
}
