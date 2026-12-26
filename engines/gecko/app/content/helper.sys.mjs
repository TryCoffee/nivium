// Firefox's engine as a helper of the browser: one JSON message per line (../../../protocol.rs), on standard input
// and on the pipe the launcher leaves as 3. Pages are bare windows (view.sys.mjs); nothing here draws anything.

import { count } from "chrome://nivium/content/vary.sys.mjs";
import { View } from "chrome://nivium/content/view.sys.mjs";
import { register } from "chrome://nivium/content/services.sys.mjs";
import * as rules from "chrome://nivium/content/rules.sys.mjs";

const views = new Map();
let dark = false;
let output;

export function tell(kind, value) {
  const bytes = new TextEncoder().encode(JSON.stringify({ [kind]: value }) + "\n");
  try {
    output.writeByteArray(bytes);
  } catch (e) {
    // The browser is gone.
    quit();
  }
}

/** Questions of our own to the browser: number -> function that takes the answer. */
const asked = new Map();
let questions = 0;
export function ask(kind, value) {
  return new Promise(resolve => {
    asked.set(++questions, resolve);
    tell(kind, { ...value, ask: questions });
  });
}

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

function receive(message) {
  if (message === "Quit") {
    quit();
    return;
  }
  const [[kind, value]] = Object.entries(message);
  switch (kind) {
    case "Dark":
      dark = value;
      for (const view of views.values()) {
        view.dark(dark);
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
    case "Page":
      asked.get(value.ask)?.(value);
      asked.delete(value.ask);
      return;
    case "CancelDownload":
      services.cancelDownload(value);
      return;
    // Pages have the clipboard from the browser's compositor.
    case "Clipboard":
      return;
    case "Open":
      views.set(value, new View(value, dark));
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
      view.browser?.goBack();
      break;
    case "Forward":
      view.browser?.goForward();
      break;
    case "Reload":
      view.reload();
      break;
    case "Zoom":
      view.zoom(value[1]);
      break;
    case "Visible":
      view.show(value[1]);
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
    case "StopFind":
      view.stopFind();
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
    case "Place":
      view.place(value);
      break;
    case "Input":
      view.input(value.input);
      break;
    case "Files":
      view.reply(value.id, value.paths);
      break;
    case "Close":
      views.delete(id);
      view.close();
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
        console.error(`gecko: ${line.slice(0, 200)}:`, e);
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
  const file = Cc["@mozilla.org/network/file-output-stream;1"].createInstance(Ci.nsIFileOutputStream);
  const pipe = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  pipe.initWithPath(Services.appinfo.OS === "Darwin" ? "/dev/fd/3" : "/proc/self/fd/3");
  file.init(pipe, 0x02, 0, 0);
  output = Cc["@mozilla.org/binaryoutputstream;1"].createInstance(Ci.nsIBinaryOutputStream);
  output.setOutputStream(file);
  services = register(tell);
  listen();
}
