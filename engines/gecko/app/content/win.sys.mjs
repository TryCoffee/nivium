// Pages on Windows: a page's window becomes a child of the browser's own, below what the browser draws, and gets its
// input from the system (../../../../ui/src/chromium/win.rs). The browser says where it goes and whether it has the
// keyboard. All of it is done here, by the thread the window belongs to: the browser never waits for this process. In
// between lies a frame of the browser's, which it can move and switch off by itself.

import { ctypes } from "resource://gre/modules/ctypes.sys.mjs";

const [number, flags, signed, HWND] = [ctypes.int, ctypes.uint32_t, ctypes.intptr_t, ctypes.uintptr_t];
const user = ctypes.open("user32.dll");
const call = (name, result, ...args) => user.declare(name, ctypes.winapi_abi, result, ...args);
const CreateWindowEx = call("CreateWindowExW", HWND, flags, ctypes.char16_t.ptr, ctypes.char16_t.ptr, flags, number, number, number, number, HWND, HWND, HWND, HWND);
const GetDpiForWindow = call("GetDpiForWindow", flags, HWND);
const GetFocus = call("GetFocus", HWND);
const GetParent = call("GetParent", HWND, HWND);
const GetWindowLongPtr = call("GetWindowLongPtrW", signed, HWND, number);
const SendMessage = call("SendMessageW", signed, HWND, flags, HWND, signed);
const SetFocus = call("SetFocus", HWND, HWND);
const SetParent = call("SetParent", HWND, HWND, HWND);
const SetWindowLongPtr = call("SetWindowLongPtrW", signed, HWND, number, signed);
const SetWindowPos = call("SetWindowPos", number, HWND, signed, number, number, number, number, flags);
const ShowWindow = call("ShowWindow", number, HWND, number);

const GWL_STYLE = -16;
const [WS_CHILD, WS_POPUP] = [0x40000000, 0x80000000];
// Caption, border for resizing, menu, buttons.
const WS_FRAME = 0x00c00000 | 0x00040000 | 0x00080000 | 0x00020000 | 0x00010000;
const [SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE, SWP_FRAMECHANGED, SWP_SHOWWINDOW] = [1, 2, 4, 0x10, 0x20, 0x40];
const [SW_HIDE, HWND_TOP] = [0, 0];
const [WM_ACTIVATE, WM_SETFOCUS, WM_KILLFOCUS, WM_DPICHANGED] = [6, 7, 8, 0x2e0];

const plain = value => Number(value);

/** A window nobody sees, for pages that are in none of the browser's. */
let parked = 0;
const park = () => (parked ||= plain(CreateWindowEx(0x80, "STATIC", "", WS_POPUP, -32000, -32000, 1, 1, 0, 0, 0, 0)));

/** The browser's window each page is in, or was in last. */
const windows = new Map();
/** The scale each page's engine reckons with, in dots per inch. */
const scales = new Map();

/** Before a page's window appears: it is nobody's yet, and nobody sees it. Its handle. */
export function take(window) {
  const page = Number(window.docShell.treeOwner.QueryInterface(Ci.nsIBaseWindow).nativeHandle);
  scales.set(page, GetDpiForWindow(page));
  const style = plain(GetWindowLongPtr(page, GWL_STYLE)) >>> 0;
  SetWindowLongPtr(page, GWL_STYLE, (style & ~(WS_POPUP | WS_FRAME) | WS_CHILD) >>> 0);
  SetParent(page, park());
  SetWindowPos(page, HWND_TOP, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
  return page;
}

/** `Put` in ../../../protocol.rs. */
export function put(page, { on, window, at: [x, y, width, height], under }) {
  const before = plain(GetParent(page));
  if (!on) {
    if (before !== park()) {
      focus(page, false);
      ShowWindow(page, SW_HIDE);
      SetParent(page, park());
    }
    return;
  }
  windows.set(page, window);
  if (before !== on) {
    SetParent(page, on);
  }
  // The keys go to what is over it; to the engine the page stays in use.
  if (under && plain(GetFocus()) === page) {
    SetFocus(window);
  }
  // On a screen with another scale, or the user has changed it: Windows says so to whole windows only.
  const scale = GetDpiForWindow(page);
  if (scale && scale !== scales.get(page)) {
    scales.set(page, scale);
    const place = ctypes.int.array(4)([x, y, x + width, y + height]);
    SendMessage(page, WM_DPICHANGED, scale * 0x10001, ctypes.cast(place.address(), signed).value);
  }
  SetWindowPos(page, HWND_TOP, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

const active = new Set();
/** The page is in use and gets the keys, or no longer. The engine goes by whether its window is the active one, which a
 *  child never is: so it is told that it is, right before the keys come or go. */
export function focus(page, on) {
  const has = plain(GetFocus()) === page;
  if (on !== active.has(page)) {
    SendMessage(page, WM_ACTIVATE, on ? 1 : 0, 0);
    if (on === has) {
      SendMessage(page, on ? WM_SETFOCUS : WM_KILLFOCUS, 0, 0);
    }
  }
  if (on) {
    active.add(page);
    if (!has) {
      SetFocus(page);
    }
  } else {
    active.delete(page);
    if (has) {
      SetFocus(windows.get(page) ?? 0);
    }
  }
}

export function gone(page) {
  active.delete(page);
  scales.delete(page);
  windows.delete(page);
}

// The names of keys that are not single signs, or that the engine numbers in its own way.
const SIGNS = { 61: "=", 107: "=", 173: "-", 109: "-", 188: "," };
/** A key's name for the browser (`Chord` in ../../../protocol.rs). */
export function chord({ keyCode: code, key, shiftKey, ctrlKey, altKey, metaKey }) {
  const sign = (code >= 48 && code <= 57) || (code >= 65 && code <= 90) ? String.fromCharCode(code).toLowerCase() : code >= 96 && code <= 105 ? String(code - 96) : SIGNS[code];
  return { key: sign ?? key, keys: (shiftKey && 1) | (ctrlKey && 2) | (altKey && 4) | (metaKey && 8) };
}
