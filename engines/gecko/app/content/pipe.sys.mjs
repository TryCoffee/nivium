// What is said to the browser (../../../protocol.rs): on the pipe the launcher leaves as 3.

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
    output.writeByteArray(new TextEncoder().encode(line));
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
  const file = Cc["@mozilla.org/network/file-output-stream;1"].createInstance(Ci.nsIFileOutputStream);
  const pipe = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
  pipe.initWithPath(Services.appinfo.OS === "Darwin" ? "/dev/fd/3" : "/proc/self/fd/3");
  file.init(pipe, 0x02, 0, 0);
  output = Cc["@mozilla.org/binaryoutputstream;1"].createInstance(Ci.nsIBinaryOutputStream);
  output.setOutputStream(file);
  early.splice(0).forEach(line => output.writeByteArray(new TextEncoder().encode(line)));
}
