// A page's fullscreen (a video's). The engine wants an interface to pass it on: the page's document asks, the window
// goes fullscreen, then each document between the window and the one that asked must agree, as they may be in
// different processes (a video of one site in a page of another).

export const events = {
  "MozDOMFullscreen:Request": {}, "MozDOMFullscreen:Exit": {}, "MozDOMFullscreen:Entered": {}, "MozDOMFullscreen:Exited": {},
};

export class NiviumFullscreenChild extends JSWindowActorChild {
  #entered = null;

  handleEvent({ type }) {
    const what = type.replace("MozDOMFullscreen:", "");
    if (what === "Request" || what === "Exit") {
      this.sendAsyncMessage(what);
    } else if (this.#entered) {
      this.#entered();
      this.#entered = null;
    } else if (!this.document?.fullscreenElement) {
      // However the page left it: the window must follow.
      this.sendAsyncMessage("Exit");
    }
  }

  receiveMessage({ name, data: frame }) {
    const utils = this.contentWindow?.windowUtils;
    switch (name) {
      // The document that asked.
      case "Enter":
        return !!utils && (utils.handleFullscreenRequests() || !!this.document.fullscreenElement);
      // One around it, by the frame that leads there.
      case "EnterFrame": {
        const element = frame.embedderElement;
        if (!utils || !element) {
          return false;
        }
        const entered = new Promise(resolve => (this.#entered = () => resolve(true)));
        utils.remoteFrameFullscreenChanged(element);
        return entered;
      }
      case "Leave":
        if (this.document?.fullscreenElement) {
          utils?.exitFullscreen();
        }
        break;
    }
    return undefined;
  }
}

/** The documents of the view that are fullscreen now, the one that asked last. */
const documents = new WeakMap();

export class NiviumFullscreenParent extends JSWindowActorParent {
  receiveMessage({ name }) {
    const browser = this.browsingContext?.top.embedderElement;
    const view = browser?.view;
    if (!view?.window) {
      return;
    }
    if (name === "Exit") {
      view.window.windowUtils.remoteFrameFullscreenReverted();
      return;
    }
    const chain = [];
    let child = this.browsingContext;
    for (let parent = child.parent; parent?.currentWindowGlobal && child.currentWindowGlobal; parent = child.parent) {
      if (parent.currentWindowGlobal.osPid !== child.currentWindowGlobal.osPid) {
        chain.push({ actor: parent.currentWindowGlobal.getActor("NiviumFullscreen"), frame: child });
      }
      child = parent;
    }
    documents.set(view, [...chain, { actor: this }]);
    view.window.windowUtils.remoteFrameFullscreenChanged(browser, false);
  }

  didDestroy() {
    const view = this.browsingContext?.top.embedderElement?.view;
    if (view?.window && documents.get(view)?.some(d => d.actor === this)) {
      view.window.windowUtils.remoteFrameFullscreenReverted();
    }
  }
}

/** The view's window went fullscreen, or left it. */
export async function changed(view, on) {
  const all = documents.get(view) ?? [];
  if (!on) {
    documents.delete(view);
    for (const { actor } of all) {
      try {
        actor.sendAsyncMessage("Leave");
      } catch {
        // That document is gone.
      }
    }
    return;
  }
  for (const { actor, frame } of all) {
    const agreed = await (frame ? actor.sendQuery("EnterFrame", frame) : actor.sendQuery("Enter")).catch(() => false);
    if (!agreed) {
      view.window?.windowUtils.remoteFrameFullscreenReverted();
      return;
    }
  }
}
