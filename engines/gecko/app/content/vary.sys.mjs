// Protection from fingerprinting where the engine has one value for everybody: how sound is computed, and the number
// of threads. As in our Chromium (../../../cef/fingerprint.patch, `NoiseSample` and the thread count): another value
// for each site in the address bar, the same one there until the browser is closed. Pages get functions that look
// like the engine's own; the engine varies pictures by itself (rules.sys.mjs).

const KEY = "nivium:vary";
const hash = (seed, value) => {
  let x = seed ^ Math.imul(value | 0, 0x9e3779b1);
  x = Math.imul(x ^ (x >>> 16), 0x85ebca6b);
  x = Math.imul(x ^ (x >>> 13), 0xc2b2ae35);
  return x ^ (x >>> 16);
};

let secret = 0;
let threads = 0;
/** In the helper's process: how many threads there really are. */
export function count(all) {
  threads = all;
}
/** There, too: the switch, and sites with the true values. */
export function share(on, allowed) {
  secret ||= Cc["@mozilla.org/security/random-generator;1"].getService(Ci.nsIRandomGenerator).generateRandomBytes(4).reduce((n, b) => n << 8 | b, 0) || 1;
  Services.ppmm.sharedData.set(KEY, { on, allowed, secret, threads });
  Services.ppmm.sharedData.flush();
}

/** What a site gets; null: the truth. `site`: "(https,example.org)", as the engine keeps sites apart. */
function forSite(site, host) {
  const all = Services.cpmm.sharedData.get(KEY);
  const domain = site?.split(",")[1]?.replace(")", "") || host;
  if (!all?.on || !domain || all.allowed.some(s => [domain, host].some(d => d === s || d?.endsWith(`.${s}`)))) {
    return null;
  }
  let seed = all.secret;
  for (let i = 0; i < domain.length; i++) {
    seed = hash(seed, domain.charCodeAt(i));
  }
  // 6 to 16, never above the true number.
  const most = Math.min(all.threads, 16) & ~1;
  return { seed, threads: most > 6 ? 6 + 2 * ((hash(seed, 2) >>> 0) % ((most - 6) / 2 + 1)) : 0 };
}

/** More than 80 dB below the sample itself. */
function noise(seed, samples) {
  const bits = new Int32Array(samples.buffer, samples.byteOffset, samples.length);
  for (let i = 0; i < samples.length; i++) {
    samples[i] *= 1 + hash(seed, bits[i]) / 2147483648 / 16384;
  }
}

/** The engine's own pages (a warning, an error) have none, and asking throws. */
function hostOf(principal) {
  try {
    return principal?.host ?? "";
  } catch {
    return "";
  }
}

export class NiviumVaryChild extends JSWindowActorChild {
  handleEvent({ target: document }) {
    const window = document.defaultView;
    const principal = document.nodePrincipal;
    if (!window || !(principal.isContentPrincipal || principal.isNullPrincipal)) {
      return;
    }
    // Frames without a site of their own (sandboxed, data:) are of the page that has them.
    let within = document;
    while (within && !within.cookieJarSettings?.partitionKey) {
      within = within.defaultView?.browsingContext.embedderElement?.ownerDocument;
    }
    const values = forSite(within?.cookieJarSettings.partitionKey, hostOf(principal.isContentPrincipal ? principal : principal.precursorPrincipal));
    if (values) {
      vary(window, values);
    }
  }
}

/** In every process: a page's workers tell the same number of threads as the page. What runs beside a worker is meant
    for debuggers; it is there before the worker's own script. */
export function watchWorkers() {
  const manager = Cc["@mozilla.org/dom/workers/workerdebuggermanager;1"].getService(Ci.nsIWorkerDebuggerManager);
  manager.addListener({
    QueryInterface: ChromeUtils.generateQI(["nsIWorkerDebuggerManagerListener"]),
    onRegister(worker) {
      const { principal } = worker;
      if (worker.isChrome || !principal?.isContentPrincipal) {
        return;
      }
      const site = worker.window?.document.cookieJarSettings?.partitionKey || principal.originAttributes.partitionKey || `(${principal.scheme},${principal.baseDomain})`;
      const values = forSite(site, hostOf(principal));
      if (values?.threads) {
        worker.initialize(`chrome://nivium/content/worker.js?${values.threads}`);
      }
    },
    onUnregister() {},
  });
}

function vary(window, { seed, threads }) {
  const page = window.wrappedJSObject;
  // Now, before the page can put another in its place.
  const { then } = page.Promise.prototype;
  /** Puts `make(the engine's function)` in its place, with its name. */
  const instead = (type, name, make, kind = "value") => {
    const proto = page[type]?.prototype;
    const was = proto && page.Object.getOwnPropertyDescriptor(proto, name);
    if (!was?.[kind]) {
      return;
    }
    const own = make(was[kind]);
    // By its key it has the name that its text shows.
    const now = Cu.exportFunction({ [name](...more) { return Reflect.apply(own, this, more); } }[name], window);
    for (const key of ["name", "length"]) {
      page.Object.defineProperty(now, key, Cu.cloneInto({ value: was[kind][key], configurable: true }, window));
    }
    const descriptor = Cu.cloneInto({ enumerable: true, configurable: true, ...(kind === "value" ? { writable: true } : {}) }, window);
    Cu.waiveXrays(descriptor)[kind] = now;
    page.Object.defineProperty(proto, name, descriptor);
  };
  if (threads) {
    instead("Navigator", "hardwareConcurrency", was => function () {
      Reflect.apply(was, this, []);   // on anything else it fails as ever
      return threads;
    }, "get");
  }
  const done = new WeakSet();
  const rendered = buffer => {
    const own = Cu.unwaiveXrays(buffer);
    if (own && !done.has(own)) {
      done.add(own);
      const samples = new Float32Array(own.length);
      for (let i = 0; i < own.numberOfChannels; i++) {
        own.copyFromChannel(samples, i);
        noise(seed, samples);
        own.copyToChannel(samples, i);
      }
    }
    return buffer;
  };
  instead("OfflineAudioContext", "startRendering", was => function () {
    const promise = Reflect.apply(was, this, []);
    // Before what the page does then: it cannot have the promise yet.
    Reflect.apply(then, promise, [Cu.exportFunction(rendered, window), Cu.exportFunction(() => {}, window)]);
    return promise;
  });
  instead("OfflineAudioCompletionEvent", "renderedBuffer", was => function () { return rendered(Reflect.apply(was, this, [])); }, "get");
  for (const name of ["getFloatFrequencyData", "getFloatTimeDomainData"]) {
    instead("AnalyserNode", name, was => function (array) {
      Reflect.apply(was, this, [array]);
      const samples = Float32Array.from(Cu.unwaiveXrays(array));
      noise(seed, samples);
      Reflect.apply(Float32Array.prototype.set, Cu.unwaiveXrays(array), [samples]);
    });
  }
}
