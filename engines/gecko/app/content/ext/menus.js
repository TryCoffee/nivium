/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// Extensions' entries in a page's menu, which the browser draws (pageParent.sys.mjs asks for them). After ext-menus.js of
// Firefox.

ChromeUtils.defineESModuleGetters(this, {
  ExtensionMenus: "resource://gre/modules/ExtensionMenus.sys.mjs",
});
var { parseMatchPatterns } = ExtensionUtils;

/** Extension -> number or name -> entry. */
const menusOf = new Map();
let menuNumbers = 0;

/** What a menu is about (page.sys.mjs), in the API's words. */
function contextsOf(about) {
  const contexts = new Set(["all"]);
  for (const [name, on] of Object.entries({
    audio: about.media === "audio", video: about.media === "video", image: about.media === "image", link: about.link,
    editable: about.editable, password: about.password, selection: about.text, frame: about.frame,
  })) {
    if (on) {
      contexts.add(name);
    }
  }
  if (contexts.size === 1) {
    contexts.add("page");
  }
  return contexts;
}

class MenuEntry {
  type = "normal";
  checked = false;
  contexts = ["all"];
  enabled = true;
  visible = true;
  title = "";

  constructor(extension, properties) {
    this.extension = extension;
    this.change(properties);
    this.id ??= ++menuNumbers;
  }

  change(properties) {
    const { parentId } = properties;
    if (parentId != null) {
      const all = menusOf.get(this.extension);
      if (!all.has(parentId)) {
        throw new ExtensionError(`Cannot find menu item with id ${parentId}`);
      }
      for (let entry = all.get(parentId); entry; entry = all.get(entry.parentId)) {
        if (entry === this) {
          throw new ExtensionError("MenuItem cannot be an ancestor (or self) of its new parent.");
        }
      }
    }
    ExtensionMenus.mergeMenuProperties(this, properties);
    // Without a word on it, as the entry it is under.
    if (parentId != null && !properties.contexts) {
      this.contexts = menusOf.get(this.extension).get(parentId).contexts;
    }
    const patterns = (list, restrictSchemes) => (list ? parseMatchPatterns(list, { restrictSchemes }) : null);
    if (properties.documentUrlPatterns !== undefined) {
      this.pages = patterns(properties.documentUrlPatterns, this.extension.restrictSchemes);
    }
    if (properties.targetUrlPatterns !== undefined) {
      this.targets = patterns(properties.targetUrlPatterns, false);
    }
  }

  fits(about, contexts) {
    if (!this.visible || !this.contexts.some(c => contexts.has(c)) || (this.viewTypes && !this.viewTypes.includes(about.type))) {
      return false;
    }
    if (this.pages && !this.pages.matches(Services.io.newURI(about.frame ? about.frameUrl : about.pageUrl))) {
      return false;
    }
    return !this.targets || [about.source, about.link].some(url => url && this.targets.matches(Services.io.newURI(url)));
  }

  /** What the extension is told; `whole`: also what only one that was picked may know. */
  static info(about, extension, whole) {
    const info = { viewType: about.type, editable: about.editable, frameId: about.frameId };
    if (about.media) {
      info.mediaType = about.media;
    }
    if (whole) {
      const more = { linkUrl: about.link, linkText: about.linkText, srcUrl: about.source, pageUrl: about.pageUrl, frameUrl: about.frame ? about.frameUrl : null, selectionText: about.text };
      Object.assign(info, Object.fromEntries(Object.entries(more).filter(([, value]) => value)));
    }
    return info;
  }

  pick(view, about) {
    const was = this.checked;
    if (this.type === "checkbox") {
      this.checked = !was;
    } else if (this.type === "radio") {
      this.#group().forEach(entry => (entry.checked = entry === this));
    }
    const info = { menuItemId: this.id, ...MenuEntry.info(about, this.extension, true) };
    if (this.parentId != null) {
      info.parentMenuItemId = this.parentId;
    }
    if (this.type === "checkbox" || this.type === "radio") {
      Object.assign(info, { checked: this.checked, wasChecked: was });
    }
    this.extension.tabManager.addActiveTabPermission(view);
    // Its button's entry: as if the button was pressed.
    const command = this.command && { _execute_browser_action: browserActionFor, _execute_action: browserActionFor, _execute_page_action: global.pageActionFor }[this.command];
    if (command) {
      command(this.extension)?.triggerAction(view.window);
      return;
    }
    this.extension.emit("nivium-menu-click", info, view);
  }

  /** The radio entries around this one, up to others in between. */
  #group() {
    const all = siblings(this.extension, this.parentId);
    const at = all.indexOf(this);
    let [from, to] = [at, at];
    while (all[from - 1]?.type === "radio") {
      from--;
    }
    while (all[to + 1]?.type === "radio") {
      to++;
    }
    return all.slice(from, to + 1);
  }
}

const siblings = (extension, parentId) => [...menusOf.get(extension).values()].filter(e => (e.parentId ?? null) === (parentId ?? null));

/** For the browser's menu: the entries of all extensions, as `View.menu` takes them. Entries with others below them open a
 *  menu of their own. */
global.menusFor = (view, about) => {
  const contexts = contextsOf(about);
  const label = (entry, extension) => entry.title.replace(/&(.)/g, (_, c) => c).replaceAll("%s", (about.text ?? "").slice(0, 40)) || extension.name;
  const list = (extension, parentId) => {
    const made = [];
    for (const entry of siblings(extension, parentId).filter(e => e.fits(about, contexts))) {
      if (entry.type === "separator") {
        made.push(null);
        continue;
      }
      const below = list(extension, entry.id);
      made.push(below.length
        ? { label: `${label(entry, extension)}  ›`, enabled: entry.enabled, below }
        : { label: label(entry, extension), enabled: entry.enabled, chosen: entry.checked && entry.type !== "normal", run: () => entry.pick(view, about) });
    }
    // No line first, last or after another.
    return made.filter((e, i) => e || (i && i < made.length - 1 && made[i + 1]));
  };
  const all = [];
  for (const extension of menusOf.keys()) {
    if (!extension.tabManager.canAccessTab(view)) {
      continue;
    }
    extension.emit("nivium-menu-shown", about, view);
    const entries = list(extension, null);
    // Several are under the extension's name, as elsewhere.
    all.push(...(entries.length > 1 ? [{ label: `${extension.name}  ›`, below: entries }] : entries.filter(Boolean)));
  }
  return all;
};
global.menusGone = () => {
  for (const extension of menusOf.keys()) {
    extension.emit("nivium-menu-hidden");
  }
};

this.menusInternal = class extends ExtensionAPIPersistent {
  #ready = null;

  constructor(extension) {
    super(extension);
    menusOf.set(extension, new Map());
  }

  onStartup() {
    this.#ready = this.#restore();
  }

  /** Extensions that do not run all the time do not say again what entries they have. */
  async #restore() {
    const { extension } = this;
    await ExtensionMenus.asyncInitForExtension(extension);
    if (extension.hasShutdown || !ExtensionMenus.shouldPersistMenus(extension)) {
      return;
    }
    for (const properties of ExtensionMenus.getMenus(extension).values()) {
      const entry = new MenuEntry(extension, properties);
      menusOf.get(extension).set(entry.id, entry);
    }
  }

  onShutdown() {
    menusOf.delete(this.extension);
  }

  #on(event, send) {
    return ({ context, fire }) => {
      const listener = (_, ...args) => send(fire, context, ...args);
      this.extension.on(event, listener);
      return {
        unregister: () => this.extension.off(event, listener),
        convert(other, otherContext) {
          fire = other;
          context = otherContext;
        },
      };
    };
  }

  PERSISTENT_EVENTS = {
    onClicked: this.#on("nivium-menu-click", async (fire, context, info, view) => {
      if (fire.wakeup) {
        await fire.wakeup();
      }
      if (view.browser) {
        const tab = this.extension.tabManager.convert(view);
        context ? context.withPendingBrowser(view.browser, () => fire.sync(info, tab)) : fire.sync(info, tab);
      }
    }),
    onShown: this.#on("nivium-menu-shown", (fire, _, about, view) => {
      const { extension } = this;
      const whole = extension.tabManager.hasActiveTabPermission(view) || extension.allowedOrigins.matches(about.frame ? about.frameUrl : about.pageUrl);
      const contexts = contextsOf(about);
      const menuIds = [...menusOf.get(extension).values()].filter(e => e.fits(about, contexts)).map(e => e.id);
      fire.sync({ menuIds, contexts: [...contexts], ...MenuEntry.info(about, extension, whole) }, extension.tabManager.convert(view));
    }),
    onHidden: this.#on("nivium-menu-hidden", fire => fire.sync()),
  };

  getAPI(context) {
    const { extension } = context;
    const all = menusOf.get(extension);
    const event = name => new EventManager({ context, module: "menusInternal", event: name, name: `menus.${name}`, extensionApi: this }).api();
    const known = id => {
      const entry = all.get(id);
      if (!entry) {
        throw new ExtensionError(`Cannot find menu item with id ${id}`);
      }
      return entry;
    };
    // The menu on screen is the browser's by then.
    const menus = { refresh() {}, onShown: event("onShown"), onHidden: event("onHidden") };
    return {
      contextMenus: menus,
      menus,
      menusInternal: {
        create: async properties => {
          await this.#ready;
          if (extension.hasShutdown) {
            return;
          }
          if (properties.id != null && all.has(properties.id)) {
            throw new ExtensionError(`ID already exists: ${properties.id}`);
          }
          if (properties.id == null && ExtensionMenus.shouldPersistMenus(extension)) {
            throw new ExtensionError("menus.create requires an id for non-persistent background scripts.");
          }
          const entry = new MenuEntry(extension, properties);
          ExtensionMenus.addMenu(extension, properties);
          all.set(entry.id, entry);
        },
        update: async (id, properties) => {
          await this.#ready;
          known(id).change(properties);
          ExtensionMenus.updateMenu(extension, id, properties);
        },
        remove: async id => {
          await this.#ready;
          known(id);
          const ids = [id];
          for (let i = 0; i < ids.length; i++) {
            ids.push(...siblings(extension, ids[i]).map(e => e.id));
          }
          ids.forEach(i => all.delete(i));
          ExtensionMenus.deleteMenus(extension, ids);
        },
        removeAll: async () => {
          await this.#ready;
          all.clear();
          ExtensionMenus.deleteAllMenus(extension);
        },
        onClicked: event("onClicked"),
      },
    };
  }
};
