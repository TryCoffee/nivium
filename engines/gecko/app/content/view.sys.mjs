// One page of the browser's: a window with a <browser> in it, and what the browser wants to know of it.

import { DeferredTask } from "resource://gre/modules/DeferredTask.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { tabs } from "chrome://nivium/content/tabs.sys.mjs";
import * as fullscreen from "chrome://nivium/content/fullscreen.sys.mjs";
import * as media from "chrome://nivium/content/media.sys.mjs";
import { copyOf } from "chrome://nivium/content/print.sys.mjs";
import * as rules from "chrome://nivium/content/rules.sys.mjs";
import * as sleep from "chrome://nivium/content/sleep.sys.mjs";
import * as tools from "chrome://nivium/content/tools.sys.mjs";

const { STATE_START, STATE_STOP, STATE_IS_NETWORK, STATE_BLOCKED_TRACKING_CONTENT, LOCATION_CHANGE_ERROR_PAGE } = Ci.nsIWebProgressListener;
const MIXED = Ci.nsIWebProgressListener.STATE_LOADED_MIXED_ACTIVE_CONTENT | Ci.nsIWebProgressListener.STATE_LOADED_MIXED_DISPLAY_CONTENT;
const PROGRESS = Ci.nsIWebProgress.NOTIFY_STATE_NETWORK | Ci.nsIWebProgress.NOTIFY_STATE_WINDOW | Ci.nsIWebProgress.NOTIFY_LOCATION;
const PROTOCOLS = ["SSL 3", "TLS 1.0", "TLS 1.1", "TLS 1.2", "TLS 1.3"];
const system = Services.scriptSecurityManager.getSystemPrincipal();
/** How long after the user has left it a page counts as left (ms). */
const LEFT = 10000;
/** Linux: the width of a window nobody sees (../../../../ui/src/chromium/compositor.rs). */
const SMALL = 64;
let count = 0;
/** On macOS: what stands in for a window of the browser's compositor. */
let mac = null;
/** On Windows: what makes a page's window a part of the browser's. */
let win = null;
let numbers = 0;

/** Everything the engine keeps of what it has drawn goes, of all pages: one on screen is drawn anew with its next frame.
 *  The engine does that when it is told that memory is short, and then a lot more: it drops the pages kept for "Back" and
 *  cleans up in all its processes. Whoever does that listens for something else, too, and is not told. */
function forgetDrawn() {
  const listening = topic => [...Services.obs.enumerateObservers(topic)];
  const others = new Set(["cacheservice:empty-cache", "child-gc-request", "user-interaction-inactive", "last-pb-context-exited"].flatMap(listening));
  for (const each of listening("memory-pressure")) {
    if (!others.has(each)) {
      each.observe(null, "memory-pressure", "heap-minimize");
    }
  }
}
let forgetting = null;

export const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");

export class View {
  id;
  /** Its number for extensions. */
  tab = ++count;
  /** The browser's window it is in, by number. */
  group = 0;
  /** It is a window of its own for the extension that made it; for the browser it is a tab. */
  apart = false;
  opener = null;
  /** Its container's number: cookies and storage of its own, for extensions that offer that. */
  userContextId = 0;
  /** When it was last on screen. */
  seen = 0;
  window = null;
  browser = null;
  /** What an extension shows over it (popup.sys.mjs). */
  popup = null;
  /** The address its icon came from. */
  iconUrl = "";
  audible = false;
  #listeners = new Map();
  /** For a window a page has opened: what ties the two together. */
  #from = null;
  #wanted = null;
  /** The browser has asked for another page, which has not begun to load. */
  #going = false;
  /** The address the browser shows. */
  #told = "";
  #visible = true;
  #zoom = 1;
  #muted = false;
  #dark;
  #progress = null;
  #blocked = 0;
  #icon = "";
  /// What the page waits on: number -> function that takes the browser's answer.
  #waiting = new Map();
  #decided = 0;
  /// When the user last clicked or typed here.
  #touched = -Infinity;
  #recording = new Set();
  #closed = false;
  /// When the page came.
  #since = 0;
  /// While its page sleeps: what brings it back.
  #rest = null;
  #input = null;
  #lent = null;
  #place = null;
  /** Windows: the page's window, and where it belongs. */
  #native = 0;
  #put = null;
  /** Until it counts as left. */
  #leaving = 0;
  /** Shown, and not drawn yet. */
  #blank = false;
  /** Once the window is drawn in its own size again. */
  #grown = null;

  constructor(id, dark) {
    this.id = id;
    this.#dark = dark;
    if (Services.appinfo.OS === "Darwin") {
      mac ??= ChromeUtils.importESModule("chrome://nivium/content/mac.sys.mjs");
    } else if (Services.appinfo.OS === "WINNT") {
      win ??= ChromeUtils.importESModule("chrome://nivium/content/win.sys.mjs");
    }
  }

  // ---------------------------------------------------------------- what the browser wants

  navigate(url) {
    this.#wanted = url;
    [this.#going, this.#told] = [true, url];
    if (this.#rest) {
      this.wake(false);
    }
    if (this.browser) {
      this.#load();
    } else if (!this.window) {
      this.open();
    }
  }

  /** Makes its window. `info`: of the page that wants it, and keeps hold of it; `name`: what that one calls it. */
  open(info, name) {
    this.#from = info ? { info, name } : null;
    const args = { view: this };
    args.wrappedJSObject = args;
    const features = "chrome,dialog=no,titlebar=no,resizable,remote,fission,width=1280,height=800";
    this.window = Services.ww.openWindow(null, "chrome://nivium/content/view.xhtml", "_blank", features, args);
  }

  /** As the engine's extensions know a tab's page. */
  get linkedBrowser() {
    return this.browser;
  }

  get visible() {
    return this.#visible;
  }

  get zoomed() {
    return this.#zoom;
  }

  get muted() {
    return this.#muted;
  }

  /** Tells `listener` of the page's progress as long as it is there, with the <browser> first. */
  listen(listener) {
    const each = {
      QueryInterface: ChromeUtils.generateQI(["nsIWebProgressListener", "nsISupportsWeakReference"]),
      onStateChange: (...args) => listener.onStateChange?.(this.browser, ...args),
      onLocationChange: (...args) => listener.onLocationChange?.(this.browser, ...args),
      onProgressChange() {},
      onStatusChange() {},
      onSecurityChange() {},
      onContentBlockingEvent() {},
    };
    this.#listeners.set(listener, each);
    this.browser?.addProgressListener(each, PROGRESS);
  }

  unlisten(listener) {
    const each = this.#listeners.get(listener);
    this.#listeners.delete(listener);
    if (each && this.browser?.webProgress) {
      this.browser.removeProgressListener(each);
    }
  }

  async #load() {
    await rules.ready();
    const url = this.#wanted;
    this.#wanted = null;
    if (url === null || !this.browser) {
      return;
    }
    if (!this.browser.isRemoteBrowser || this.browser.crashed) {
      this.#renew();
    }
    this.browser.fixupAndLoadURIString(url, { triggeringPrincipal: system });
  }

  get asleep() {
    return !!this.#rest;
  }

  /** Something here would be lost, or missed, if the page went. */
  get #busy() {
    const { browser } = this;
    if (!browser?.isRemoteBrowser || browser.crashed || this.#visible || this.#going || this.reloading || this.#progress !== null) {
      return true;
    }
    if (this.audible || this.#recording.size || this.#waiting.size || this.popup || tools.open(this)) {
      return true;
    }
    const page = browser.browsingContext.currentWindowGlobal;
    return !/^(https?|file):/.test(this.url) || !page || page.hasActivePeerConnections?.() || browser.documentContentType === "application/pdf"
      // The user has used it, and it would ask them whether to leave.
      || (browser.hasBeforeUnload && this.#touched > this.#since)
      || Services.perms.testExactPermissionFromPrincipal(browser.contentPrincipal, "desktop-notification") === Services.perms.ALLOW_ACTION;
  }

  /** Nobody has looked at it for long: the page gives its memory back, if nothing is lost by that. */
  async sleep() {
    const { browser } = this;
    const kept = this.asleep || this.#busy ? null : await sleep.keep(browser).catch(e => console.error("gecko: sleep:", e));
    if (kept && this.browser === browser && !this.#busy) {
      const { currentURI, documentURI, contentTitle, contentPrincipal } = browser;
      this.#rest = kept;
      browser.remove();
      // Extensions still ask it for these.
      for (const [name, value] of Object.entries({ currentURI, documentURI, contentTitle, contentPrincipal, isRemoteBrowser: false, webProgress: null })) {
        Object.defineProperty(browser, name, { value, configurable: true });
      }
      tabs.emit("changed", this, "discarded");
      tell("Slept", this.id);
    }
  }

  /** It is there again, where it was. `load`: not if it goes elsewhere at once. */
  wake(load = true) {
    const kept = this.#rest;
    if (!kept) {
      return;
    }
    this.#rest = null;
    this.#renew(true);
    sleep.bring(this.browser, kept, load);
    tabs.emit("changed", this, "discarded");
  }

  /** `fresh`: nothing kept from before is used. */
  reload(fresh) {
    if (this.#rest) {
      this.wake();
      return;
    }
    // Until the page has answered whether it may go.
    this.reloading = true;
    this.window?.setTimeout(() => (this.reloading = false), 1000);
    if (this.browser?.crashed) {
      this.#wanted = this.url;
      this.#load();
    } else if (fresh) {
      this.browser?.reloadWithFlags(Ci.nsIWebNavigation.LOAD_FLAGS_BYPASS_CACHE | Ci.nsIWebNavigation.LOAD_FLAGS_BYPASS_PROXY);
    } else {
      this.browser?.reload();
    }
  }

  /** Loads the page again for something the browser has done, not the user: one that came from a form by its address
   *  alone, so that nothing is sent twice, nor the user asked about it. */
  again() {
    const history = this.browser?.browsingContext?.sessionHistory;
    const entry = history?.count ? history.getEntryAtIndex(history.index) : null;
    if (!entry?.postData) {
      this.reload();
      return;
    }
    const uri = entry.URI.mutate().setRef("").finalize();
    this.browser.loadURI(uri, { triggeringPrincipal: system, loadFlags: Ci.nsIWebNavigation.LOAD_FLAGS_REPLACE_HISTORY });
  }

  get mayObject() {
    return !!this.browser && !this.#rest && !this.browser.crashed && this.browser.hasBeforeUnload;
  }

  /** Tells when the page may go: at once, or once the user agrees to leave what is not saved. */
  async askClose() {
    let go = true;
    if (this.mayObject) {
      try {
        ({ permitUnload: go } = await this.browser.asyncPermitUnload());
      } catch (e) {
        // Asked already: that answer counts.
        return;
      }
    }
    if (go) {
      tell("Closed", this.id);
    }
  }

  mute(on) {
    this.#muted = on;
    this.#settle();
  }

  // The finder's own listener interface.
  onFindResult() {}
  onMatchesCountResult({ total, current }) {
    tell("Found", { view: this.id, matches: Math.max(0, total), active: Math.max(0, current) });
  }

  #query = null;
  find(query, forward) {
    const { finder } = this.browser ?? {};
    if (!finder) {
      return;
    }
    if (this.#query === null) {
      finder.addResultListener(this);
    }
    if (query !== this.#query) {
      this.#query = query;
      finder.caseSensitive = finder.entireWord = false;
      finder.highlight(!!query, query, false);
      finder.fastFind(query, false, false);
    } else {
      finder.findAgain(query, !forward, false, false);
    }
    query ? finder.requestMatchesCount(query, false) : this.onMatchesCountResult({ total: 0, current: 0 });
  }
  stopFind() {
    const { finder } = this.browser ?? {};
    if (finder && this.#query !== null) {
      finder.removeResultListener(this);
      finder.highlight(false, "", false);
      finder.removeSelection();
    }
    this.#query = null;
  }

  zoom(zoom) {
    this.#zoom = zoom;
    if (this.browser?.browsingContext && !this.#rest) {
      this.browser.fullZoom = zoom;
    }
  }

  /** Whether pages are asked for dark colours. (The engine's setting for all pages does nothing here.) */
  dark(dark) {
    this.#dark = dark;
    if (this.browser?.browsingContext) {
      this.browser.browsingContext.prefersColorSchemeOverride = dark ? "dark" : "light";
      // What shows before the first page does.
      this.window.document.documentElement.style.colorScheme = dark ? "dark" : "light";
    }
  }

  show(on) {
    this.#visible = on;
    if (on) {
      this.seen = Date.now();
      this.wake();
    }
    if (!on) {
      this.popup?.close();
    }
    this.#leave();
    this.#blank = on;
    if (this.browser?.browsingContext) {
      this.browser.docShellIsActive = on;
      if (on) {
        this.browser.focus();
        this.#fit();
        this.#whole();
      }
    }
  }

  /** Linux: the window of a page that is shown again is blank until the page has drawn itself anew. The browser shows its
   *  last picture until it hears from here that the new one is on its way. */
  #whole() {
    const { window, browser } = this;
    const tab = browser?.frameLoader?.remoteTab;
    // Again as soon as that has changed.
    if (mac || win || !this.#blank || window.innerWidth <= SMALL || (tab && !tab.hasLayers)) {
      return;
    }
    this.#blank = false;
    const actor = tab && browser.browsingContext.currentWindowGlobal?.getActor("NiviumPage");
    const page = actor?.sendQuery("Drawn").catch(() => {});
    Promise.all([this.#grown, page]).then(() => this.#visible && tell("Whole", this.id));
  }

  /** Some time after the user has left the page, it gives back what it can have again at once. */
  #leave() {
    const { window } = this;
    if (!this.browser) {
      return;
    }
    window.clearTimeout(this.#leaving);
    if (!this.#visible) {
      this.#leaving = window.setTimeout(() => {
        if (!this.#visible && !this.#closed) {
          this.#slim();
          this.#shrink();
        }
      }, LEFT);
    }
  }

  /** Its process cleans up: unpacked pictures, compiled scripts, what is not used any more. Not if a page on screen is in
   *  the same one, nor while there is something to hear. */
  #slim() {
    const process = view => view.browser?.browsingContext?.currentWindowGlobal?.domProcess?.childID;
    const own = process(this);
    if (own && !this.audible && !this.#recording.size && ![...tabs.views.values()].some(v => v.visible && process(v) === own)) {
      this.browser.browsingContext.currentWindowGlobal.getActor("NiviumPage").sendAsyncMessage("Slim");
    }
  }

  /** Linux: what the engine has drawn of a page lies on the graphics card as long as its window is there, 150 MB of it for
   *  a large one. The browser makes the window tiny until the page is shown again, and that goes. The page itself keeps its
   *  size, so that it never notices. */
  #shrink() {
    const { document, innerWidth } = this.window;
    if (mac || win || innerWidth <= SMALL || document.fullscreenElement || tools.open(this)) {
      return;
    }
    const page = document.getElementById("page");
    const { width, height } = page.getBoundingClientRect();
    page.style.cssText = `flex:none;min-width:${width}px;min-height:${height}px`;
    tell("Small", this.id);
  }

  /** The window has another size: its own again, if it was tiny. */
  #sized() {
    if (!this.window) {
      return;
    }
    const { window } = this;
    const { style } = window.document.getElementById("page");
    if (style.flex && window.innerWidth > SMALL) {
      style.cssText = "min-width:0;min-height:0";
      const before = window.windowUtils.lastTransactionId;
      this.#grown = new Promise(done => {
        window.addEventListener("MozAfterPaint", function drawn(event) {
          if (event.transactionId > before) {
            window.removeEventListener("MozAfterPaint", drawn);
            done();
          }
        });
      });
    } else if (style.flex) {
      // Once for all that were left together, and after they have drawn themselves in the new size.
      forgetting ??= new DeferredTask(async () => forgetDrawn(), 300);
      forgetting.disarm();
      forgetting.arm();
    }
    if (this.#visible && Date.now() - this.seen < 2000) {
      this.#fit();
    }
    this.#whole();
  }

  /** A page out of sight puts a new size aside, and nothing reminds it once it is on screen again: one that sits still
   *  would keep its old size, with nothing around it, until something moves. The size often comes in that very moment. */
  #fit() {
    // After the window has laid itself out, which is when the page is told.
    this.window.requestAnimationFrame(() => this.window?.setTimeout(() => {
      const page = this.#visible && this.browser?.browsingContext?.currentWindowGlobal;
      page && page.getActor("NiviumPage").sendAsyncMessage("Fit");
    }));
  }

  exitFullscreen() {
    if (this.window?.document.fullscreenElement) {
      this.window.document.exitFullscreen().catch(() => {});
    }
  }

  /** macOS: where the page goes, and how large (../../../protocol.rs). */
  place(place) {
    this.#place = place;
    if (this.window && this.browser) {
      mac.move(this.window, place);
    }
  }

  /** Windows: the same. */
  put(put) {
    this.#put = put;
    if (this.#native) {
      win.put(this.#native, put);
    }
  }

  /** "Back" or "Forward". */
  go(where) {
    if (where === "Back") {
      this.browser?.goBack();
    } else if (where === "Forward") {
      this.browser?.goForward();
    }
  }

  /** macOS; on Windows only who has the keyboard. */
  input(input) {
    if (this.#native) {
      win.focus(this.#native, input.Focus);
    }
    this.#input?.take(input);
  }

  /** Windows: the user pressed a mouse button or a key here, not over it in the browser. True: it was not for the page. */
  #taken(event) {
    if (event.type === "mousedown") {
      if (this.#put && !this.#put.under) {
        win.focus(this.#native, true);
      }
      tell("Pressed", this.id);
      return false;
    }
    const chord = win.chord(event);
    if (!tabs.chords.has(`${chord.keys} ${chord.key}`)) {
      return false;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    tell("Chord", [this.id, chord]);
    return true;
  }

  #lend() {
    if (this.#place) {
      this.place(this.#place);
    }
    this.#input = new mac.Input(this);
    this.#input.focus(true);
    this.#lent = mac.lend(this.window);
    tell("Layer", [this.id, this.#lent.id]);
    this.window.addEventListener("resize", () => this.#lent && mac.resize(this.#lent, this.window));
  }

  close() {
    this.#closed = true;
    this.popup?.close();
    if (this.#lent) {
      mac.release(this.#lent);
      this.#lent = null;
    }
    for (const answer of [...this.#waiting.values()]) {
      answer(null);
    }
    this.#waiting.clear();
    tools.gone(this);
    win?.gone(this.#native);
    this.#native = 0;
    this.window?.close();
    this.window = this.browser = null;
  }

  // ---------------------------------------------------------------- the window

  /** Its window is there (view.js). */
  loaded(window) {
    if (this.#closed) {
      window.close();
      return;
    }
    window.niviumView = this;
    // The engine tells Firefox's sidebar of extensions' shortcuts for it. We have none.
    window.SidebarController = { updateShortcut() {} };
    window.browserDOMWindow = new NewWindows(this);
    window.docShell.treeOwner.QueryInterface(Ci.nsIInterfaceRequestor).getInterface(Ci.nsIAppWindow).XULBrowserWindow = {
      QueryInterface: ChromeUtils.generateQI(["nsIXULBrowserWindow"]),
      setOverLink: link => tell("Link", [this.id, link]),
      showTooltip() {},
      hideTooltip() {},
    };
    for (const type of ["MozDOMFullscreen:Entered", "MozDOMFullscreen:Exited"]) {
      window.addEventListener(type, () => this.#fullscreen(type.endsWith("Entered")), true);
    }
    // The mouse's buttons for that.
    window.addEventListener("AppCommand", event => this.go(event.command), true);
    window.addEventListener("resize", () => this.#sized());
    window.addEventListener("MozLayerTreeReady", () => this.#whole(), true);
    // The page wants to be in front, after a click on its notification for one.
    window.addEventListener("framefocusrequested", () => this.activate());
    // Keys of the browser's that the page has seen and left alone.
    window.addEventListener("keydown", event => {
      const accel = Services.appinfo.OS === "Darwin" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      const key = { [event.DOM_VK_P]: "Print", [event.DOM_VK_S]: "Save" }[event.keyCode];
      if (!key || !accel || event.shiftKey || event.altKey) {
        return;
      }
      if (!event.isReplyEventFromRemoteContent) {
        event.requestReplyFromRemoteContent();
      } else if (!event.defaultPrevented) {
        tell("Unused", [this.id, key]);
      }
    }, { mozSystemGroup: true });
    for (const type of ["mousedown", "keydown"]) {
      window.addEventListener(type, event => (win && this.#taken(event)) || (this.#touched = ChromeUtils.now()), true);
    }
    this.#renew();
    this.#leave();
    tabs.emit("created", this);
    if (this.#wanted !== null) {
      this.#load();
    }
    if (mac) {
      // Once it is there: then the engine has made what it draws on.
      window.requestAnimationFrame(() => window.setTimeout(() => this.window && this.#lend(), 0));
    }
    if (win) {
      // The engine gives a new window a place and size of its own as it shows it.
      window.requestAnimationFrame(() => this.#put && this.put(this.#put));
    }
  }

  /** Before the window appears (view.js). */
  opening(window) {
    mac?.hide(window);
    if (win) {
      this.#native = win.take(window);
      tell("Layer", [this.id, this.#native]);
    }
  }

  /** `bare`: without the empty page it begins with, which would become part of a history given to it. */
  #renew(bare = false) {
    const { document } = this.window;
    tools.gone(this);
    this.browser?.remove();
    const browser = document.createXULElement("browser");
    const attributes = {
      type: "content", primary: "true", remote: "true", maychangeremoteness: "true", messagemanagergroup: "browsers",
      disablehistory: "false", manualactiveness: "true", style: "flex:1;border:0;margin:0;min-width:0;min-height:0",
    };
    for (const [name, value] of Object.entries(attributes)) {
      browser.setAttribute(name, value);
    }
    browser.toggleAttribute("nodefaultsrc", bare);
    if (this.userContextId) {
      browser.setAttribute("usercontextid", this.userContextId);
    }
    browser.view = this;
    if (this.#from) {
      browser.openWindowInfo = this.#from.info;
      if (this.#from.name) {
        browser.setAttribute("name", this.#from.name);
      }
      this.#from = null;
    }
    this.browser = browser;
    document.getElementById("page").append(browser);
    browser.addEventListener("pagetitlechanged", () => {
      this.#tellTitle();
      tabs.emit("changed", this, "title");
    });
    for (const [type, on] of [["DOMAudioPlaybackStarted", true], ["DOMAudioPlaybackStopped", false]]) {
      browser.addEventListener(type, () => {
        this.audible = on;
        tabs.emit("changed", this, "audible");
      });
    }
    browser.addEventListener("DOMWindowClose", event => {
      event.preventDefault();
      tell("Closed", this.id);
    });
    browser.addEventListener("oop-browser-crashed", () => {
      browser.crashed = true;
      tell("Crashed", [this.id, "The page has crashed"]);
    });
    // The page may go to another process: what is set on the old one must be set again.
    browser.addEventListener("XULFrameLoaderCreated", () => this.#settle());
    browser.addProgressListener(this, Ci.nsIWebProgress.NOTIFY_ALL);
    for (const each of this.#listeners.values()) {
      browser.addProgressListener(each, PROGRESS);
    }
    this.#settle();
  }

  #settle() {
    // Late, of one that is closed already, or sleeps.
    if (!this.browser || this.#rest) {
      return;
    }
    this.browser.docShellIsActive = this.#visible;
    this.browser.fullZoom = this.#zoom;
    this.dark(this.#dark);
    if (this.#muted !== this.browser.audioMuted) {
      this.#muted ? this.browser.mute() : this.browser.unmute();
    }
    if (this.#visible) {
      this.browser.focus();
    }
  }

  #fullscreen(on) {
    fullscreen.changed(this, on);
    tell("Fullscreen", [this.id, on]);
  }

  // ---------------------------------------------------------------- what the browser must know

  get url() {
    return this.browser.currentURI?.spec ?? "";
  }

  QueryInterface = ChromeUtils.generateQI(["nsIWebProgressListener", "nsISupportsWeakReference"]);

  onStateChange(progress, request, flags) {
    if (!progress.isTopLevel || !(flags & STATE_IS_NETWORK)) {
      return;
    }
    if (flags & STATE_START) {
      this.#going = false;
      this.#tellProgress(0.1);
    } else if (flags & STATE_STOP) {
      this.#tellProgress(null);
      this.#tellHistory();
      if (this.#going) {
        this.#tellTitle();
      } else {
        this.stillHere();
      }
    }
  }

  /** What was asked for may not have become a page (a download, stopped, the user stays): the browser shows its address
   *  until it hears which page there is. */
  stillHere() {
    this.#going = false;
    if (this.browser && this.#told !== this.url && (this.url !== "about:blank" || this.browser.canGoBack)) {
      this.#tellUrl(this.url);
    }
    this.#tellTitle();
  }

  #tellUrl(url) {
    this.#told = url;
    tell("Url", [this.id, url]);
  }

  onProgressChange(progress, request, now, all, nowTotal, allTotal) {
    if (allTotal > 0 && this.#progress !== null) {
      this.#tellProgress(Math.min(0.9, 0.1 + 0.8 * (nowTotal / allTotal)));
    }
  }

  #tellProgress(progress) {
    // Not every small step: each one is a frame of the browser's.
    if (progress === this.#progress || (progress > 0.1 && Math.abs(progress - this.#progress) < 0.1)) {
      return;
    }
    this.#progress = progress;
    tell("Progress", [this.id, progress]);
  }

  onLocationChange(progress, request, location, flags) {
    if (!progress.isTopLevel || (location.spec === "about:blank" && !this.browser.canGoBack)) {
      return;
    }
    if (!(flags & Ci.nsIWebProgressListener.LOCATION_CHANGE_SAME_DOCUMENT)) {
      this.#blocked = 0;
      this.#since = ChromeUtils.now();
      this.#icon = this.iconUrl = "";
      this.popup?.close();
      tell("Blocked", [this.id, 0]);
      this.#forget();
    }
    this.#tellUrl(location.spec);
    this.permissions();
    if (flags & LOCATION_CHANGE_ERROR_PAGE) {
      const problem = this.browser.documentURI?.spec.startsWith("about:certerror") ? "Certificate" : "NotLoaded";
      tell("Connection", { view: this.id, protocol: "", chain: [], mixed: false, problem });
    } else if (!(flags & Ci.nsIWebProgressListener.LOCATION_CHANGE_SAME_DOCUMENT) && !location.schemeIs("https")) {
      // Back from a warning, for one: what was said of that is over.
      tell("Connection", { view: this.id, protocol: "", chain: [], mixed: false, problem: null });
    }
    this.#tellHistory();
    // A page brought back from memory has its title already, and announces none.
    if (this.browser.contentTitle) {
      this.#tellTitle();
    }
  }

  #tellTitle() {
    if (this.browser) {
      tell("Title", [this.id, this.browser.contentTitle]);
    }
  }

  #tellHistory() {
    if (this.browser) {
      tell("History", { view: this.id, back: this.browser.canGoBack, forward: this.browser.canGoForward });
    }
  }

  onSecurityChange() {
    const { secInfo: info, state } = this.browser.securityUI ?? {};
    if (!info) {
      return;
    }
    // Neither has it when the user let it through.
    const chain = [info.succeededCertChain, info.failedCertChain].find(c => c?.length) ?? [info.serverCert].filter(Boolean);
    // The user may have gone on past the engine's warning.
    const problem = info.overridableErrorCategory === Ci.nsITransportSecurityInfo.ERROR_UNSET ? null : "Certificate";
    tell("Connection", { view: this.id, protocol: PROTOCOLS[info.protocolVersion] ?? "TLS", chain: chain.map(c => hex(c.getRawDER())), mixed: !!(state & MIXED), problem });
  }

  onContentBlockingEvent(progress, request, event) {
    if (!(event & STATE_BLOCKED_TRACKING_CONTENT)) {
      return;
    }
    const log = JSON.parse(this.browser.browsingContext.currentWindowGlobal?.contentBlockingLog ?? "{}");
    const hosts = Object.entries(log).filter(([, entries]) => entries.some(([state, blocked]) => blocked && state === STATE_BLOCKED_TRACKING_CONTENT));
    if (hosts.length !== this.#blocked) {
      this.#blocked = hosts.length;
      tell("Blocked", [this.id, hosts.length]);
    }
  }

  onStatusChange() {}

  /** `candidates`: the page's icons, best first. */
  async icon(candidates, principal) {
    const key = candidates.join(" ");
    if (key === this.#icon) {
      return;
    }
    this.#icon = key;
    for (const url of candidates) {
      const png = await picture(this.window, url, principal).catch(() => null);
      if (this.#icon !== key || !this.window) {
        return;
      }
      if (png) {
        this.iconUrl = url;
        tabs.emit("changed", this, "favIconUrl");
        tell("Icon", [this.id, hex(png)]);
        return;
      }
    }
  }

  // ---------------------------------------------------------------- what the browser shows for the page

  /** Asks the browser; `answer` gets what the user said, or null. */
  ask(kind, message, answer) {
    const id = ++numbers;
    this.#waiting.set(id, answer);
    tell(kind, { view: this.id, id, ...message });
    return id;
  }

  reply(id, value) {
    const answer = this.#waiting.get(id);
    this.#waiting.delete(id);
    answer?.(value);
    return !!answer;
  }

  /** The page needs no answer any more. */
  withdraw(id) {
    if (this.#waiting.delete(id)) {
      tell("Gone", { view: this.id, id });
    }
  }

  #forget() {
    for (const [id, answer] of [...this.#waiting]) {
      this.withdraw(id);
      answer(null);
    }
  }

  /** `entries`: { label, enabled, chosen, run }, { heading } or null for a line. With `below` instead of `run`: opens those. */
  menu(at, entries, dismissed = () => {}) {
    if (this.#lent || win) {
      // Counted from the screen's corner; on Linux a page's window is always there.
      const { mozInnerScreenX: x, mozInnerScreenY: y, devicePixelRatio: scale } = this.window;
      at = [at[0] - x * scale, at[1] - y * scale, at[2], at[3]];
    }
    const items = entries.map(e => {
      if (!e) {
        return "Line";
      }
      return e.heading !== undefined ? { Heading: e.heading } : { Entry: { label: e.label, enabled: e.enabled !== false, chosen: !!e.chosen } };
    });
    return this.ask("Menu", { at: at.map(Math.round), items }, item => {
      const entry = item === null || item === undefined ? null : entries[item];
      if (entry?.below) {
        this.menu(at, entry.below, dismissed);
        return;
      }
      entry?.run?.();
      dismissed(!entry?.run);
    });
  }

  /** A link for another program. */
  outside(url, site) {
    tell("Outside", { view: this.id, site, url, clicked: ChromeUtils.now() - this.#touched < 5000 });
  }

  /** What its site has been given or refused. */
  permissions() {
    const list = media.decided(this.browser?.contentPrincipal);
    if (list.length || this.#decided) {
      tell("Permissions", { view: this.id, list });
    }
    this.#decided = list.length;
  }

  /** `page` (or a frame in it) uses the camera or the microphone, or no longer does. */
  recording(page, on) {
    const before = this.#recording.size;
    if (on) {
      this.#recording.add(page);
    } else {
      this.#recording.delete(page);
    }
    if (!before !== !this.#recording.size) {
      tell("Recording", [this.id, !before]);
    }
  }

  /** To the front. */
  activate() {
    tell("Activate", this.id);
  }

  /** Closes its tab. */
  leave() {
    tell("Closed", this.id);
  }

  newTab(url, behind) {
    tell("NewTab", { view: this.id, url, behind });
  }
}

/** Pages that want a window get a tab. Those that keep hold of it (to sign in with another site, say) get its page at
 *  once, tied to theirs; of the rest the browser needs only the address. */
class NewWindows {
  #view;
  constructor(view) {
    this.#view = view;
  }

  QueryInterface = ChromeUtils.generateQI(["nsIBrowserDOMWindow"]);

  #open(uri, info, where, name) {
    const behind = where === Ci.nsIBrowserDOMWindow.OPEN_NEWTAB_BACKGROUND;
    if (where === Ci.nsIBrowserDOMWindow.OPEN_PRINT_BROWSER) {
      return copyOf(this.#view, info);
    }
    if (!info) {
      if (uri && uri.spec !== "about:blank") {
        this.#view.newTab(uri.spec, behind);
      }
      return null;
    }
    const view = tabs.open({ by: this.#view, url: uri?.spec, behind, info, name });
    // The engine wants the page now: its window needs a moment.
    Services.tm.spinEventLoopUntil("nivium: a page's window", () => view.browser || !view.window || view.window.closed);
    return view.browser;
  }

  createContentWindow(uri, info, where) {
    return this.#open(uri, info, where)?.browsingContext ?? null;
  }
  createContentWindowInFrame(uri, params, where, flags, name) {
    return this.#open(uri, params.openWindowInfo, where, name);
  }
  openURI(uri, info, where) {
    return this.#open(uri, null, where);
  }
  openURIInFrame(uri, params, where) {
    return this.#open(uri, null, where);
  }
  canClose() {
    return true;
  }
  get tabCount() {
    return 1;
  }
}

/** The icon at this address as PNG, 64 pixels at most. */
export async function picture(window, url, principal) {
  const channel = Services.io.newChannelFromURI(Services.io.newURI(url), null, principal, principal,
    Ci.nsILoadInfo.SEC_ALLOW_CROSS_ORIGIN_INHERITS_SEC_CONTEXT, Ci.nsIContentPolicy.TYPE_INTERNAL_IMAGE_FAVICON);
  const { NetUtil } = ChromeUtils.importESModule("resource://gre/modules/NetUtil.sys.mjs");
  const [bytes, type] = await new Promise((resolve, reject) => {
    NetUtil.asyncFetch(channel, (stream, status, request) => {
      if (!Components.isSuccessCode(status) || (request instanceof Ci.nsIHttpChannel && !request.requestSucceeded)) {
        reject(status);
        return;
      }
      const binary = Cc["@mozilla.org/binaryinputstream;1"].createInstance(Ci.nsIBinaryInputStream);
      binary.setInputStream(stream);
      let size = 0;
      try {
        size = stream.available();
      } catch {
        // With nothing in it, it is closed already.
      }
      size && size < 4_000_000 ? resolve([new Uint8Array(binary.readByteArray(size)), request.contentType]) : reject(size);
    });
  });
  const image = new window.Image();
  const address = window.URL.createObjectURL(new window.Blob([bytes], { type }));
  try {
    image.src = address;
    await image.decode();
    const size = Math.min(64, Math.max(image.naturalWidth, image.naturalHeight) || 64);
    const canvas = window.document.createElementNS("http://www.w3.org/1999/xhtml", "canvas");
    canvas.width = canvas.height = type.includes("svg") ? 64 : size;
    canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
    const png = await new Promise(resolve => canvas.toBlob(resolve, "image/png"));
    return new Uint8Array(await png.arrayBuffer());
  } finally {
    window.URL.revokeObjectURL(address);
  }
}
