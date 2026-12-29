// The engine's extensions as the browser shows them: which there are, their buttons, and the questions before one comes in.
// The engine installs, updates and runs them itself; its store (addons.mozilla.org) works as in Firefox.

import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { tabs } from "chrome://nivium/content/tabs.sys.mjs";
import { picture } from "chrome://nivium/content/view.sys.mjs";

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  AddonManager: "resource://gre/modules/AddonManager.sys.mjs",
  ExtensionData: "resource://gre/modules/Extension.sys.mjs",
  ExtensionParent: "resource://gre/modules/ExtensionParent.sys.mjs",
  Popup: "chrome://nivium/content/popup.sys.mjs",
  RemoteSettings: "resource://services-settings/remote-settings.sys.mjs",
  askMozilla: "chrome://nivium/content/services.sys.mjs",
});
const system = Services.scriptSecurityManager.getSystemPrincipal();
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");

/** Extension's id -> its button (ext/browserAction.js, ext/pageAction.js). */
export const actions = new Map();

// ---------------------------------------------------------------- pictures

/** Address -> PNG, hexadecimal; buttons change theirs often, between the same few. */
const pictures = new Map();
async function pictureOf(url) {
  // For those without an icon the browser has one that fits its colours.
  if (!url || url === lazy.ExtensionParent.IconDetails.DEFAULT_ICON) {
    return null;
  }
  if (!pictures.has(url)) {
    const window = [...tabs.views.values()].find(v => v.window?.document.readyState === "complete")?.window;
    if (!window) {
      return null;
    }
    if (pictures.size > 200) {
      pictures.clear();
    }
    pictures.set(url, picture(window, url, system).then(hex, () => null));
  }
  return pictures.get(url);
}

// ---------------------------------------------------------------- buttons

const due = new Set();
let timer = null;

/** A button has changed, in this tab or in all. Only what is on screen counts; the rest is told when it gets there. */
export function changed(action, view) {
  for (const v of view ? [view] : tabs.views.values()) {
    if (v.visible && v.browser) {
      due.add(v);
    }
  }
  timer ??= Services.tm.dispatchToMainThread(() => Promise.resolve().then(tellButtons)) ?? 1;
}

async function tellButtons() {
  timer = null;
  const views = [...due];
  due.clear();
  for (const view of views) {
    view.buttons ??= new Map();
    for (const action of actions.values()) {
      const { extension } = action;
      if (!view.browser || !extension.tabManager.canAccessTab(view)) {
        continue;
      }
      const { icon, ...look } = action.look(view);
      const best = icon && lazy.ExtensionParent.IconDetails.getPreferredIcon(icon, extension, 32).icon;
      const [address, inDark] = best?.light ? [best.light, best.dark] : [best, null];
      const now = JSON.stringify([look, address, inDark]);
      if (view.buttons.get(extension.id) === now) {
        continue;
      }
      view.buttons.set(extension.id, now);
      const png = await pictureOf(address), dark = await pictureOf(inDark);
      if (view.browser && view.buttons.get(extension.id) === now) {
        tell("Button", { view: view.id, extension: extension.id, icon: png, dark, ...look });
      }
    }
  }
}

export function add(extension, action) {
  actions.set(extension.id, action);
  list();
  changed(action, null);
}

export function remove(extension) {
  // A new version may be there already.
  if (actions.get(extension.id)?.extension !== extension) {
    return;
  }
  actions.delete(extension.id);
  for (const view of tabs.views.values()) {
    view.buttons?.delete(extension.id);
  }
  list();
}

/** Does what the button is for: opens its popup, or tells the extension. */
export function trigger(view, action) {
  const { extension } = action;
  const url = action.triggerClickOrPopup(view, { button: 0, modifiers: [] });
  if (url) {
    view.popup?.close();
    view.popup = new lazy.Popup(view, extension, url);
  }
}

/** The user pressed the button of the extension with this id. */
export function press(view, id) {
  const action = actions.get(id);
  if (!action || !view.browser) {
    return;
  }
  const { extension } = action;
  const closed = view.popupClosed;
  if (view.popup?.extension === extension) {
    view.popup.close();
  } else if (closed?.extension !== extension || Date.now() - closed.at > 400) {
    trigger(view, action);
  }
}

// ---------------------------------------------------------------- which there are

/** Why the engine does not let it run. */
function whyNot(addon) {
  if (addon.blocklistState === Ci.nsIBlocklistService.STATE_BLOCKED) {
    return "Mozilla has blocked it: it is harmful, or broken.";
  }
  return addon.isCompatible ? "It is not signed by Mozilla." : "It does not work with this version of the engine.";
}

/** Mozilla's list of extensions found to be harmful, if there are extensions at all: the engine switches one that is on
 *  it off. */
async function checkBlocked() {
  const all = await lazy.AddonManager.getAddonsByTypes(["extension"]);
  if (!all.every(a => a.isBuiltin)) {
    await lazy.askMozilla(lazy.RemoteSettings("addons-bloomfilters", { bucketName: "blocklists" }));
  }
}

let listing = Promise.resolve();
/** Tells the browser. */
function list() {
  listing = listing.then(async () => {
    await lazy.AddonManager.readyPromise;
    const all = (await lazy.AddonManager.getAddonsByTypes(["extension"])).filter(a => !a.hidden && !a.isBuiltin);
    const window = tabs.active?.window;
    const told = await Promise.all(all.map(async addon => ({
      id: addon.id, name: addon.name, version: addon.version, about: addon.description ?? "",
      icon: await pictureOf(lazy.AddonManager.getPreferredIconURL(addon, 48, window)),
      on: addon.isActive, options: !!addon.optionsURL,
      button: actions.has(addon.id),
      broken: addon.appDisabled ? whyNot(addon) : null,
    })));
    told.sort((a, b) => a.name.localeCompare(b.name));
    tell("Extensions", told);
  }).catch(e => console.error("gecko: extensions:", e));
}

export async function manage(id, what) {
  if (what === "List") {
    list();
    return;
  }
  const addon = await lazy.AddonManager.getAddonByID(id);
  switch (addon && what) {
    case "On":
      await addon.enable({ allowSystemAddons: false });
      break;
    case "Off":
      await addon.disable();
      break;
    case "Remove":
      await addon.uninstall();
      break;
    case "Options": {
      const extension = lazy.ExtensionParent.GlobalManager.getExtension(id);
      if (extension) {
        lazy.ExtensionParent.apiManager.global.openOptionsPage(extension);
      }
      break;
    }
  }
}

/** Whether one is being added or updated. */
export async function busy() {
  const { AddonManager } = lazy;
  const busy = [AddonManager.STATE_DOWNLOADING, AddonManager.STATE_CHECKING_UPDATE, AddonManager.STATE_DOWNLOADED, AddonManager.STATE_INSTALLING];
  return (await AddonManager.getAllInstalls()).some(i => busy.includes(i.state));
}

// ---------------------------------------------------------------- questions

function question(browser, title, text, yes, no = "Cancel") {
  const view = browser?.view ?? tabs.active;
  if (!view) {
    return Promise.resolve(false);
  }
  return new Promise(resolve => {
    view.ask("Dialog", { kind: { Question: { title, yes, no } }, message: text }, answer => resolve(answer !== null && answer !== undefined));
  });
}

function notAdded(browser, title, why) {
  (browser?.view ?? tabs.active)?.ask("Dialog", { kind: { Question: { title, yes: "OK", no: "" } }, message: why }, () => {});
}

/** What it may do, a line each; `null`: nothing worth a word. */
function permissionsText(permissions) {
  const { msgs, dataCollectionPermissions } = lazy.ExtensionData.formatPermissionStrings({ permissions });
  const lines = msgs.map(m => `•  ${m}`);
  const data = dataCollectionPermissions?.msg;
  return [lines.length ? `It can:\n${lines.join("\n")}` : null, data].filter(Boolean).join("\n\n");
}

const observers = {
  async "webextension-permission-prompt"({ target, info }) {
    const { addon, permissions, resolve, reject } = info;
    const text = permissionsText(permissions) || "It asks for no special permissions.";
    (await question(target, `Add ${addon.name}?`, text, "Add")) ? resolve() : reject();
  },
  async "webextension-update-permission-prompt"({ addon, permissions, resolve, reject }) {
    const text = permissionsText(permissions);
    !text || (await question(null, `${addon.name} has a new version that wants more`, text, "Update")) ? resolve() : reject();
  },
  async "webextension-optional-permission-prompt"({ browser, name, permissions, resolve }) {
    const text = permissionsText(permissions);
    resolve(!text || (await question(browser, `${name} asks for more`, text, "Allow", "Refuse")));
  },
  "addon-install-failed"({ browser, installs }) {
    for (const { error, name, addon } of installs) {
      const why = {
        [lazy.AddonManager.ERROR_NETWORK_FAILURE]: "It could not be downloaded.",
        [lazy.AddonManager.ERROR_SIGNEDSTATE_REQUIRED]: "It is not signed by Mozilla.",
        [lazy.AddonManager.ERROR_INCOMPATIBLE]: "It does not work with this version of the engine.",
        [lazy.AddonManager.ERROR_BLOCKLISTED]: "Mozilla has blocked it.",
      }[error] ?? "Its file is damaged, or no extension.";
      notAdded(browser, `${name || addon?.name || "The extension"} was not added`, why);
    }
  },
  "addon-install-blocked"({ browser, cancel }) {
    cancel?.();
    notAdded(browser, "Not added", "In Gecko tabs, extensions come only from addons.mozilla.org.");
  },
};

export function start() {
  for (const [topic, act] of Object.entries(observers)) {
    Services.obs.addObserver({ observe: subject => act(subject.wrappedJSObject) }, topic);
  }
  // Once a day, as the engine looks for new versions of them.
  const timers = Cc["@mozilla.org/updates/timer-manager;1"].getService(Ci.nsIUpdateTimerManager);
  timers.registerTimer("nivium-blocked-extensions", () => checkBlocked().catch(e => Services.startup.shuttingDown || console.error("gecko: blocked extensions:", String(e))), 86_400);
  const again = () => list();
  // The store also has looks for Firefox, languages and dictionaries. Nothing here would show them, nor remove them.
  lazy.AddonManager.addInstallListener({
    onDownloadEnded(install) {
      const { type, name } = install.addon;
      if (type === "extension") {
        return true;
      }
      install.cancel();
      notAdded(null, `${name} was not added`, type === "theme" ? "Themes change how Firefox looks. Nivium has its own, under Settings, Appearance." : "Nivium takes only extensions from this store.");
      return false;
    },
  });
  lazy.AddonManager.addAddonListener({ onEnabled: again, onDisabled: again, onInstalled: again, onUninstalled: again });
  lazy.ExtensionParent.apiManager.on("ready", again);
  // A page that comes to the front: its buttons.
  tabs.on("shown", (_, view) => changed(null, view));
  tabs.on("created", (_, view) => {
    // The engine holds the extensions' own pages back until there is a window. (Requests wait for them.)
    if (tabs.started) {
      return;
    }
    tabs.started = true;
    view.window.addEventListener("load", () => {
      for (const topic of ["browser-delayed-startup-finished", "extensions-late-startup", "browser-idle-startup-tasks-finished"]) {
        Services.obs.notifyObservers(view.window, topic);
      }
      list();
    }, { once: true });
  });
}
