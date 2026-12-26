// Hides what blocked ads leave behind, and runs the filter lists' own scripts. The browser has the rules: each
// document waits for its answer before anything of the page runs. The script that watches the page is the one
// Chromium's tabs have (hide.js); here it runs beside the page, which cannot see it or its style sheet.

const { USER_SHEET } = Ci.nsIDOMWindowUtils;

export class NiviumHideChild extends JSWindowActorChild {
  #take = null;
  #gone = false;

  handleEvent({ target: document }) {
    const { contentWindow: window } = this;
    // Each document once; not the engine's own (errors), nor parts of pages that never had an address.
    const url = document.documentURI;
    if (this.#take || !window || !/^https?:/.test(url)) {
      return;
    }
    this.#take = () => {};
    const ready = this.sendQuery("Page", { url, classes: "", ids: "" }).then(async answer => {
      if (!answer || this.#gone) {
        return;
      }
      if (answer.script) {
        const script = await ChromeUtils.compileScript(`data:text/javascript;charset=utf-8,${encodeURIComponent(answer.script)}`);
        script.executeInGlobal(window);
      }
      if (answer.watch || answer.special.length) {
        this.#watch(window, url);
      } else {
        this.#take = css => this.#style(css);
      }
      this.#answered(answer);
    }).catch(e => this.#gone || console.error("gecko: rules of a page:", e));
    document.blockParsing(ready, { blockScriptCreated: false });
  }

  #watch(window, url) {
    const sandbox = Cu.Sandbox([window], { sandboxPrototype: window, sameZoneAs: window, wantXrays: true, sandboxName: "Nivium" });
    const more = (classes, ids) => this.sendQuery("Page", { url, classes, ids }).then(answer => answer && !this.#gone && this.#answered(answer), () => {});
    const send = Cu.exportFunction(more, sandbox);
    const style = Cu.exportFunction(css => this.#style(css), sandbox);
    this.#take = Services.scriptloader.loadSubScriptWithOptions("chrome://nivium/content/hide.js", { target: sandbox, wantReturnValue: true })(send, style);
  }

  #answered({ css, watch, special }) {
    this.#take(css, watch, special.length ? JSON.stringify(special) : "");
  }

  didDestroy() {
    this.#gone = true;
  }

  #style(css) {
    if (css) {
      this.contentWindow.windowUtils.loadSheetUsingURIString(`data:text/css;charset=utf-8,${encodeURIComponent(css)}`, USER_SHEET);
    }
  }
}
