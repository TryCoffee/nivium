// Login forms, for the browser's password manager. The script that watches a page is the one Chromium's tabs have
// (logins.js); here it runs beside the page, which cannot see it. The saved logins stay with the browser: only the one
// the user picks comes here, and goes into the page it was picked for.

import { tell } from "chrome://nivium/content/pipe.sys.mjs";

export class NiviumLoginsChild extends JSWindowActorChild {
  #fill = null;

  /** The page has got a password field; most never do. */
  handleEvent() {
    const { contentWindow: window } = this;
    if (this.#fill || !window || !/^https?:$/.test(window.location.protocol)) {
      return;
    }
    const sandbox = Cu.Sandbox([window], { sandboxPrototype: window, sameZoneAs: window, wantXrays: true, sandboxName: "Nivium" });
    const send = Cu.exportFunction((kind, data) => this.sendAsyncMessage(kind, data ? JSON.parse(data) : {}), sandbox);
    // The true one: pages may be told another, against fingerprinting.
    const ratio = Cu.exportFunction(() => window.devicePixelRatio, sandbox);
    this.#fill = Services.scriptloader.loadSubScriptWithOptions("chrome://nivium/content/logins.js", { target: sandbox, wantReturnValue: true })(send, ratio);
  }

  receiveMessage({ data: { username, password } }) {
    this.#fill?.(username, password);
  }
}

const originOf = page => page?.documentPrincipal.originNoSuffix;

export class NiviumLoginsParent extends JSWindowActorParent {
  receiveMessage({ name, data }) {
    const { browsingContext } = this;
    const view = browsingContext?.embedderElement?.view;
    // What the tab shows, not an extension's popup over it.
    if (!view || view.browser?.browsingContext !== browsingContext || browsingContext.currentWindowGlobal !== this.manager) {
      return;
    }
    const about = { view: view.id, origin: originOf(this.manager) };
    switch (name) {
      case "focus":
        tell("LoginField", { ...about, at: data.at, typed: String(data.typed), fresh: !!data.fresh });
        break;
      case "blur":
        tell("LoginFieldGone", view.id);
        break;
      case "sent":
        tell("LoginSent", { ...about, username: String(data.username), password: String(data.password) });
        break;
    }
  }
}

/** Puts a login into the page on screen, if it still is the one it was picked for. */
export function fill(view, { origin, username, password }) {
  const page = view.browser?.browsingContext.currentWindowGlobal;
  if (origin && originOf(page) === origin) {
    page.getActor("NiviumLogins").sendAsyncMessage("Fill", { username, password });
  }
}
