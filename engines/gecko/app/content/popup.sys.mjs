// An extension's popup: over the page, in the same window, in the corner under the browser's own buttons.

import { ExtensionParent } from "resource://gre/modules/ExtensionParent.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { tabs } from "chrome://nivium/content/tabs.sys.mjs";

const MESSAGES = ["Extension:BrowserBackgroundChanged", "Extension:BrowserContentLoaded", "Extension:BrowserResized"];
const GAP = 8;

export class Popup {
  extension;
  #view;
  #box;
  #browser;
  #shown = false;

  constructor(view, extension, url) {
    this.#view = view;
    this.extension = extension;
    const { document } = view.window;
    const box = document.createElementNS("http://www.w3.org/1999/xhtml", "div");
    box.style.cssText = `position:fixed;top:4px;right:${GAP}px;z-index:9;opacity:0;pointer-events:none;overflow:clip;background:#fff;` +
      "border-radius:10px;box-shadow:0 0 0 1px rgb(0 0 0/.18),0 10px 32px rgb(0 0 0/.35)";
    const browser = document.createXULElement("browser");
    const { policy, remoteType } = extension;
    const attributes = {
      type: "content", disableglobalhistory: "true", messagemanagergroup: "webext-browsers", "webextension-view-type": "popup",
      remote: "true", remoteType, maychangeremoteness: "true", initialBrowsingContextGroupId: policy.browsingContextGroupId,
      style: "display:block;border:0;margin:0;width:120px;height:40px",
    };
    for (const [name, value] of Object.entries(attributes)) {
      browser.setAttribute(name, value);
    }
    browser.view = view;
    this.#box = box;
    this.#browser = browser;
    browser.addEventListener("DOMWindowClose", event => {
      event.preventDefault();
      this.close();
    });
    browser.addEventListener("oop-browser-crashed", () => this.close());
    browser.addEventListener("DidChangeBrowserRemoteness", () => this.#prepare());
    // Not within the event: only after it can the browser be talked to.
    new Promise(resolve => browser.addEventListener("XULFrameLoaderCreated", resolve, { once: true })).then(() => {
      if (this.#box) {
        this.#prepare();
        browser.fixupAndLoadURIString(url, { triggeringPrincipal: extension.principal });
      }
    });
    box.append(browser);
    document.documentElement.append(box);
    view.window.addEventListener("mousedown", this, true);
    view.window.addEventListener("keydown", this, { mozSystemGroup: true });
    extension.callOnClose(this);
    tell("Popup", [view.id, true]);
  }

  /** The engine's own script in the popup says how large it wants to be. */
  #prepare() {
    const { messageManager } = this.#browser;
    MESSAGES.forEach(name => messageManager.addMessageListener(name, this));
    ExtensionParent.apiManager.emit("extension-browser-inserted", this.#browser);
    messageManager.loadFrameScript("chrome://extensions/content/ext-browser-content.js", false, true);
    messageManager.sendAsyncMessage("Extension:InitBrowser", { allowScriptsToClose: true, fixedWidth: false, maxWidth: 800, maxHeight: 600, stylesheets: [] });
    this.#browser.docShellIsActive = true;
    this.#browser.browsingContext.prefersColorSchemeOverride = tabs.dark ? "dark" : "light";
  }

  receiveMessage({ name, data }) {
    if (!this.#box) {
      return;
    }
    switch (name) {
      case "Extension:BrowserBackgroundChanged":
        this.#box.style.background = data.background || "#fff";
        break;
      case "Extension:BrowserContentLoaded":
        // One that never says how large it is must not stay unseen.
        this.#view.window.setTimeout(() => this.#show(), 300);
        break;
      case "Extension:BrowserResized": {
        const { innerWidth, innerHeight } = this.#view.window;
        this.#browser.style.width = `${Math.min(data.width, innerWidth - 2 * GAP)}px`;
        this.#browser.style.height = `${Math.min(data.height, innerHeight - 2 * GAP)}px`;
        this.#show();
        break;
      }
    }
  }

  #show() {
    if (this.#shown || !this.#box) {
      return;
    }
    this.#shown = true;
    this.#box.style.opacity = 1;
    this.#box.style.pointerEvents = "auto";
    this.#browser.focus();
    this.#browser.messageManager.sendAsyncMessage("Extension:GrabFocus", {});
  }

  handleEvent(event) {
    if (event.type === "mousedown") {
      if (!this.#box.contains(event.target)) {
        this.close();
      }
    } else if (event.key === "Escape" && !event.defaultPrevented) {
      // The popup itself may have a use for it.
      if (event.target === this.#browser && !event.isReplyEventFromRemoteContent) {
        event.requestReplyFromRemoteContent();
      } else {
        this.close();
      }
    }
  }

  close() {
    const view = this.#view;
    const box = this.#box;
    if (!box) {
      return;
    }
    this.#box = null;
    this.extension.forgetOnClose(this);
    view.window?.removeEventListener("mousedown", this, true);
    view.window?.removeEventListener("keydown", this, { mozSystemGroup: true });
    box.remove();
    view.popup = null;
    // The press on its button that closed it must not open it again.
    view.popupClosed = { extension: this.extension, at: Date.now() };
    tell("Popup", [view.id, false]);
    if (view.visible) {
      view.browser?.focus();
    }
  }
}
