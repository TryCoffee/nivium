/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// What the engine's extension system must know of an application's tabs and windows (its ext-tabs-base.js). After
// ext-android.js of Firefox for Android, where, as here, every tab is a window of the engine's. Unlike there, extensions
// see the tabs in the browser's own windows: a window's number is that of the browser's window (`View.group`).

ChromeUtils.defineESModuleGetters(this, {
  PrivateBrowsingUtils: "resource://gre/modules/PrivateBrowsingUtils.sys.mjs",
});
// The channels between the engine's processes, extensions' among them. They must be known before the first extension's page
// opens (this file is always read before that): one that opened too early never ended its start, and had no part in pages.
ChromeUtils.importESModule("resource://gre/modules/ActorManagerParent.sys.mjs");
var { tabs: pages } = ChromeUtils.importESModule("chrome://nivium/content/tabs.sys.mjs");
var { ExtensionCommon } = ChromeUtils.importESModule("resource://gre/modules/ExtensionCommon.sys.mjs");
var { ExtensionUtils } = ChromeUtils.importESModule("resource://gre/modules/ExtensionUtils.sys.mjs");
var { DefaultMap, DefaultWeakMap, ExtensionError } = ExtensionUtils;
var { defineLazyGetter } = ExtensionCommon;

const viewOf = window => window?.niviumView;

class WindowTracker extends WindowTrackerBase {
  isBrowserWindow(window) {
    return window.document.documentElement.getAttribute("windowtype") === "nivium:view";
  }

  get topWindow() {
    return pages.active?.window ?? null;
  }

  /** Private tabs have a process of their own. */
  get topNonPBWindow() {
    const window = this.topWindow;
    return window && !PrivateBrowsingUtils.isWindowPrivate(window) ? window : null;
  }

  getId(window) {
    return viewOf(window)?.group ?? -1;
  }

  /** That of the page on screen there stands for the browser's window. */
  getWindow(id, context, strict = true) {
    if (id === WindowBase.WINDOW_ID_CURRENT) {
      return this.getCurrentWindow(context);
    }
    const window = pages.top(id)?.window;
    if (window && (!context || context.canAccessWindow(window))) {
      return window;
    }
    if (strict) {
      throw new ExtensionError(`Invalid window ID: ${id}`);
    }
    return undefined;
  }

  addProgressListener(window, listener) {
    viewOf(window)?.listen(listener);
  }

  removeProgressListener(window, listener) {
    viewOf(window)?.unlisten(listener);
  }
}

class TabTracker extends TabTrackerBase {
  init() {
    if (this.initialized) {
      return;
    }
    this.initialized = true;
    pages.on("created", (_, nativeTab) => this.emit("tab-created", { nativeTab }));
    pages.on("removed", (_, nativeTab) => {
      this.emit("tab-removed", { nativeTab, tabId: nativeTab.tab, windowId: nativeTab.group, isWindowClosing: false });
    });
  }

  getId(nativeTab) {
    return nativeTab.tab;
  }

  getTab(id, otherwise = undefined) {
    const found = [...pages.views.values()].find(v => v.tab === id && v.browser);
    if (found) {
      return found;
    }
    if (otherwise !== undefined) {
      return otherwise;
    }
    throw new ExtensionError(`Invalid tab ID: ${id}`);
  }

  getTabForBrowser(browser) {
    const { view } = browser ?? {};
    return view?.browser === browser ? view : null;
  }

  /** Also of a popup, which is in no tab. */
  getBrowserData(browser) {
    const { view } = browser ?? {};
    return { tabId: this.getTabForBrowser(browser)?.tab ?? -1, windowId: view?.group ?? -1 };
  }

  get activeTab() {
    return pages.active;
  }
}

const windowTracker = new WindowTracker();
const tabTracker = new TabTracker();
Object.assign(global, { tabTracker, windowTracker });

class Tab extends TabBase {
  get _favIconUrl() {
    return this.nativeTab.iconUrl || undefined;
  }

  get attention() {
    return false;
  }

  get audible() {
    return this.nativeTab.audible;
  }

  get autoDiscardable() {
    return false;
  }

  get browser() {
    return this.nativeTab.browser;
  }

  get discarded() {
    // One that has given its memory back is none of the engine's any more.
    return false;
  }

  get cookieStoreId() {
    return getCookieStoreIdForTab(this, this.nativeTab);
  }

  get openerTabId() {
    const { opener } = this.nativeTab;
    return opener?.browser ? opener.tab : undefined;
  }

  get height() {
    return this.browser.clientHeight;
  }

  get width() {
    return this.browser.clientWidth;
  }

  get incognito() {
    return PrivateBrowsingUtils.isBrowserPrivate(this.browser);
  }

  get index() {
    return pages.in(this.nativeTab.group).indexOf(this.nativeTab);
  }

  get mutedInfo() {
    return { muted: this.nativeTab.muted };
  }

  get lastAccessed() {
    return this.active ? Date.now() : this.nativeTab.seen;
  }

  get pinned() {
    return false;
  }

  get active() {
    return pages.top(this.nativeTab.group) === this.nativeTab;
  }

  get highlighted() {
    return this.active;
  }

  get status() {
    return this.browser.webProgress?.isLoadingDocument ? "loading" : "complete";
  }

  get successorTabId() {
    return -1;
  }

  get groupId() {
    return -1;
  }

  get splitViewId() {
    return -1;
  }

  get window() {
    return this.nativeTab.window;
  }

  get windowId() {
    return this.nativeTab.group;
  }

  get isArticle() {
    return false;
  }

  get isInReaderMode() {
    return false;
  }

  get hidden() {
    return false;
  }

  get sharingState() {
    return { screen: undefined, microphone: false, camera: false };
  }
}

/** What a button has been given for single tabs; gone with their page. */
class TabContext extends EventEmitter {
  #data = new WeakMap();

  constructor(prototypeOf) {
    super();
    this.prototypeOf = prototypeOf;
    windowTracker.addListener("progress", this);
    this.shown = (_, view) => this.emit("tab-select", view);
    pages.on("shown", this.shown);
  }

  onLocationChange(browser, progress, request, location, flags) {
    const view = tabTracker.getTabForBrowser(browser);
    if (view && progress.isTopLevel) {
      // Not when only the part after # changed, say.
      this.emit("location-change", view, !(flags & Ci.nsIWebProgressListener.LOCATION_CHANGE_SAME_DOCUMENT));
    }
  }

  get(target) {
    if (!this.#data.has(target)) {
      this.#data.set(target, Object.create(this.prototypeOf(target)));
    }
    return this.#data.get(target);
  }

  clear(target) {
    this.#data.delete(target);
  }

  shutdown() {
    windowTracker.removeListener("progress", this);
    pages.off("shown", this.shown);
  }
}

class Window extends WindowBase {
  get #group() {
    return windowTracker.getId(this.window);
  }

  /** A tab may have moved to another window. */
  get id() {
    return this.#group;
  }
  set id(_) {}

  get type() {
    return "normal";
  }

  get focused() {
    return this.isLastFocused;
  }

  get isLastFocused() {
    return this.#group === pages.active?.group;
  }

  isCurrentFor(context) {
    return this.#group === windowTracker.getId(windowTracker.getCurrentWindow(context));
  }

  get top() {
    return this.window.screenY;
  }

  get left() {
    return this.window.screenX;
  }

  get width() {
    return this.window.outerWidth;
  }

  get height() {
    return this.window.outerHeight;
  }

  get incognito() {
    return PrivateBrowsingUtils.isWindowPrivate(this.window);
  }

  get alwaysOnTop() {
    return false;
  }

  get state() {
    return "normal";
  }

  get _title() {
    return this.activeTab?._title;
  }

  *getTabs() {
    for (const view of pages.in(this.#group)) {
      const tab = this.extension.tabManager.getWrapper(view);
      if (tab) {
        yield tab;
      }
    }
  }

  *getHighlightedTabs() {
    const { activeTab } = this;
    if (activeTab) {
      yield activeTab;
    }
  }

  get activeTab() {
    const view = pages.top(this.#group);
    return view && this.extension.tabManager.getWrapper(view);
  }

  getTabAtIndex(index) {
    const view = pages.in(this.#group)[index];
    return view && this.extension.tabManager.getWrapper(view);
  }
}

class TabManager extends TabManagerBase {
  get(id, otherwise = undefined) {
    const view = tabTracker.getTab(id, otherwise);
    return view ? this.getWrapper(view) : otherwise;
  }

  addActiveTabPermission(view = tabTracker.activeTab) {
    return super.addActiveTabPermission(view);
  }

  revokeActiveTabPermission(view = tabTracker.activeTab) {
    return super.revokeActiveTabPermission(view);
  }

  canAccessTab(view) {
    return !!view.browser && (this.extension.privateBrowsingAllowed || !PrivateBrowsingUtils.isBrowserPrivate(view.browser));
  }

  wrapTab(view) {
    return new Tab(this.extension, view, view.tab);
  }
}

class WindowManager extends WindowManagerBase {
  get(id, context) {
    return this.getWrapper(windowTracker.getWindow(id, context));
  }

  *getAll(context) {
    for (const group of pages.groups) {
      const window = pages.top(group)?.window;
      const wrapped = window && this.canAccessWindow(window, context) && this.getWrapper(window);
      if (wrapped) {
        yield wrapped;
      }
    }
  }

  wrapWindow(window) {
    return new Window(this.extension, window, windowTracker.getId(window));
  }
}

extensions.on("startup", (_, extension) => {
  defineLazyGetter(extension, "tabManager", () => new TabManager(extension));
  defineLazyGetter(extension, "windowManager", () => new WindowManager(extension));
});

// An extension that ends takes its pages along.
extensions.on("page-shutdown", (_, context) => {
  const view = context.viewType === "tab" && tabTracker.getTabForBrowser(context.xulBrowser);
  if (view && context.extension.hasShutdown) {
    view.leave();
  }
});

/** Opens a page an extension wants; resolves to its tab. */
global.openTab = async (context, url, { active = true, by = null, group, cookieStoreId, apart } = {}) => {
  const container = cookieStoreId ? getUserContextIdForCookieStoreId(context.extension, cookieStoreId) : 0;
  const view = pages.open({ url, by, behind: !active, group, container, apart });
  await ExtensionUtils.promiseEvent(view.window, "load", true);
  if (url) {
    loadInTab(context, view, url);
  }
  tabTracker.addTabReadyBlocker(view);
  return view;
};

global.loadInTab = (context, view, url) => {
  let { principal } = context;
  let loadFlags = Ci.nsIWebNavigation.LOAD_FLAGS_NONE;
  const about = url.startsWith("about:");
  if (about || (ExtensionUtils.isExtensionUrl(url) && !context.checkLoadURL(url, { dontReportErrors: true }))) {
    principal = Services.scriptSecurityManager.getLoadContextContentPrincipal(Services.io.newURI(url), view.browser.loadContext);
  }
  if (about) {
    loadFlags |= Ci.nsIWebNavigation.LOAD_FLAGS_DISALLOW_INHERIT_PRINCIPAL;
  }
  view.browser.fixupAndLoadURIString(url, { loadFlags, triggeringPrincipal: principal });
};

/** The address, or an error for one the extension may not open. */
global.mayOpen = (context, url) => {
  const whole = context.uri.resolve(url);
  if (!ExtensionUtils.isExtensionUrl(whole) && !context.checkLoadURL(whole, { dontReportErrors: true })) {
    throw new ExtensionError(`Illegal URL: ${whole}`);
  }
  return whole;
};

global.openOptionsPage = extension => {
  const url = extension.optionsPageProperties?.page;
  if (!url) {
    throw new ExtensionError("No options page");
  }
  // One that is open already is enough.
  const open = [...pages.views.values()].find(v => v.browser?.currentURI?.specIgnoringRef === url);
  open ? open.activate() : pages.open({ url }).navigate(url);
};

Object.assign(global, { Tab, TabContext, Window, pages, viewOf });
