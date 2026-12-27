/* A worker that waits for the browser's messages: the engine's own pipe reader hands them on only once it has a
   buffer full. It ends with the browser's last word, so that nothing waits on it at the end. */
/* global ctypes */
"use strict";
/** Fills the buffer with what there is, at least something: how much; nothing: the pipe is closed. */
const read = navigator.platform.startsWith("Win") ? windows() : unix(navigator.platform.startsWith("Mac") ? "/usr/lib/libSystem.B.dylib" : "libc.so.6");
function unix(name) {
  const libc = ctypes.open(name).declare("read", ctypes.default_abi, ctypes.ssize_t, ctypes.int, ctypes.voidptr_t, ctypes.size_t);
  return into => Number(libc(0, into, into.length));
}
function windows() {
  const kernel = ctypes.open("kernel32.dll");
  const [handle, number] = [ctypes.voidptr_t, ctypes.uint32_t];
  const file = kernel.declare("ReadFile", ctypes.winapi_abi, ctypes.int, handle, handle, number, number.ptr, handle);
  const input = kernel.declare("GetStdHandle", ctypes.winapi_abi, handle, number)(-10 >>> 0);
  const count = new number();
  return into => (file(input, into, into.length, count.address(), null) ? count.value : 0);
}
const buffer = new Uint8Array(65536);
const text = new TextDecoder();
let rest = "";
onmessage = () => {
  for (;;) {
    const count = read(buffer);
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
