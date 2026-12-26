/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// The windows API. What an extension opens as a window of its own is a tab here; for the extension it stays a window
// apart, which it can close again. After ext-windows.js of Firefox.

/** Numbers for those: far from the browser's own. */
let ownWindows = 1_000_000;

this.windows = class extends ExtensionAPIPersistent {
  #known(event) {
    return ({ fire }) => {
      let groups = pages.groups;
      const listener = () => {
        const now = pages.groups;
        const [from, to] = event === "created" ? [now, groups] : [groups, now];
        groups = now;
        for (const id of [...from].filter(id => !to.has(id))) {
          const window = pages.top(id)?.window;
          if (event === "removed") {
            fire.async(id);
          } else if (window && this.extension.canAccessWindow(window)) {
            fire.async(this.extension.windowManager.convert(window));
          }
        }
      };
      const when = ["created", "removed", "shown"];
      when.forEach(e => pages.on(e, listener));
      return { unregister: () => when.forEach(e => pages.off(e, listener)), convert: other => (fire = other) };
    };
  }

  PERSISTENT_EVENTS = {
    onCreated: this.#known("created"),
    onRemoved: this.#known("removed"),
    onFocusChanged: ({ fire }) => {
      let last = pages.active?.group;
      const listener = (_, view) => {
        if (view.group !== last) {
          last = view.group;
          fire.async(last);
        }
      };
      pages.on("shown", listener);
      return { unregister: () => pages.off("shown", listener), convert: other => (fire = other) };
    },
  };

  getAPI(context) {
    const { extension } = context;
    const { windowManager } = extension;
    const event = name => new EventManager({ context, module: "windows", event: name, extensionApi: this }).api();
    const convert = (window, info) => windowManager.convert(window, info);
    return {
      windows: {
        onCreated: event("onCreated"),
        onRemoved: event("onRemoved"),
        onFocusChanged: event("onFocusChanged"),

        async get(id, info) {
          return convert(windowTracker.getWindow(id, context), info);
        },
        async getCurrent(info) {
          return convert(windowTracker.getCurrentWindow(context), info);
        },
        async getLastFocused(info) {
          return convert(windowTracker.getTopWindow(context), info);
        },
        async getAll(info) {
          return Array.from(windowManager.getAll(context), window => window.convert(info));
        },

        async create(wanted) {
          const urls = wanted?.url == null ? [wanted?.tabId == null ? "about:blank" : tabTracker.getTab(wanted.tabId).url] : [].concat(wanted.url);
          const group = ++ownWindows;
          let first;
          for (const url of urls.map(url => mayOpen(context, url))) {
            const view = await openTab(context, url, { active: !first, group, cookieStoreId: wanted?.cookieStoreId, apart: true });
            first ??= view;
          }
          return { ...convert(first.window, { populate: true }), type: wanted?.type ?? "normal" };
        },

        async update(id, { focused } = {}) {
          const window = windowTracker.getWindow(id, context);
          if (focused) {
            viewOf(window).activate();
          }
          return convert(window);
        },

        async remove(id) {
          const views = pages.in(windowTracker.getId(windowTracker.getWindow(id, context)));
          if (!views.every(v => v.apart)) {
            throw new ExtensionError("An extension may close only windows it has opened");
          }
          views.forEach(view => view.leave());
        },
      },
    };
  }
};
