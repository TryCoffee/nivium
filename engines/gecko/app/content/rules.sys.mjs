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

/** The browser's lists, all in one file; a new address makes the engine read it anew. */
let written = 0;
export function refresh() {
  const file = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  file.initWithPath(`${Services.env.get("NIVIUM_LISTS")}/combined.txt`);
  const now = file.exists() ? file.lastModifiedTime : 0;
  if (now !== written) {
    written = now;
    prefs.setStringPref(`${CLASSIFIER}.test_list_urls`, now ? `${Services.io.newFileURI(file).spec}?${now}` : "");
  }
}

export function trackers(on, sites) {
  allowed.trackers = sites;
  allow();
  refresh();
  prefs.setStringPref(`${CLASSIFIER}.engines`, "test_block");
  prefs.setStringPref(`${CLASSIFIER}.engines.pbmode`, "test_block");
  prefs.setBoolPref(`${CLASSIFIER}.enabled`, on);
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
  prefs.setStringPref("privacy.resistFingerprinting.exemptedDomains", sites.flatMap(s => [s, `*.${s}`]).join(","));
}
