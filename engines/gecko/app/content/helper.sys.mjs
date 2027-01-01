// Firefox's engine as a helper of the browser: one JSON message per line (../../../protocol.rs), on standard input
// and on a pipe of its own (pipe.sys.mjs). Pages are bare windows (view.sys.mjs); nothing here draws anything.

import { count } from "chrome://nivium/content/vary.sys.mjs";
import * as media from "chrome://nivium/content/media.sys.mjs";
import { notified } from "chrome://nivium/content/notify.sys.mjs";
import * as pipe from "chrome://nivium/content/pipe.sys.mjs";
import { tabs } from "chrome://nivium/content/tabs.sys.mjs";
import * as extensions from "chrome://nivium/content/extensions.sys.mjs";
import * as logins from "chrome://nivium/content/logins.sys.mjs";
import * as parts from "chrome://nivium/content/parts.sys.mjs";
import * as protectedMedia from "chrome://nivium/content/protected.sys.mjs";
import { print } from "chrome://nivium/content/print.sys.mjs";
import { cancel as cancelSave, save, saving } from "chrome://nivium/content/save.sys.mjs";
import { register } from "chrome://nivium/content/services.sys.mjs";
import * as tools from "chrome://nivium/content/tools.sys.mjs";
import * as sleep from "chrome://nivium/content/sleep.sys.mjs";
import * as rules from "chrome://nivium/content/rules.sys.mjs";
import * as tidy from "chrome://nivium/content/tidy.sys.mjs";

/** The browser numbers downloads and saved pages in one list (`SAVED` in ui/src/remote.rs). */
const SAVED = 2 ** 40;
const { views } = tabs;
let quitting = false;
function quit() {
  if (quitting) {
    return;
  }
  quitting = true;
  // Pages first: they may still save something.
  for (const view of views.values()) {
    view.close();
  }
  views.clear();
  Services.startup.quit(Ci.nsIAppStartup.eForceQuit);
}

/** No page is open: the browser may end this, unless something still goes on. */
async function rest() {
  if (!services.downloading() && !saving() && !(await extensions.busy()) && !views.size) {
    pipe.tell("Rested", sleep.cookies());
  }
}

function receive(message) {
  if (message === "Quit") {
    quit();
    return;
  }
  if (message === "Ping") {
    pipe.tell("Pong", null);
    return;
  }
  if (message === "FetchWidevine") {
    protectedMedia.get().then(there => pipe.tell("Widevine", there));
    return;
  }
  const [[kind, value]] = typeof message === "string" ? [[message]] : Object.entries(message);
  switch (kind) {
    case "Dark":
      tabs.dark = value;
      // The developer tools go by it.
      Services.prefs.getDefaultBranch("").setIntPref("browser.theme.toolbar-theme", value ? 0 : 1);
      for (const view of views.values()) {
        view.dark(value);
      }
      return;
    case "HttpsOnly":
      Services.prefs.setBoolPref("dom.security.https_only_mode", value);
      return;
    case "Trackers":
      rules.trackers(value.on, value.allowed);
      return;
    case "ForeignCookies":
      rules.foreignCookies(value.block, value.allowed);
      return;
    case "Fingerprinting":
      rules.fingerprinting(value.resist, value.allowed);
      return;
    case "ProtectedMedia":
      protectedMedia.allow(value).catch(e => console.error("gecko: protected media:", e));
      return;
    case "Page":
    case "Address":
      pipe.answered(value);
      return;
    case "CancelDownload":
      if (value >= SAVED) {
        cancelSave(value - SAVED);
      } else {
        services.cancelDownload(value);
      }
      return;
    case "Notified":
      notified(value.id, value.what);
      return;
    case "WhoAsks":
      pipe.tell("WouldAsk", [...views.values()].filter(v => v.mayObject).map(v => v.id));
      return;
    case "SaveAs":
      if (!views.get(value.view)?.reply(value.id, value.path)) {
        pipe.tell("Saved", { view: value.view, id: value.id, ok: false });
      }
      return;
    case "Printout":
      // Its page is gone meanwhile.
      if (!views.get(value.view)?.reply(value.id, value.how)) {
        pipe.tell("Printed", { view: value.view, id: value.id, ok: false });
      }
      return;
    case "Open":
      tabs.add(value);
      return;
    case "Rest":
      rest().catch(e => console.error("gecko: rest:", e));
      return;
    case "Cookies":
      sleep.bringCookies(value);
      return;
    case "Chords":
      tabs.chords = new Set(value.map(({ key, keys }) => `${keys} ${key}`));
      return;
    case "Manage":
      extensions.manage(value.id, value.what);
      return;
  }
  const id = Array.isArray(value) ? value[0] : (value.view ?? value);
  const view = views.get(id);
  if (!view) {
    return;
  }
  switch (kind) {
    case "Navigate":
      rules.refresh();
      view.navigate(value[1]);
      break;
    case "Back":
    case "Forward":
      view.go(kind);
      break;
    case "Reload":
      view.reload();
      break;
    case "Zoom":
      view.zoom(value[1]);
      break;
    case "Visible":
      view.show(value[1]);
      if (value[1]) {
        tabs.shown(view);
      }
      break;
    case "Sleep":
      view.sleep();
      break;
    case "Restore":
      rules.refresh();
      view.restore(value.kept);
      break;
    case "Window":
      // An extension's own window stays one for it.
      view.group = view.apart ? view.group : value[1];
      break;
    case "Extension":
      extensions.press(view, value[1]);
      break;
    case "Dismiss":
      view.popup?.close();
      break;
    case "ReloadFresh":
      view.reload(true);
      break;
    case "Stop":
      view.browser?.stop();
      break;
    case "Mute":
      view.mute(value[1]);
      break;
    case "Find":
      view.find(value.query, value.forward);
      break;
    case "AskClose":
      view.askClose();
      break;
    case "Tools":
      tools.toggle(view);
      break;
    case "Save":
      save(view).catch(e => console.error("gecko: save:", e));
      break;
    case "Print":
      print(view);
      break;
    case "StopFind":
      view.stopFind();
      break;
    case "Hide":
      parts.hide(view, value);
      break;
    case "ExitFullscreen":
      view.exitFullscreen();
      break;
    case "Picked":
      view.reply(value.id, value.item);
      break;
    case "Answered":
      view.reply(value.id, value.text);
      break;
    case "Login":
      logins.fill(view, value);
      break;
    case "Place":
      view.place(value);
      break;
    case "Put":
      view.put(value);
      break;
    case "Input":
      view.input(value.input);
      break;
    case "Allow":
      view.reply(value.id, value.yes);
      break;
    case "AskAgain":
      media.forget(view.browser?.contentPrincipal, value.what);
      if (value.what === "Protected") {
        protectedMedia.forget(view.browser?.contentPrincipal);
      }
      view.permissions();
      break;
    case "Files":
      view.reply(value.id, value.paths);
      break;
    case "Close":
      tabs.remove(id);
      break;
  }
}

let services;

function listen() {
  const input = new ChromeWorker("chrome://nivium/content/input.js");
  input.onmessage = ({ data: lines }) => {
    for (const line of lines) {
      try {
        receive(JSON.parse(line));
      } catch (e) {
        // Never a password, or a cookie.
        console.error(`gecko: ${/^{"(Login|Answered|Restore|Cookies)"/.exec(line)?.[0] ?? line.slice(0, 200)}:`, e);
      }
    }
  };
  input.onerror = e => {
    console.error("gecko: no input:", e.message);
    quit();
  };
  input.postMessage(null);
}

export function start(threads) {
  count(threads);
  // It lives without a window, too.
  Services.startup.enterLastWindowClosingSurvivalArea();
  pipe.open(quit);
  services = register(pipe.tell);
  extensions.start();
  protectedMedia.start();
  tidy.start();
  listen();
}
