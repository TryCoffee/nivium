// What the engine expects of an interface around it, by name: actors, file choosing, where downloads go.

import { AppConstants } from "resource://gre/modules/AppConstants.sys.mjs";
import * as address from "chrome://nivium/content/address.sys.mjs";
import { events as fullscreenEvents } from "chrome://nivium/content/fullscreen.sys.mjs";
import { Alerts, Prompt } from "chrome://nivium/content/notify.sys.mjs";
import * as questions from "chrome://nivium/content/questions.sys.mjs";

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  DownloadPaths: "resource://gre/modules/DownloadPaths.sys.mjs",
  Downloads: "resource://gre/modules/Downloads.sys.mjs",
  FileUtils: "resource://gre/modules/FileUtils.sys.mjs",
  NetUtil: "resource://gre/modules/NetUtil.sys.mjs",
});

const HERE = "chrome://nivium/content/";
const registrar = Components.manager.QueryInterface(Ci.nsIComponentRegistrar);

function provide(id, contract, Class) {
  registrar.registerFactory(Components.ID(id), "", contract, { createInstance: iid => new Class().QueryInterface(iid) });
}

const EXTENSIONS = new Map([
  [Ci.nsIFilePicker.filterImages, "png jpg jpeg gif webp avif svg bmp ico tif tiff heic jxl"],
  [Ci.nsIFilePicker.filterAudio, "mp3 m4a aac flac ogg oga opus wav wma mid"],
  [Ci.nsIFilePicker.filterVideo, "mp4 m4v mkv webm mov avi mpg mpeg ogv wmv"],
  [Ci.nsIFilePicker.filterHTML, "html htm"],
  [Ci.nsIFilePicker.filterText, "txt"],
  [Ci.nsIFilePicker.filterXML, "xml"],
  [Ci.nsIFilePicker.filterPDF, "pdf"],
]);

/** Which programs there are, only the browser can see. The engine drops links it knows no program for: here it knows one
 *  for each, so that they all come to the Chooser, and the browser says if there is none. */
function allSchemes() {
  const app = Cc["@mozilla.org/uriloader/web-handler-app;1"].createInstance(Ci.nsIWebHandlerApp);
  app.name = "Nivium";
  app.uriTemplate = "https://nivium.invalid/%s";
  const { prototype } = ChromeUtils.importESModule("resource://gre/modules/ExtHandlerService.sys.mjs").HandlerService;
  const { exists, fillHandlerInfo } = prototype;
  prototype.exists = function (info) {
    return !this._isMIMEInfo(info) || exists.call(this, info);
  };
  prototype.fillHandlerInfo = function (info, type) {
    if (this._isMIMEInfo(info) || exists.call(this, info)) {
      fillHandlerInfo.call(this, info, type);
    } else {
      info.possibleApplicationHandlers.appendElement(app);
    }
  };
}

/** A link for another program ("mailto:"): the browser asks, and opens it. */
class Chooser {
  QueryInterface = ChromeUtils.generateQI(["nsIContentDispatchChooser"]);

  handleURI(handler, uri, principal, context) {
    const view = context?.top.embedderElement?.view;
    view?.outside(uri.spec, principal?.isContentPrincipal ? principal.host : "");
  }
}

/** The browser asks the user for the files, and hands over copies this process may read. */
class FilePicker {
  QueryInterface = ChromeUtils.generateQI(["nsIFilePicker"]);
  mode = 0;
  defaultString = "";
  defaultExtension = "";
  displayDirectory = null;
  displaySpecialDirectory = "";
  filterIndex = 0;
  addToRecentDocs = false;
  okButtonLabel = "";
  capture = 0;
  #view = null;
  #extensions = new Set();
  #files = [];

  init(context, title, mode) {
    this.mode = mode;
    this.#view = context?.top.embedderElement?.view;
  }
  isModeSupported() {
    return Promise.resolve(true);
  }
  appendFilters(mask) {
    for (const [filter, extensions] of EXTENSIONS) {
      if (mask & filter) {
        extensions.split(" ").forEach(e => this.#extensions.add(e));
      }
    }
  }
  appendFilter(title, filter) {
    for (const part of filter.split(";")) {
      const extension = part.trim().replace(/^\*?\./, "");
      if (/^[\w-]+$/.test(extension)) {
        this.#extensions.add(extension);
      }
    }
  }
  appendRawFilter() {}
  get file() {
    return this.#files[0] ?? null;
  }
  get fileURL() {
    return this.file && Services.io.newFileURI(this.file);
  }
  get files() {
    const files = this.#files[Symbol.iterator]();
    let next = files.next();
    return {
      QueryInterface: ChromeUtils.generateQI(["nsISimpleEnumerator"]),
      hasMoreElements: () => !next.done,
      getNext() {
        const { value } = next;
        next = files.next();
        return value;
      },
    };
  }
  open(callback) {
    const over = paths => {
      this.#files = (paths ?? []).map(p => new lazy.FileUtils.File(p));
      callback?.done(this.#files.length ? Ci.nsIFilePicker.returnOK : Ci.nsIFilePicker.returnCancel);
    };
    // Saving under a name has no question of the browser's: downloads go straight to their folder.
    if (!this.#view || this.mode === Ci.nsIFilePicker.modeSave) {
      Services.tm.dispatchToMainThread(() => over(null));
      return;
    }
    this.#view.ask("Files", {
      many: this.mode === Ci.nsIFilePicker.modeOpenMultiple, folder: this.mode === Ci.nsIFilePicker.modeGetFolder, extensions: [...this.#extensions],
    }, over);
  }
}

/** Every download goes to the download folder, without a question, under a name that is free. */
class Save {
  QueryInterface = ChromeUtils.generateQI(["nsIHelperAppLauncherDialog"]);
  show(launcher) {
    launcher.promptForSaveDestination();
  }
  promptForSaveToFileAsync(launcher, context, name, extension) {
    Promise.resolve(Services.env.get("NIVIUM_DOWNLOADS") || lazy.Downloads.getSystemDownloadsDirectory()).then(folder => {
      const file = new lazy.FileUtils.File(folder);
      if (!file.exists()) {
        file.create(Ci.nsIFile.DIRECTORY_TYPE, 0o755);
      }
      file.append(lazy.DownloadPaths.sanitize(name || `download${extension ?? ""}`) || "download");
      launcher.saveDestinationAvailable(lazy.DownloadPaths.createNiceUniqueFile(file));
    }).catch(e => {
      console.error("gecko: download:", e);
      launcher.saveDestinationAvailable(null);
    });
  }
}

/** Downloads what a page (its window global) links to or shows, whatever it is. */
export function save(url, page) {
  const channel = lazy.NetUtil.newChannel({
    uri: url, loadingPrincipal: page.documentPrincipal,
    contentPolicyType: Ci.nsIContentPolicy.TYPE_SAVEAS_DOWNLOAD,
    securityFlags: Ci.nsILoadInfo.SEC_ALLOW_CROSS_ORIGIN_INHERITS_SEC_CONTEXT,
  });
  if (channel instanceof Ci.nsIPrivateBrowsingChannel) {
    channel.setPrivate(page.browsingContext.usePrivateBrowsing);
  }
  if (channel instanceof Ci.nsIHttpChannel) {
    const ReferrerInfo = Components.Constructor("@mozilla.org/referrer-info;1", "nsIReferrerInfo", "init");
    channel.referrerInfo = new ReferrerInfo(Ci.nsIReferrerInfo.EMPTY, true, page.documentURI);
    channel.loadInfo.cookieJarSettings = page.cookieJarSettings;
  }
  let to;
  channel.asyncOpen({
    QueryInterface: ChromeUtils.generateQI(["nsIStreamListener", "nsIRequestObserver"]),
    onStartRequest(request) {
      if (Components.isSuccessCode(request.status)) {
        const service = Cc["@mozilla.org/uriloader/external-helper-app-service;1"].getService(Ci.nsIExternalHelperAppService);
        to = service.createListener(channel.contentType, channel, page.browsingContext.top, true);
        to.onStartRequest(request);
      }
    },
    onDataAvailable: (...data) => to.onDataAvailable(...data),
    onStopRequest: (...end) => to?.onStopRequest(...end),
  });
}

/** Mozilla's settings server is asked for one list only (askMozilla), and else never: "asking" while it starts, "busy"
 *  until it is there. */
let mozilla = null;
export async function askMozilla(client) {
  mozilla = "asking";
  // It looks at the switch at once, before anything else can.
  const done = client.sync();
  mozilla = "busy";
  try {
    await done;
  } finally {
    mozilla = null;
  }
}

export function register(tell) {
  // (The engine has these switches for its tests, and for companies' rules.)
  const { Utils } = ChromeUtils.importESModule("resource://services-settings/Utils.sys.mjs");
  const { SERVER_URL } = Utils;
  const { REMOTE_SETTINGS_SERVER_URLS } = AppConstants;
  Object.defineProperty(Utils, "shouldSkipRemoteActivity", { get: () => mozilla !== "asking" });
  Object.defineProperty(Utils, "SERVER_URL", { get: () => (mozilla ? REMOTE_SETTINGS_SERVER_URLS[0] : SERVER_URL) });
  // The engine's own actors (dropdowns, autoscroll, error pages ...); two of them must talk to us.
  ChromeUtils.importESModule("resource://gre/modules/ActorManagerParent.sys.mjs");
  ChromeUtils.unregisterWindowActor("Select");
  const page = { messageManagerGroups: ["browsers"], allFrames: true };
  // Also in extensions' popups.
  const all = { ...page, messageManagerGroups: ["browsers", "webext-browsers"] };
  ChromeUtils.registerWindowActor("Select", {
    ...all,
    parent: { esModuleURI: `${HERE}selectParent.sys.mjs` },
    child: { esModuleURI: "resource://gre/actors/SelectChild.sys.mjs", events: { mozshowdropdown: {}, "mozshowdropdown-sourcetouch": {}, mozhidedropdown: { mozSystemGroup: true } } },
  });
  ChromeUtils.registerWindowActor("Prompt", { ...all, parent: { esModuleURI: `${HERE}promptParent.sys.mjs` } });
  const system = { mozSystemGroup: true };
  ChromeUtils.registerWindowActor("NiviumPage", {
    ...all,
    parent: { esModuleURI: `${HERE}pageParent.sys.mjs` },
    child: {
      esModuleURI: `${HERE}page.sys.mjs`,
      events: {
        DOMContentLoaded: {}, DOMLinkAdded: {}, DOMLinkChanged: {}, pageshow: {},
        chromelinkclick: { capture: true, ...system }, contextmenu: system, input: { capture: true, ...system },
      },
    },
  });
  ChromeUtils.registerWindowActor("NiviumHide", {
    ...page,
    parent: { esModuleURI: `${HERE}hideParent.sys.mjs` },
    child: { esModuleURI: `${HERE}hide.sys.mjs`, events: { DOMDocElementInserted: {} } },
  });
  ChromeUtils.registerWindowActor("NiviumParts", {
    messageManagerGroups: ["browsers"],
    parent: { esModuleURI: `${HERE}parts.sys.mjs` },
    child: { esModuleURI: `${HERE}parts.sys.mjs` },
  });
  ChromeUtils.registerProcessActor("NiviumMedia", {
    child: {
      esModuleURI: `${HERE}media.sys.mjs`,
      observers: ["getUserMedia:request", "PeerConnection:request", "recording-device-events", "recording-window-ended"],
    },
  });
  ChromeUtils.registerWindowActor("NiviumCapture", { ...page, parent: { esModuleURI: `${HERE}media.sys.mjs` }, child: { esModuleURI: `${HERE}media.sys.mjs` } });
  ChromeUtils.registerWindowActor("NiviumProtected", {
    ...page,
    parent: { esModuleURI: `${HERE}protected.sys.mjs` },
    child: { esModuleURI: `${HERE}protected.sys.mjs`, observers: ["mediakeys-request"] },
  });
  ChromeUtils.registerWindowActor("NiviumLogins", {
    messageManagerGroups: ["browsers"],
    parent: { esModuleURI: `${HERE}logins.sys.mjs` },
    child: { esModuleURI: `${HERE}logins.sys.mjs`, events: { DOMFormHasPassword: {}, DOMInputPasswordAdded: {} } },
  });
  ChromeUtils.registerWindowActor("NiviumVary", { ...page, child: { esModuleURI: `${HERE}vary.sys.mjs`, events: { DOMWindowCreated: {} } } });
  Services.ppmm.loadProcessScript(`${HERE}workers.js`, true);
  ChromeUtils.registerWindowActor("NiviumFullscreen", {
    ...page,
    parent: { esModuleURI: `${HERE}fullscreen.sys.mjs` },
    child: { esModuleURI: `${HERE}fullscreen.sys.mjs`, events: fullscreenEvents },
  });

  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a01}", "@mozilla.org/filepicker;1", FilePicker);
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a02}", "@mozilla.org/helperapplauncherdialog;1", Save);
  questions.provide();
  address.watch();
  allSchemes();
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a05}", "@mozilla.org/content-dispatch-chooser;1", Chooser);
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a03}", "@mozilla.org/content-permission/prompt;1", Prompt);
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a04}", "@mozilla.org/system-alerts-service;1", Alerts);
  if (AppConstants.platform !== "linux") {
    // The browser shows them on Linux only.
    Services.prefs.getDefaultBranch("").setIntPref("permissions.default.desktop-notification", 2);
  }

  const folder = Services.env.get("NIVIUM_DOWNLOADS");
  if (folder) {
    Services.prefs.getDefaultBranch("").setStringPref("browser.download.dir", folder);
  }
  // The browser lists the downloads.
  const running = new Map();
  // The browser still has those of an engine before this one in its list.
  let count = Math.floor(Date.now() / 1000);
  const report = download => {
    let id = [...running].find(([, d]) => d === download)?.[0];
    if (!id) {
      running.set((id = ++count), download);
    }
    const state = download.succeeded ? "done" : download.canceled ? "cancelled" : download.error ? "failed" : "running";
    tell("Download", { id, path: download.target.path, received: download.currentBytes, total: download.hasProgress ? download.totalBytes : null, state });
  };
  const began = Date.now();
  lazy.Downloads.getList(lazy.Downloads.ALL).then(list => list.addView({
    // Not those of an earlier run, which the engine remembers.
    onDownloadAdded: d => d.startTime >= began && report(d),
    onDownloadChanged: d => d.startTime >= began && report(d),
  }));
  return { cancelDownload: id => running.get(id)?.cancel(), downloading: () => [...running.values()].some(d => !d.stopped) };
}
