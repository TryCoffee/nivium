// Protected video and music. Sites play it only through Widevine, a closed program by Google. There is nothing of it here
// until the user lets the first site: then it is fetched as Firefox does (a signed list of Mozilla's names the file and
// its checksum), and runs in the engine's sandbox for such modules. Every site has to be let. No page is kept waiting for
// the user: it is told "no", and loaded again once it may.

import { allowed, viewOf } from "chrome://nivium/content/media.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, { GMPInstallManager: "resource://gre/modules/GMPInstallManager.sys.mjs" });

const { env, perms, prefs } = Services;
const MODULE = "gmp-widevinecdm";
const ACTOR = "NiviumProtected";
/** While it is off, the engine refuses at once, and says that something was wanted. */
const PLAY = "media.eme.enabled";

const service = () => Cc["@mozilla.org/gecko-media-plugin-service;1"].getService(Ci.mozIGeckoMediaPluginChromeService);
const note = prefs.getBranch(`media.${MODULE}.`);
const kept = (...names) => PathUtils.join(PathUtils.profileDir, ...names);
/** Private tabs, whose storage is new every time, get the module of the others. */
const LENT = env.get("NIVIUM_WIDEVINE");

/** The user's switch; none: not told yet. */
let on = null;
/** Where the module in use is. */
let folder = "";

function use(path) {
  if (path === folder) {
    return;
  }
  if (path) {
    service().addPluginDirectory(path);
  }
  if (folder && folder === LENT) {
    service().removePluginDirectory(folder);
  } else if (folder) {
    // Once nothing plays with it any more.
    service().removeAndDeletePluginDirectory(folder, true);
  }
  folder = path;
  prefs.getDefaultBranch("").setBoolPref(PLAY, !!path);
}

/** What was fetched before, if it is still there. */
async function installed() {
  const version = note.getStringPref("version", "");
  const path = LENT || (version && kept(MODULE, version));
  return path && (await IOUtils.exists(PathUtils.join(path, "manifest.json"))) ? path : "";
}

async function remove() {
  use("");
  if (!LENT) {
    note.getChildList("").filter(name => note.prefHasUserValue(name)).forEach(name => note.clearUserPref(name));
    // With what the module kept for sites.
    await Promise.all([MODULE, "gmp"].map(name => IOUtils.remove(kept(name), { recursive: true, ignoreAbsent: true })));
  }
}

let fetching = null;
/** Gets the module, or a newer one. */
function fetch() {
  fetching ??= (async () => {
    const manager = new lazy.GMPInstallManager();
    try {
      const { addons } = await manager.checkForAddons();
      const module = addons.find(a => a.id === MODULE);
      if (!module?.isValid) {
        throw new Error("there is none for this computer");
      }
      if (!module.isInstalled) {
        await manager.installAddon(module);
      }
      if (on) {
        use(await installed());
      } else {
        await remove();
      }
    } finally {
      fetching = null;
    }
  })();
  return fetching;
}

/** For Chromium, which uses the same module: whether there is one, after a look for a newer one. */
export async function get() {
  try {
    await fetch();
  } catch (e) {
    console.error("gecko: widevine:", String(e));
  }
  return !!folder;
}

/** The user's switch. */
export async function allow(yes) {
  if (yes === on) {
    return;
  }
  on = yes;
  if (yes) {
    use(await installed());
  } else {
    await remove();
  }
}

export function start() {
  // An open way to play protected video, part of the engine.
  service().addPluginDirectory(PathUtils.join(Services.dirsvc.get("GreD", Ci.nsIFile).path, "gmp-clearkey", "0.1"));
  if (!LENT) {
    const timers = Cc["@mozilla.org/updates/timer-manager;1"].getService(Ci.nsIUpdateTimerManager);
    timers.registerTimer("nivium-widevine", () => folder && fetch().catch(e => Services.startup.shuttingDown || console.error("gecko: widevine:", String(e))), 86_400);
  }
}

export class NiviumProtectedChild extends JSWindowActorChild {
  observe(window, topic, data) {
    const { status, keySystem } = JSON.parse(data);
    if (status === "is-capture-possible") {
      // Whether another page may be watching: pages never get the screen.
      Services.obs.notifyObservers(null, "mediakeys-response", "capture-not-possible");
    } else if (status === "api-disabled" && keySystem === "com.widevine.alpha") {
      this.sendAsyncMessage("Wanted");
    }
  }

  receiveMessage() {
    return this.document.hasBeenUserGestureActivated;
  }
}

export class NiviumProtectedParent extends JSWindowActorParent {
  #gone = null;
  #quiet = false;
  #fetching = false;

  /** Of the page a frame is in. */
  static of(context) {
    return context?.top.currentWindowGlobal?.getActor(ACTOR);
  }

  receiveMessage() {
    NiviumProtectedParent.of(this.browsingContext)?.wanted();
  }

  /** Asks the user, unless they have answered. Many pages only look what there is, as they load: where nobody has clicked
   *  yet, the browser shows the question only when the user wants to see it. */
  async wanted() {
    const view = viewOf(this.browsingContext);
    const principal = this.manager.documentPrincipal;
    if (!on || !view || !principal.isContentPrincipal || this.#fetching) {
      return;
    }
    const quiet = !(await this.sendQuery("Clicked"));
    if (this.#gone) {
      if (quiet || !this.#quiet) {
        return;
      }
      this.#gone();
    }
    this.#quiet = quiet;
    const also = folder ? [] : ["Widevine"];
    let gone;
    const yes = await allowed(view, principal, ["Protected"], { quiet, also, gone: g => (this.#gone = gone = g) });
    this.#gone = this.#gone === gone ? null : this.#gone;
    if (!yes) {
      return;
    }
    if (!folder) {
      this.#fetching = true;
      tell("Fetching", [view.id, true]);
      try {
        await fetch();
      } catch (e) {
        console.error("gecko: widevine:", String(e));
        const message = "Widevine could not be downloaded. Check your connection, then load the page again.";
        view.ask("Dialog", { kind: { Question: { title: "Protected media", yes: "OK", no: "" } }, message }, () => {});
      } finally {
        this.#fetching = false;
        tell("Fetching", [view.id, false]);
      }
    }
    if (folder && view.browser?.contentPrincipal?.equals(principal)) {
      view.again();
    }
  }

  didDestroy() {
    this.#gone?.();
  }
}

/** The engine asks whether a page may have the keys for what it wants to play. */
export function prompt(request) {
  const context = request.element?.browsingContext;
  const page = context?.currentWindowGlobal?.documentPrincipal;
  // Without the module it can only be the open way.
  if (!folder || (page && perms.testExactPermissionFromPrincipal(page, "media-key-system-access") === perms.ALLOW_ACTION)) {
    request.allow();
    return;
  }
  request.cancel();
  NiviumProtectedParent.of(context)?.wanted();
}

/** What the module kept for a site goes, too. */
export function forget(principal) {
  service().forgetThisSite(principal.host, JSON.stringify(principal.originAttributes));
}
