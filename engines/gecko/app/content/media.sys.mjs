// Camera, microphone and direct connections between browsers. The engine leaves the questions to an interface: each
// process with pages says what a page wants, the browser asks the user, and the answer is kept in the engine's own list
// of permissions, so that pages that check see the truth.

const CAPTURE = { Camera: "camera", Microphone: "microphone" };
const TYPES = { ...CAPTURE, Notifications: "desktop-notification", Protected: "media-key-system-access" };
/** Lets the engine open the camera; no permission of the user's. */
const OPEN = "MediaManagerVideo";

/** Once in every process with pages. */
export class NiviumMediaChild extends JSProcessActorChild {
  #recording = new Set();

  observe(subject, topic, data) {
    if (topic === "PeerConnection:request") {
      // As in other browsers: which addresses such a connection gives away is settled by preferences.
      Services.obs.notifyObservers(null, "PeerConnection:response:allow", subject.callID);
      return;
    }
    const window = topic === "recording-device-events" ? subject.QueryInterface(Ci.nsIPropertyBag).getProperty("window")
      : Services.wm.getOuterWindowWithId(topic === "recording-window-ended" ? data : subject.windowID);
    let page;
    try {
      page = window?.windowGlobalChild?.getActor("NiviumCapture");
    } catch {
      // Not a page in a tab.
    }
    if (topic !== "getUserMedia:request") {
      // A page counts what its frames use as well: when one of them ends, or is taken away, it has to look again.
      for (const one of page ? this.#recording.add(page) : this.#recording) {
        if (!one.recording()) {
          this.#recording.delete(one);
        }
      }
    } else if (page) {
      page.wanted(subject);
    } else {
      answer(subject.callID, null);
    }
  }
}

/** `devices`: those the page gets; none: it was refused. */
function answer(call, devices) {
  if (!devices) {
    Services.obs.notifyObservers(null, "getUserMedia:response:deny", call);
    return;
  }
  const list = Cc["@mozilla.org/array;1"].createInstance(Ci.nsIMutableArray);
  devices.forEach(d => list.appendElement(d));
  Services.obs.notifyObservers(list, "getUserMedia:response:allow", call);
}

export class NiviumCaptureChild extends JSWindowActorChild {
  wanted(request) {
    const { video, audio } = request.getConstraints();
    // The screen is not to be had yet.
    const other = (wanted, own) => !!wanted && typeof wanted !== "boolean" && wanted.mediaSource !== own;
    const devices = request.devices.map(d => d.QueryInterface(Ci.nsIMediaDevice));
    // The engine puts the one that suits the page best first.
    const camera = video && devices.find(d => d.type === "videoinput" && d.mediaSource === "camera");
    const microphone = audio && devices.find(d => d.type === "audioinput" && d.mediaSource === "microphone");
    const found = [camera, microphone].filter(Boolean);
    if (request.type === "selectaudiooutput" || other(video, "camera") || other(audio, "microphone") || !found.length) {
      answer(request.callID, null);
      return;
    }
    const wishes = [camera && "Camera", microphone && "Microphone"].filter(Boolean);
    // A frame the page has let use whatever it likes ("*") asks for itself.
    const delegates = this.document.permDelegateHandler.QueryInterface(Ci.nsIPermissionDelegateHandler);
    const itself = delegates.maybeUnsafePermissionDelegate(wishes.map(w => CAPTURE[w]));
    const { callID } = request;
    this.sendQuery("Capture", { wishes, itself }).then(yes => answer(callID, yes ? found : null), () => answer(callID, null));
  }

  /** Tells whether the page uses the camera or the microphone. */
  recording() {
    let on = false;
    if (this.contentWindow) {
      const [devices, ...others] = Array.from({ length: 6 }, () => ({}));
      Cc["@mozilla.org/mediaManagerService;1"].getService(Ci.nsIMediaManagerService).mediaCaptureWindowState(this.contentWindow, ...others, devices);
      on = !!devices.value?.length;
      this.sendAsyncMessage("Recording", on);
    }
    return on;
  }
}

const { perms } = Services;
const until = principal => (principal.privateBrowsingId ? perms.EXPIRE_SESSION : perms.EXPIRE_NEVER);

/** Asks the user for what is not decided yet; true if the page may have all of it. `gone`: given a function to call when
 *  the page needs no answer any more. `also`: what comes with it, of which nothing is kept. `quiet`: the browser only shows
 *  that there is a question. */
export async function allowed(view, principal, wishes, { gone = () => {}, also = [], quiet = false } = {}) {
  const before = wishes.map(w => perms.testExactPermissionFromPrincipal(principal, TYPES[w]));
  if (before.includes(perms.DENY_ACTION)) {
    return false;
  }
  const open = wishes.filter((_, i) => before[i] !== perms.ALLOW_ACTION);
  if (!open.length) {
    return true;
  }
  const yes = await new Promise(resolve => {
    const id = view.ask("Ask", { site: principal.host, wishes: [...open, ...also], quiet }, resolve);
    gone(() => {
      view.withdraw(id);
      resolve(null);
    });
  });
  if (typeof yes === "boolean") {
    for (const wish of open) {
      perms.addFromPrincipal(principal, TYPES[wish], yes ? perms.ALLOW_ACTION : perms.DENY_ACTION, until(principal));
    }
    view.permissions();
  }
  return yes === true;
}

/** The view a page belongs to: a tab's own, not an extension's popup over it. */
export const viewOf = context => {
  const view = context?.top.embedderElement?.view;
  return view?.browser?.browsingContext === context?.top ? view : null;
};

export class NiviumCaptureParent extends JSWindowActorParent {
  #view = null;
  #gone = new Set();

  async receiveMessage({ name, data }) {
    const view = (this.#view = viewOf(this.browsingContext));
    if (!view) {
      return false;
    }
    const page = this.browsingContext.top.currentWindowGlobal.documentPrincipal;
    if (name === "Recording") {
      view.recording(this, data);
      if (!data) {
        perms.removeFromPrincipal(page, OPEN);
      }
      return undefined;
    }
    const wishes = data.wishes.filter(w => Object.hasOwn(CAPTURE, w));
    let over;
    const yes = wishes.length && await allowed(view, data.itself ? this.manager.documentPrincipal : page, wishes, { gone: gone => this.#gone.add((over = gone)) });
    this.#gone.delete(over);
    if (yes && wishes.includes("Camera")) {
      perms.addFromPrincipal(page, OPEN, perms.ALLOW_ACTION, perms.EXPIRE_SESSION);
    }
    return !!yes;
  }

  didDestroy() {
    this.#gone.forEach(gone => gone());
    this.#view?.recording(this, false);
  }
}

/** What the site of a page has been given or refused, for the list behind the lock. */
export function decided(principal) {
  return Object.entries(TYPES).flatMap(([wish, type]) => {
    const now = principal ? perms.testExactPermissionFromPrincipal(principal, type) : perms.UNKNOWN_ACTION;
    return now === perms.ALLOW_ACTION ? [[wish, true]] : now === perms.DENY_ACTION ? [[wish, false]] : [];
  });
}

/** Back to asking. */
export function forget(principal, wish) {
  if (principal && Object.hasOwn(TYPES, wish)) {
    perms.removeFromPrincipal(principal, TYPES[wish]);
  }
}
