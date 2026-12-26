// Runs in a page's worker before the worker's own script, beside it (vary.sys.mjs): "worker.js?12" says how many threads there are.
/* global Debugger, global */
"use strict";
// An error here would end the worker.
try {
  const threads = Number(new Error().fileName.split("?")[1]);
  const debug = new Debugger();
  // As if it were not there: compiled code stays as fast.
  debug.allowUnobservedAsmJS = debug.allowUnobservedWasm = true;
  const worker = debug.addDebuggee(global);
  const { throw: error } = worker.executeInGlobal(`{
    const proto = Object.getPrototypeOf(navigator), was = Object.getOwnPropertyDescriptor(proto, "hardwareConcurrency").get, apply = Reflect.apply;
    // Of a function without a source it shows none, as of the engine's own.
    const get = new Proxy(was, { apply(was, self, more) { apply(was, self, more); return ${threads}; } });
    Object.defineProperty(proto, "hardwareConcurrency", { get, set: undefined, enumerable: true, configurable: true });
  }`);
  debug.removeDebuggee(worker);
  if (error) {
    throw new Error("in the worker");
  }
} catch (e) {
  dump(`gecko: a worker keeps its own number of threads: ${e}\n`);
}
