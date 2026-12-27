// What is said to the browser (../../../protocol.rs): on the pipe the launcher leaves as 3; on Windows on the standard
// output, which nothing else gets to use.

let output;
let gone;
/** From extensions that start before us. */
const early = [];

export function tell(kind, value) {
  const line = JSON.stringify({ [kind]: value }) + "\n";
  if (!output) {
    early.push(line);
    return;
  }
  try {
    output(new TextEncoder().encode(line));
  } catch (e) {
    gone();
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

export function answered(value) {
  asked.get(value.ask)?.(value);
  asked.delete(value.ask);
}

/** `noBrowser`: called when the browser is gone. */
export function open(noBrowser) {
  gone = noBrowser;
  output = Services.appinfo.OS === "WINNT" ? windows() : file(Services.appinfo.OS === "Darwin" ? "/dev/fd/3" : "/proc/self/fd/3");
  early.splice(0).forEach(line => output(new TextEncoder().encode(line)));
}

function file(path) {
  const stream = Cc["@mozilla.org/network/file-output-stream;1"].createInstance(Ci.nsIFileOutputStream);
  const pipe = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  pipe.initWithPath(path);
  stream.init(pipe, 0x02, 0, 0);
  const binary = Cc["@mozilla.org/binaryoutputstream;1"].createInstance(Ci.nsIBinaryOutputStream);
  binary.setOutputStream(stream);
  return bytes => binary.writeByteArray(bytes);
}

function windows() {
  const { ctypes } = ChromeUtils.importESModule("resource://gre/modules/ctypes.sys.mjs");
  const [kernel, handle, number] = [ctypes.open("kernel32.dll"), ctypes.voidptr_t, ctypes.uint32_t];
  const call = (name, result, ...args) => kernel.declare(name, ctypes.winapi_abi, result, ...args);
  const self = call("GetCurrentProcess", handle)();
  const pipe = new handle();
  const DUPLICATE_SAME_ACCESS = 2;
  call("DuplicateHandle", ctypes.int, handle, handle, handle, handle.ptr, number, ctypes.int, number)(
    self, call("GetStdHandle", handle, number)(-11 >>> 0), self, pipe.address(), 0, 0, DUPLICATE_SAME_ACCESS);
  // What pages or the engine print must never pass for a message of ours: from here on it goes where errors go.
  ctypes.open("ucrtbase.dll").declare("_dup2", ctypes.default_abi, ctypes.int, ctypes.int, ctypes.int)(2, 1);
  const write = call("WriteFile", ctypes.int, handle, handle, number, number.ptr, handle);
  const written = new number();
  return bytes => {
    for (let at = 0; at < bytes.length; at += written.value) {
      if (!write(pipe, bytes.subarray(at), bytes.length - at, written.address(), null)) {
        throw new Error("the pipe is closed");
      }
    }
  };
}
