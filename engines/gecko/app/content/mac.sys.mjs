// Pages on macOS, where no other program's window can be part of the browser's. A page's own window is there but never
// seen; the browser shows the layer the page is drawn on (../../../protocol.rs), and sends the input.

import { ctypes } from "resource://gre/modules/ctypes.sys.mjs";
import { tell } from "chrome://nivium/content/pipe.sys.mjs";

const pointer = ctypes.voidptr_t;
const objc = ctypes.open("/usr/lib/libobjc.A.dylib");
ctypes.open("/System/Library/Frameworks/QuartzCore.framework/QuartzCore");
const selector = objc.declare("sel_registerName", ctypes.default_abi, pointer, ctypes.char.ptr);
const named = objc.declare("objc_getClass", ctypes.default_abi, pointer, ctypes.char.ptr);
const nameOf = objc.declare("object_getClassName", ctypes.default_abi, ctypes.char.ptr, pointer);
const senders = new Map();
const Point = new ctypes.StructType("CGPoint", [{ x: ctypes.double }, { y: ctypes.double }]);
const Rect = new ctypes.StructType("CGRect", [{ origin: Point }, { size: Point }]);

/** [object message], with arguments as [type, value]. */
function send(result, object, message, ...args) {
  const kind = [result, ...args.map(a => a[0])].map(String).join();
  if (!senders.has(kind)) {
    senders.set(kind, objc.declare("objc_msgSend", ctypes.default_abi, result, pointer, pointer, ...args.map(a => a[0])));
  }
  return senders.get(kind)(object, selector(message), ...args.map(a => a[1]));
}
const each = function* (array) {
  const count = array.isNull() ? 0 : Number(send(ctypes.size_t, array, "count"));
  for (let i = 0; i < count; i++) {
    yield send(pointer, array, "objectAtIndex:", [ctypes.size_t, i]);
  }
};

function windowOf(window) {
  const { nativeHandle } = window.docShell.treeOwner.QueryInterface(Ci.nsIBaseWindow);
  return pointer(ctypes.UInt64(nativeHandle));
}

/** Where the page is on the screen, and how large (`Place` in ../../../protocol.rs). Not by the engine's own means: those end a
 * page's fullscreen. */
export function move(window, { width, height, scale, at: [x, y] }) {
  const [w, h] = [width / scale, height / scale];
  const top = {};
  // The system counts from the bottom of the first screen.
  Cc["@mozilla.org/gfx/screenmanager;1"].getService(Ci.nsIScreenManager).primaryScreen.GetRectDisplayPix({}, {}, {}, top);
  send(ctypes.void_t, windowOf(window), "setFrame:display:", [Rect, Rect(Point(x, top.value - y - h), Point(w, h))], [ctypes.bool, true]);
}

/** The view the engine puts its layer in. */
function host(view) {
  if (nameOf(view).readString() === "PixelHostingView") {
    return view;
  }
  for (const inner of each(send(pointer, view, "subviews"))) {
    const found = host(inner);
    if (found) {
      return found;
    }
  }
  return null;
}

/** Before a page's window appears: nobody sees it, nor can click it. */
export function hide(window) {
  const native = windowOf(window);
  send(ctypes.void_t, native, "setAlphaValue:", [ctypes.double, 0]);
  send(ctypes.void_t, native, "setIgnoresMouseEvents:", [ctypes.bool, true]);
  // Not among the user's windows, on no desktop in particular.
  send(ctypes.void_t, native, "setCollectionBehavior:", [ctypes.size_t, 1 | 1 << 4 | 1 << 6]);
}

/** Moves the layer the page is drawn on out of its window, to where the browser can show it; its number. */
export function lend(window) {
  const inside = host(send(pointer, windowOf(window), "contentView"));
  const [layer] = inside ? each(send(pointer, send(pointer, inside, "layer"), "sublayers")) : [];
  if (!layer) {
    throw new Error("no layer in the page's window");
  }
  const options = send(pointer, named("NSDictionary"), "dictionary");
  const context = send(pointer, send(pointer, named("CAContext"), "remoteContextWithOptions:", [pointer, options]), "retain");
  // The engine counts from the upper left corner, as the view it was in; a context does not.
  const frame = send(pointer, send(pointer, named("CALayer"), "layer"), "retain");
  send(ctypes.void_t, frame, "setGeometryFlipped:", [ctypes.bool, true]);
  send(ctypes.void_t, frame, "setAnchorPoint:", [Point, Point(0, 0)]);
  send(ctypes.void_t, frame, "addSublayer:", [pointer, layer]);
  send(ctypes.void_t, context, "setLayer:", [pointer, frame]);
  const lent = { context, layer: frame, id: Number(send(ctypes.uint32_t, context, "contextId")) };
  resize(lent, window);
  return lent;
}

/** The page has another size now. */
export function resize({ layer }, { innerWidth, innerHeight }) {
  send(ctypes.void_t, layer, "setBounds:", [Rect, Rect(Point(0, 0), Point(innerWidth, innerHeight))]);
}

export function release({ context, layer }) {
  send(ctypes.void_t, context, "invalidate");
  send(ctypes.void_t, context, "release");
  send(ctypes.void_t, layer, "release");
}

// ---------------------------------------------------------------- input

/** The pointer the engine last asked the system for. (Of those the system has no picture for, the usual one is told.) */
const POINTERS = Object.entries({
  arrowCursor: "default", IBeamCursor: "text", pointingHandCursor: "pointer", crosshairCursor: "crosshair", openHandCursor: "grab",
  closedHandCursor: "grabbing", resizeLeftRightCursor: "ew-resize", resizeUpDownCursor: "ns-resize", resizeLeftCursor: "w-resize",
  resizeRightCursor: "e-resize", resizeUpCursor: "n-resize", resizeDownCursor: "s-resize", operationNotAllowedCursor: "not-allowed",
  contextualMenuCursor: "context-menu", dragCopyCursor: "copy", dragLinkCursor: "alias", IBeamCursorForVerticalLayout: "vertical-text",
});
function shown() {
  const cursors = named("NSCursor");
  const now = String(send(pointer, cursors, "currentCursor"));
  return POINTERS.find(([name]) => String(send(pointer, cursors, name)) === now)?.[1] ?? "default";
}
// The Mac's numbers of keys, as pages know them.
const CODES = Object.fromEntries(("0 KeyA 1 KeyS 2 KeyD 3 KeyF 4 KeyH 5 KeyG 6 KeyZ 7 KeyX 8 KeyC 9 KeyV 10 IntlBackslash 11 KeyB 12 KeyQ 13 KeyW 14 KeyE 15 KeyR " +
  "16 KeyY 17 KeyT 18 Digit1 19 Digit2 20 Digit3 21 Digit4 22 Digit6 23 Digit5 24 Equal 25 Digit9 26 Digit7 27 Minus 28 Digit8 29 Digit0 30 BracketRight " +
  "31 KeyO 32 KeyU 33 BracketLeft 34 KeyI 35 KeyP 36 Enter 37 KeyL 38 KeyJ 39 Quote 40 KeyK 41 Semicolon 42 Backslash 43 Comma 44 Slash 45 KeyN 46 KeyM " +
  "47 Period 48 Tab 49 Space 50 Backquote 51 Backspace 53 Escape 54 MetaRight 55 MetaLeft 56 ShiftLeft 57 CapsLock 58 AltLeft 59 ControlLeft 60 ShiftRight " +
  "61 AltRight 62 ControlRight 65 NumpadDecimal 67 NumpadMultiply 69 NumpadAdd 71 NumLock 75 NumpadDivide 76 NumpadEnter 78 NumpadSubtract 82 Numpad0 " +
  "83 Numpad1 84 Numpad2 85 Numpad3 86 Numpad4 87 Numpad5 88 Numpad6 89 Numpad7 91 Numpad8 92 Numpad9 96 F5 97 F6 98 F7 99 F3 100 F8 101 F9 103 F11 " +
  "109 F10 111 F12 114 Insert 115 Home 116 PageUp 117 Delete 118 F4 119 End 120 F2 121 PageDown 122 F1 123 ArrowLeft 124 ArrowRight 125 ArrowDown 126 ArrowUp")
  .split(" ").reduce((pairs, word, i) => (i % 2 ? pairs[pairs.length - 1].push(word) : pairs.push([word]), pairs), []));
// The number old pages know a key by: of its letter or digit, else of its place.
const NUMBERS = { Semicolon: 59, Equal: 61, Minus: 173, Comma: 188, Period: 190, Slash: 191, Backquote: 192, BracketLeft: 219, Backslash: 220, BracketRight: 221, Quote: 222, IntlBackslash: 60,
  Space: 32, NumpadMultiply: 106, NumpadAdd: 107, NumpadSubtract: 109, NumpadDecimal: 110, NumpadDivide: 111 };
function numberOf(code, plain) {
  const pad = /^Numpad(\d)$/.exec(code);
  return pad ? 96 + Number(pad[1]) : /^[a-z0-9]$/i.test(plain) ? plain.toUpperCase().charCodeAt(0) : NUMBERS[code] ?? (/^(Key|Digit)(.)$/.exec(code)?.[2].charCodeAt(0) ?? 0);
}
const MODIFIERS = [["Shift", 1], ["Control", 2], ["Alt", 4], ["Meta", 8]];
// What the system's own text fields do with these: the engine asks AppKit, which knows nothing of keys sent this way.
const COMMANDS = {
  "8 ArrowLeft": "cmd_beginLine", "8 ArrowRight": "cmd_endLine", "8 ArrowUp": "cmd_moveTop", "8 ArrowDown": "cmd_moveBottom",
  "9 ArrowLeft": "cmd_selectBeginLine", "9 ArrowRight": "cmd_selectEndLine", "9 ArrowUp": "cmd_selectTop", "9 ArrowDown": "cmd_selectBottom",
  "4 ArrowLeft": "cmd_wordPrevious", "4 ArrowRight": "cmd_wordNext", "5 ArrowLeft": "cmd_selectWordPrevious", "5 ArrowRight": "cmd_selectWordNext",
  "4 Backspace": "cmd_deleteWordBackward", "8 Backspace": "cmd_deleteToBeginningOfLine", "4 Delete": "cmd_deleteWordForward",
};

export class Input {
  #view;
  #held = 0;
  #keys = null;
  #pointer = "default";
  #looks = 0;

  constructor(view) {
    this.#view = view;
  }

  get #window() {
    return this.#view.window;
  }

  take(input) {
    if (!this.#window || !this.#view.browser) {
      return;
    }
    if (input === "Leave") {
      this.#mouse("mouseout", { x: 0, y: 0, keys: 0 });
      return;
    }
    const [[kind, value]] = Object.entries(input);
    switch (kind) {
      case "Focus":
        this.focus(value);
        break;
      case "Motion":
        this.#mouse("mousemove", value);
        break;
      case "Button":
        this.#button(value);
        break;
      case "Wheel": {
        const { x, y, dx, dy, keys } = value;
        const lines = d => Math.sign(d) * Math.max(1, Math.round(Math.abs(d) / 16));
        this.#window.windowUtils.sendWheelEvent(x, y, -dx, -dy, 0, 0, this.#modifiers(keys), dx && lines(-dx), dy && lines(-dy), 0);
        break;
      }
      case "Key":
        this.#key(value);
        break;
    }
  }

  focus(on) {
    if (on) {
      this.#window.focus();
      this.#view.browser.focus();
    } else if (Services.focus.activeWindow === this.#window) {
      Services.focus.clearFocus(this.#window);
    }
  }

  #modifiers(keys) {
    const u = Ci.nsIDOMWindowUtils;
    return (keys & 1 && u.MODIFIER_SHIFT) | (keys & 2 && u.MODIFIER_CONTROL) | (keys & 4 && u.MODIFIER_ALT) | (keys & 8 && u.MODIFIER_META);
  }

  #mouse(type, { x, y, keys, button = 0, clicks = 0 }) {
    const event = { button, buttons: this.#held, clickCount: clicks, modifiers: this.#modifiers(keys) };
    const real = { isDOMEventSynthesized: false, isWidgetEventSynthesized: false, isAsyncEnabled: true };
    this.#window.synthesizeMouseEvent(type, x, y, event, real);
    this.#look();
  }

  #button({ pressed, ...event }) {
    // The buttons for back and forward are not for the page, as in Firefox.
    if (event.button > 2) {
      return pressed && this.#view.go(event.button === 3 ? "Back" : "Forward");
    }
    // In the order of `buttons`, right comes before middle.
    const bit = [1, 4, 2][event.button];
    this.#held = pressed ? this.#held | bit : this.#held & ~bit;
    this.#mouse(pressed ? "mousedown" : "mouseup", event);
    // Ctrl and a click are a right click here.
    if (pressed && (event.button === 2 || (event.button === 0 && event.keys & 2))) {
      this.#mouse("contextmenu", { ...event, button: 2 });
    }
  }

  /** The page's process answers a little later: which pointer it wants now. */
  #look() {
    if (this.#looks) {
      this.#looks = 2;
      return;
    }
    this.#looks = 2;
    const look = () => {
      if (!this.#window) {
        return;
      }
      const name = shown();
      if (name !== this.#pointer) {
        this.#pointer = name;
        tell("Cursor", [this.#view.id, name]);
      }
      if (--this.#looks > 0) {
        this.#window.setTimeout(look, 50);
      }
    };
    this.#window.setTimeout(look, 16);
  }

  #key({ code: number, pressed, repeat, text, plain, keys }) {
    const code = CODES[number];
    if (!code) {
      return;
    }
    const { KeyboardEvent } = this.#window;
    const TIP = Ci.nsITextInputProcessor;
    if (!this.#keys) {
      this.#keys = Cc["@mozilla.org/text-input-processor;1"].createInstance(TIP);
    }
    if (!this.#keys.beginInputTransaction(this.#window, () => true)) {
      return;
    }
    const modifier = MODIFIERS.find(([name]) => code.startsWith(name));
    const typed = text && text >= " " && text < "\u{f700}" && text !== "\x7f";
    // Option makes other letters: what it types counts then, not that it is held.
    const letters = typed && keys & 4 && !(keys & 10) && text !== plain ? keys & ~4 : keys;
    for (const [name, bit] of MODIFIERS) {
      const on = !!(letters & bit);
      if (name !== modifier?.[0] && this.#keys.getModifierState(name) !== on) {
        this.#keys[on ? "keydown" : "keyup"](new KeyboardEvent("", { key: name }), TIP.KEY_NON_PRINTABLE_KEY | TIP.KEY_DONT_DISPATCH_MODIFIER_KEY_EVENT);
      }
    }
    let key, flags = 0;
    if (typed) {
      key = keys & 10 ? plain : text;
    } else if (modifier) {
      [key, flags] = [modifier[0], TIP.KEY_NON_PRINTABLE_KEY];
    } else if (keys & 2 && plain) {
      key = plain;
    } else {
      [key, flags] = [code === "NumpadEnter" ? "Enter" : code === "NumLock" ? "Clear" : code, TIP.KEY_NON_PRINTABLE_KEY];
    }
    const event = new KeyboardEvent("", { key, code, repeat, keyCode: flags ? 0 : numberOf(code, plain) });
    if (!pressed) {
      this.#keys.keyup(event, flags);
      return;
    }
    const taken = this.#keys.keydown(event, flags);
    const command = COMMANDS[`${keys} ${code}`];
    if (command && !(taken & TIP.KEYDOWN_IS_CONSUMED)) {
      const controller = this.#window.document.commandDispatcher.getControllerForCommand(command);
      if (controller?.isCommandEnabled(command)) {
        controller.doCommand(command);
      }
    }
  }
}
