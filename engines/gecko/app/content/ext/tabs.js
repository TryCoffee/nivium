/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// The tabs API. After ext-tabs.js of Firefox, for Android and for the desktop.

const RESTRICTED = new Set(["url", "favIconUrl", "title"]);

this.tabs = class extends ExtensionAPIPersistent {
  /** An event of the tab tracker's, for tabs the extension may see. */
  #tracked(event, send) {
    return ({ fire }) => {
      const listener = (_, data) => {
        if (this.extension.tabManager.canAccessTab(data.nativeTab)) {
          send(fire, data);
        }
      };
      tabTracker.on(event, listener);
      return { unregister: () => tabTracker.off(event, listener), convert: other => (fire = other) };
    };
  }

  #activated(send) {
    return ({ fire }) => {
      let before = new Map();
      const listener = (_, view) => {
        const last = before.get(view.group);
        before.set(view.group, view.tab);
        if (last !== view.tab && this.extension.tabManager.canAccessTab(view)) {
          send(fire, view, last);
        }
      };
      pages.on("shown", listener);
      return { unregister: () => pages.off("shown", listener), convert: other => (fire = other) };
    };
  }

  PERSISTENT_EVENTS = {
    onActivated: this.#activated((fire, view, previousTabId) => fire.async({ tabId: view.tab, windowId: view.group, previousTabId })),
    onHighlighted: this.#activated((fire, view) => fire.async({ tabIds: [view.tab], windowId: view.group })),
    onCreated: this.#tracked("tab-created", (fire, { nativeTab }) => fire.async(this.extension.tabManager.convert(nativeTab))),
    onRemoved: ({ fire }) => {
      // Its page is gone by now: nothing can be asked of it.
      const listener = (_, { tabId, windowId, isWindowClosing }) => fire.async(tabId, { windowId, isWindowClosing });
      tabTracker.on("tab-removed", listener);
      return { unregister: () => tabTracker.off("tab-removed", listener), convert: other => (fire = other) };
    },
    onUpdated: ({ fire, context }, [wanted] = []) => {
      const { tabManager } = this.extension;
      const urls = wanted?.urls && new MatchPatternSet(wanted.urls, { restrictSchemes: false });
      const properties = wanted?.properties && new Set(wanted.properties);
      const matches = tab => {
        if (wanted?.tabId != null && tab.id !== wanted.tabId) {
          return false;
        }
        if (wanted?.windowId != null) {
          const id = wanted.windowId === Window.WINDOW_ID_CURRENT ? windowTracker.getId(windowTracker.getTopWindow(context)) : wanted.windowId;
          if (tab.windowId !== id) {
            return false;
          }
        }
        return !urls || (tab.hasTabPermission && urls.matches(tab._uri));
      };
      const send = (view, all) => {
        const tab = tabManager.canAccessTab(view) && tabManager.getWrapper(view);
        if (!tab || !matches(tab)) {
          return;
        }
        const changed = Object.entries(all).filter(([name]) => (!properties || properties.has(name)) && (!RESTRICTED.has(name) || tab.hasTabPermission));
        if (changed.length) {
          fire.async(tab.id, Object.fromEntries(changed), tab.convert());
        }
      };
      const onStatus = ({ browser, status, url }) => {
        const view = tabTracker.getTabForBrowser(browser);
        if (view) {
          send(view, url ? { status, url } : { status });
        }
      };
      const onChange = (_, view, what) => {
        const tab = view.browser && tabManager.canAccessTab(view) && tabManager.getWrapper(view);
        if (tab) {
          send(view, { [what]: tab[RESTRICTED.has(what) ? `_${what}` : what] });
        }
      };
      windowTracker.addListener("status", onStatus);
      pages.on("changed", onChange);
      return {
        unregister() {
          windowTracker.removeListener("status", onStatus);
          pages.off("changed", onChange);
        },
        convert(other, otherContext) {
          fire = other;
          context = otherContext;
        },
      };
    },
  };

  getAPI(context) {
    const { extension } = context;
    const { tabManager } = extension;
    const orActive = id => (id == null ? tabTracker.activeTab : tabTracker.getTab(id));
    const event = name => new EventManager({ context, module: "tabs", event: name, extensionApi: this }).api();
    // What the browser has no such thing for.
    const never = name => new EventManager({ context, name: `tabs.${name}`, register: () => () => {} }).api();
    const cannot = what => async () => {
      throw new ExtensionError(`${what} is not possible in this browser`);
    };
    const ready = async id => {
      const view = orActive(id);
      const tab = view && tabManager.getWrapper(view);
      if (!tab) {
        throw new ExtensionError(id == null ? "Cannot access activeTab" : `Invalid tab ID: ${id}`);
      }
      await tabTracker.awaitTabReady(view);
      return tab;
    };
    const shot = async (view, options) => {
      await tabTracker.awaitTabReady(view);
      return tabManager.wrapTab(view).capture(context, view.browser.fullZoom, options);
    };

    return {
      tabs: {
        onActivated: event("onActivated"),
        onCreated: event("onCreated"),
        onHighlighted: event("onHighlighted"),
        onRemoved: event("onRemoved"),
        onUpdated: event("onUpdated"),
        onAttached: never("onAttached"),
        onDetached: never("onDetached"),
        onReplaced: never("onReplaced"),
        onMoved: never("onMoved"),
        onZoomChange: never("onZoomChange"),

        async create({ active, url, openerTabId, windowId, cookieStoreId } = {}) {
          const by = openerTabId == null ? null : tabTracker.getTab(openerTabId);
          const group = windowId == null || windowId === Window.WINDOW_ID_CURRENT ? undefined : windowTracker.getId(windowTracker.getWindow(windowId, context));
          const view = await openTab(context, url == null ? "about:blank" : mayOpen(context, url), { active: active ?? true, by, group, cookieStoreId });
          return tabManager.convert(view);
        },

        async duplicate(id) {
          const view = tabTracker.getTab(id);
          return tabManager.convert(await openTab(context, view.url, { by: view, cookieStoreId: view.userContextId ? getCookieStoreIdForContainer(view.userContextId) : undefined }));
        },

        async remove(ids) {
          [].concat(ids).map(id => tabTracker.getTab(id)).forEach(view => view.leave());
        },

        async update(id, { active, highlighted, url } = {}) {
          const view = orActive(id);
          if (url != null) {
            loadInTab(context, view, mayOpen(context, url));
          }
          if (active || highlighted) {
            view.activate();
          }
          return tabManager.convert(view);
        },

        async highlight({ tabs, windowId }) {
          const window = windowTracker.getWindow(windowId ?? Window.WINDOW_ID_CURRENT, context);
          const view = pages.in(windowTracker.getId(window))[[].concat(tabs)[0]];
          if (!view) {
            throw new ExtensionError(`No tab at index: ${tabs}`);
          }
          view.activate();
          return extension.windowManager.convert(window, { populate: true });
        },

        async reload(id, options) {
          const flags = options?.bypassCache ? Ci.nsIWebNavigation.LOAD_FLAGS_BYPASS_CACHE : Ci.nsIWebNavigation.LOAD_FLAGS_NONE;
          orActive(id).browser.reloadWithFlags(flags);
        },

        async get(id) {
          return tabManager.get(id).convert();
        },

        async getCurrent() {
          return context.tabId > 0 ? tabManager.get(context.tabId).convert() : undefined;
        },

        async query(query) {
          return Array.from(tabManager.query(query, context), tab => tab.convert());
        },

        async captureTab(id, options) {
          return shot(orActive(id), options);
        },

        async captureVisibleTab(windowId, options) {
          const view = pages.top(windowTracker.getId(windowId == null ? windowTracker.topWindow : windowTracker.getWindow(windowId, context)));
          if (!extension.hasPermission("<all_urls>") && !tabManager.getWrapper(view)?.hasActiveTabPermission) {
            throw new ExtensionError("Missing activeTab permission");
          }
          return shot(view, options);
        },

        async detectLanguage(id) {
          return (await (await ready(id)).queryContent("DetectLanguage", {}))[0];
        },
        async executeScript(id, details) {
          return (await ready(id)).executeScript(context, details);
        },
        async insertCSS(id, details) {
          return (await ready(id)).insertCSS(context, details);
        },
        async removeCSS(id, details) {
          return (await ready(id)).removeCSS(context, details);
        },

        async goBack(id) {
          orActive(id).browser.goBack(false);
        },
        async goForward(id) {
          orActive(id).browser.goForward(false);
        },

        async getZoom(id) {
          return orActive(id).zoomed;
        },
        async getZoomSettings() {
          return { mode: "automatic", scope: "per-origin", defaultZoomFactor: 1 };
        },

        // Nothing to do, and nothing lost.
        async warmup() {},
        async discard(ids) {
          await Promise.all([].concat(ids).map(id => tabTracker.getTab(id).sleep()));
        },
        async move(ids) {
          return [].concat(ids).map(id => tabManager.get(id).convert());
        },

        setZoom: cannot("Setting the zoom"),
        setZoomSettings: cannot("Setting the zoom"),
        toggleReaderMode: cannot("A reader mode"),
        print: cannot("Printing"),
        printPreview: cannot("Printing"),
        saveAsPDF: cannot("Saving as PDF"),
        show: cannot("Hiding tabs"),
        hide: cannot("Hiding tabs"),
        moveInSuccession: cannot("An order of tabs"),
        group: cannot("Grouping tabs"),
        ungroup: cannot("Grouping tabs"),
      },
    };
  }
};
