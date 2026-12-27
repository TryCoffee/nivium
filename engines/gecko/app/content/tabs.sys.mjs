// The pages there are, as the browser's tabs: for the engine's extensions (ext/), and for windows that pages open.

import { EventEmitter } from "resource://gre/modules/EventEmitter.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { View } from "chrome://nivium/content/view.sys.mjs";

/** Pages made here, not by the browser, are numbered far away from its own numbers. */
const number = () => 2 ** 45 + Math.floor(Math.random() * 2 ** 45);

/** Tells: "created", "removed", "shown" (a view each), "changed" (a view, and what). */
export const tabs = new (class extends EventEmitter {
  views = new Map();
  dark = false;
  /** Windows: the browser's own shortcuts, as "2 t". */
  chords = new Set();
  /** The page on screen in the window used last. */
  active = null;

  add(id) {
    const view = new View(id, this.dark);
    // Until the browser says which of its windows shows it.
    view.group = this.active?.group ?? 0;
    this.views.set(id, view);
    return view;
  }

  /** A page made here: the browser gets a tab for it. `by`: the page it is from. */
  open({ by, url = "", behind = false, group, info = null, name, container = 0, apart = false }) {
    const view = this.add(number());
    // For an extension that names none: in the window it names, or at the page on screen, if one of ours is.
    const near = by ?? (group !== undefined ? this.top(group) : this.active?.visible ? this.active : null);
    // A page nobody looks at takes nobody away from another.
    behind ||= !!info && !near.visible;
    view.group = group ?? near?.group ?? view.group;
    view.opener = by ?? null;
    view.apart = apart;
    view.userContextId = container;
    tell("Opened", { view: near?.id ?? 0, new: view.id, url, behind, alone: !!info?.forceNoOpener });
    view.open(info, name);
    return view;
  }

  remove(id) {
    const view = this.views.get(id);
    this.views.delete(id);
    if (this.active === view) {
      this.active = null;
    }
    this.emit("removed", view);
    view.close();
  }

  shown(view) {
    if (this.active !== view) {
      this.active = view;
      this.emit("shown", view);
    }
  }

  /** The pages of one of the browser's windows, oldest first. */
  in(group) {
    return [...this.views.values()].filter(v => v.group === group && v.browser);
  }

  /** The page on screen there, or the one that was last. */
  top(group) {
    return this.in(group).reduce((best, v) => (!best || v.seen > best.seen ? v : best), null);
  }

  get groups() {
    return new Set([...this.views.values()].filter(v => v.browser).map(v => v.group));
  }
})();
