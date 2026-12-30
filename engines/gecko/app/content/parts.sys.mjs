// The user hides parts of a page for good. The script that does it is the one Chromium's tabs have (parts.js); here it runs
// beside the page. The browser keeps what was hidden, and gives it to the page the next time with its other rules (hide.sys.mjs).

import { tell } from "chrome://nivium/content/pipe.sys.mjs";

const { USER_SHEET } = Ci.nsIDOMWindowUtils;

export class NiviumPartsChild extends JSWindowActorChild {
  #step = null;
  #sheet = null;

  receiveMessage({ data: { step, at } }) {
    const { contentWindow: window } = this;
    if (!window || (!this.#step && step === "done")) {
      return;
    }
    this.#step ??= this.#start(window);
    // From the screen's corner to the page's.
    this.#step(step, at[0] - window.mozInnerScreenX, at[1] - window.mozInnerScreenY);
  }

  #start(window) {
    const sandbox = Cu.Sandbox([window], { sandboxPrototype: window, sameZoneAs: window, wantXrays: true, sandboxName: "Nivium" });
    const send = Cu.exportFunction(what => this.sendAsyncMessage("Hidden", what ? JSON.parse(what) : null), sandbox);
    const style = Cu.exportFunction(css => this.#style(css), sandbox);
    return Services.scriptloader.loadSubScriptWithOptions("chrome://nivium/content/parts.js", { target: sandbox, wantReturnValue: true })(send, style);
  }

  #style(css) {
    const { windowUtils } = this.contentWindow;
    if (this.#sheet) {
      windowUtils.removeSheetUsingURIString(this.#sheet, USER_SHEET);
    }
    this.#sheet = css && `data:text/css;charset=utf-8,${encodeURIComponent(css)}`;
    if (this.#sheet) {
      windowUtils.loadSheetUsingURIString(this.#sheet, USER_SHEET);
    }
  }
}

export class NiviumPartsParent extends JSWindowActorParent {
  receiveMessage({ data }) {
    const { browsingContext } = this;
    const view = browsingContext?.embedderElement?.view;
    // What the tab shows, not an extension's popup over it.
    if (!view || view.browser?.browsingContext !== browsingContext || browsingContext.currentWindowGlobal !== this.manager) {
      return;
    }
    if (data) {
      tell("Hiding", { view: view.id, parts: data.parts.map(String), wider: !!data.wider });
    } else {
      tell("HideOver", view.id);
    }
  }
}

export function hide(view, { step, at }) {
  view.hiding = step !== "done";
  view.browser?.browsingContext.currentWindowGlobal?.getActor("NiviumParts").sendAsyncMessage("Hide", { step, at });
}
