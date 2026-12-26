// Notifications of sites and extensions: the browser asks whether a site may show them, and shows them itself, as this
// process has no way to the desktop. Not in private tabs.

import { allowed } from "chrome://nivium/content/media.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";
import { prompt as keys } from "chrome://nivium/content/protected.sys.mjs";
import { hex } from "chrome://nivium/content/view.sys.mjs";

/** Questions the engine itself has for the user, one kind at a time. Those we do not know are refused. */
export class Prompt {
  QueryInterface = ChromeUtils.generateQI(["nsIContentPermissionPrompt"]);

  prompt(request) {
    const types = request.types.QueryInterface(Ci.nsIArray);
    const type = types.length === 1 && types.queryElementAt(0, Ci.nsIContentPermissionType).type;
    if (type === "media-key-system-access") {
      keys(request);
      return;
    }
    const view = request.element?.view;
    // A page has to wait for a click or a key: most that ask while they load only annoy.
    if (type !== "desktop-notification" || !view?.window || request.principal.privateBrowsingId || !request.hasValidTransientUserGestureActivation) {
      request.cancel();
      return;
    }
    allowed(view, request.principal, ["Notifications"]).then(yes => (yes ? request.allow() : request.cancel()));
  }
}

const shown = new Map();
let count = 0;

const over = id => {
  const { listener, cookie } = shown.get(id);
  shown.delete(id);
  listener?.observe(null, "alertfinished", cookie);
};

/** In place of the desktop's own service. */
export class Alerts {
  QueryInterface = ChromeUtils.generateQI(["nsIAlertsService"]);

  showAlert(alert, listener) {
    const { name, cookie, title, text, source, silent, requireInteraction } = alert;
    this.closeAlert(name);
    const id = ++count;
    shown.set(id, { name, listener, cookie });
    if (alert.inPrivateBrowsing) {
      over(id);
      return;
    }
    let icon = "";
    try {
      const tools = Cc["@mozilla.org/image/tools;1"].getService(Ci.imgITools);
      const png = alert.image && tools.encodeScaledImage(alert.image, "image/png", 128, 128);
      icon = png ? hex(readAll(png)) : "";
    } catch {
      // Then without one.
    }
    tell("Notify", { id, site: source ?? "", title, text, icon, silent: !!silent, stays: !!requireInteraction });
  }

  closeAlert(name) {
    for (const [id, one] of shown) {
      if (one.name === name) {
        tell("NotifyOver", id);
        over(id);
      }
    }
  }

  teardown() {}
  pbmTeardown() {}
}

function readAll(stream) {
  const from = Cc["@mozilla.org/binaryinputstream;1"].createInstance(Ci.nsIBinaryInputStream);
  from.setInputStream(stream);
  return from.readByteArray(from.available());
}

/** What became of one, says the browser. */
export function notified(id, what) {
  const one = shown.get(id);
  if (what === "Closed" && one) {
    over(id);
  } else {
    one?.listener?.observe(null, what === "Clicked" ? "alertclickcallback" : "alertshow", one.cookie);
  }
}
