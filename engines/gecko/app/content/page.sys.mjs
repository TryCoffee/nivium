// In the page's process: what only it knows. It tells the helper's process (pageParent.sys.mjs).

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  ContentDOMReference: "resource://gre/modules/ContentDOMReference.sys.mjs",
  BrowserUtils: "resource://gre/modules/BrowserUtils.sys.mjs",
  SelectionUtils: "resource://gre/modules/SelectionUtils.sys.mjs",
});

const MAC = Services.appinfo.OS === "Darwin";

export class NiviumPageChild extends JSWindowActorChild {
  handleEvent(event) {
    switch (event.type) {
      case "pageshow":
        // Brought back from memory: its icon counts again.
        if (!event.persisted) {
          break;
        }
      // falls through
      case "DOMContentLoaded":
      case "DOMLinkAdded":
      case "DOMLinkChanged":
        if (this.browsingContext === this.browsingContext.top) {
          this.#icons();
        }
        break;
      case "chromelinkclick":
        this.#click(event.sourceEvent);
        break;
      case "contextmenu":
        this.#menu(event);
        break;
    }
  }

  receiveMessage({ name, data }) {
    if (name === "Command") {
      this.docShell?.doCommand(data);
    } else if (name === "CopyImage") {
      const viewer = this.docShell?.docViewer?.QueryInterface(Ci.nsIDocumentViewerEdit);
      viewer?.copyImage(Ci.nsIDocumentViewerEdit.COPY_IMAGE_ALL);
    }
  }

  #due = false;
  #icons() {
    if (this.#due) {
      return;
    }
    this.#due = true;
    // Pages add several at once.
    this.contentWindow?.setTimeout(() => {
      this.#due = false;
      const { document } = this;
      if (!document?.location?.protocol.startsWith("http")) {
        return;
      }
      const links = [...document.querySelectorAll("link[rel~='icon' i][href]")].filter(l => l.href);
      const wide = link => link.type === "image/svg+xml" ? 1000 : Math.max(0, ...Array.from(link.sizes, s => parseInt(s) || 0));
      // As near to 64 pixels as there is, larger ones first.
      const rank = link => (wide(link) >= 32 ? 0 : 1000) + Math.abs(wide(link) - 64);
      links.sort((a, b) => rank(a) - rank(b));
      this.sendAsyncMessage("Icons", [...new Set(links.map(l => l.href)), new URL("/favicon.ico", document.location).href]);
    }, 50);
  }

  /** Middle click, Ctrl+click (Cmd on a Mac): a tab behind this one. */
  #click(event) {
    const { composedTarget } = event;
    if (event.defaultPrevented || !event.isTrusted || composedTarget.isContentEditable) {
      return;
    }
    const [href, , principal] = lazy.BrowserUtils.hrefAndLinkNodeForClickEvent(event);
    const elsewhere = event.button === 1 || (event.button === 0 && ((MAC ? event.metaKey : event.ctrlKey) || event.shiftKey));
    // The engine follows no link while the Super key is down.
    const here = !elsewhere && !MAC && event.button === 0 && event.metaKey && !event.altKey;
    if (href && (elsewhere || here) && this.#may(href, principal)) {
      event.preventDefault();
      this.sendAsyncMessage(...(here ? ["Follow", href] : ["Open", { url: href, behind: !event.shiftKey }]));
    }
  }

  #may(href, principal) {
    try {
      Services.scriptSecurityManager.checkLoadURIStrWithPrincipal(principal ?? this.document.nodePrincipal, href, Services.scriptSecurityManager.DISALLOW_INHERIT_PRINCIPAL);
      return true;
    } catch {
      return false;
    }
  }

  #menu(event) {
    if (event.defaultPrevented) {
      return;
    }
    const target = event.composedTarget;
    const window = target.ownerGlobal ?? this.contentWindow;
    const [link, node] = lazy.BrowserUtils.hrefAndLinkNodeForClickEvent(event);
    const image = ChromeUtils.getClassName(target) === "HTMLImageElement" ? target.currentSrc || target.src : null;
    const field = ["HTMLInputElement", "HTMLTextAreaElement"].includes(ChromeUtils.getClassName(target));
    const editable = field ? !target.readOnly && !target.disabled : target.isContentEditable;
    const text = field ? target.value.slice(target.selectionStart ?? 0, target.selectionEnd ?? 0) : lazy.SelectionUtils.getSelectionDetails(window).fullText ?? "";
    const password = field && target.type === "password";
    const media = { HTMLImageElement: "image", HTMLVideoElement: "video", HTMLAudioElement: "audio" }[ChromeUtils.getClassName(target)] ?? null;
    const framed = this.browsingContext !== this.browsingContext.top;
    event.preventDefault();
    // What "Copy image" is about.
    this.docShell.docViewer?.QueryInterface(Ci.nsIDocumentViewerEdit).setCommandNode(target);
    this.sendAsyncMessage("Menu", {
      at: [event.screenX * window.devicePixelRatio, event.screenY * window.devicePixelRatio],
      link: link && this.#may(link) ? link : null,
      image: image && this.#may(image) ? image : null,
      editable, selected: !!text, element: lazy.ContentDOMReference.get(target),
      // What extensions with entries of their own go by (ext/menus.js).
      about: {
        editable, password, media, link: link || null, linkText: node?.textContent?.trim().slice(0, 1000) ?? "", source: media ? target.currentSrc || target.src : null,
        text: password ? "" : text.slice(0, 16_384), frame: framed, frameUrl: this.document.documentURI, frameId: framed ? this.browsingContext.id : 0,
      },
    });
  }
}
