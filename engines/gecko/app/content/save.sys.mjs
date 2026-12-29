// Saving a page: the browser asks the user where, the page is put together in the helper's own folder, and the browser
// takes it from there. What is not HTML (a picture, a PDF) is downloaded like anything else.

import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { save as download } from "chrome://nivium/content/services.sys.mjs";

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  DownloadPaths: "resource://gre/modules/DownloadPaths.sys.mjs",
  FileUtils: "resource://gre/modules/FileUtils.sys.mjs",
});

const { STATE_STOP, STATE_IS_NETWORK } = Ci.nsIWebProgressListener;
const Flags = Ci.nsIWebBrowserPersist;
/** By extension. */
const KINDS = new Map([["text/html", ".html"], ["application/xhtml+xml", ".xhtml"]]);
/** Being put together, by the question about where. */
const running = new Map();

export const saving = () => running.size > 0;
export const cancel = id => running.get(id)?.cancelSave();

/** The page with what belongs to it, which goes into a folder beside `path`. */
function make(id, page, path) {
  const file = new lazy.FileUtils.File(path);
  const parts = file.clone();
  parts.leafName = `${file.leafName.replace(/(.)\.[^.]*$/, "$1")}_files`;
  const persist = Cc["@mozilla.org/embedding/browser/nsWebBrowserPersist;1"].createInstance(Flags);
  persist.persistFlags = Flags.PERSIST_FLAGS_REPLACE_EXISTING_FILES | Flags.PERSIST_FLAGS_FROM_CACHE | Flags.PERSIST_FLAGS_AUTODETECT_APPLY_CONVERSION;
  running.set(id, persist);
  return new Promise(resolve => {
    persist.progressListener = {
      QueryInterface: ChromeUtils.generateQI(["nsIWebProgressListener", "nsISupportsWeakReference"]),
      onStateChange(progress, request, flags, status) {
        if (flags & STATE_STOP && flags & STATE_IS_NETWORK) {
          resolve(Components.isSuccessCode(status));
        }
      },
      onProgressChange() {},
      onLocationChange() {},
      onStatusChange() {},
      onSecurityChange() {},
      onContentBlockingEvent() {},
    };
    const { ENCODE_FLAGS_ENCODE_BASIC_ENTITIES: entities, ENCODE_FLAGS_DISALLOW_LINE_BREAKING: lines } = Flags;
    persist.saveDocument(page, Services.io.newFileURI(file), parts, page.contentType, entities | lines, 80);
  }).finally(() => running.delete(id));
}

export async function save(view) {
  const { browser } = view;
  // As it is now: the user may take their time to say where.
  const page = await new Promise((onDocumentReady, onError) => browser.frameLoader.startPersistence(null, { onDocumentReady, onError }));
  const kind = KINDS.get(page.contentType);
  if (!kind) {
    download(page.documentURI, browser.browsingContext.currentWindowGlobal);
    return;
  }
  const name = lazy.DownloadPaths.sanitize(page.title.trim().slice(0, 120)) || browser.currentURI.asciiHost || "page";
  const id = view.ask("Save", { name: name + kind }, async path => {
    const ok = path && (await make(id, page, path).catch(e => console.error("gecko: save:", e)));
    tell("Saved", { view: view.id, id, ok: !!ok });
  });
}
