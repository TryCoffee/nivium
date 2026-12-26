/* A worker that waits for the browser's messages: the engine's own pipe reader hands them on only once it has a
   buffer full. It ends with the browser's last word, so that nothing waits on it at the end. */
/* global ctypes */
"use strict";
const libc = ctypes.open(navigator.platform.startsWith("Mac") ? "/usr/lib/libSystem.B.dylib" : "libc.so.6");
const read = libc.declare("read", ctypes.default_abi, ctypes.ssize_t, ctypes.int, ctypes.voidptr_t, ctypes.size_t);
const buffer = new Uint8Array(65536);
const text = new TextDecoder();
let rest = "";
onmessage = () => {
  for (;;) {
    const count = Number(read(0, buffer, buffer.length));
    if (count <= 0) {
      postMessage(['"Quit"']);
      return;
    }
    const lines = (rest + text.decode(buffer.subarray(0, count), { stream: true })).split("\n");
    rest = lines.pop();
    postMessage(lines);
    if (lines.includes('"Quit"')) {
      return;
    }
  }
};
