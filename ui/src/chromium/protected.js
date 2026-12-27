// Runs in every page before its own scripts. A page that asks for Widevine, by either of the two ways there are, waits
// until the browser has said whether it may (`protected.rs`): if not, it gets the engine's own "no", as for a system
// that does not exist. `request` and `info` take the place of the engine's functions, and look the same to the page; what
// they do is in the object returned.
(ask, request, info) => {
  const WIDEVINE = "com.widevine.alpha", { apply } = Reflect, { defineProperty, getOwnPropertyDescriptor } = Object;
  const Later = Promise, activation = navigator.userActivation, waiting = { __proto__: null };
  const place = (type, name, ours, length) => {
    const of = globalThis[type]?.prototype, was = of && getOwnPropertyDescriptor(of, name);
    if (!was) return null;
    defineProperty(ours, "length", { __proto__: null, value: length, configurable: true });
    defineProperty(of, name, { ...was, value: ours });
    return was.value;
  };
  const realRequest = place("Navigator", "requestMediaKeySystemAccess", request, 2);
  // Only pages with a safe connection have it.
  if (!realRequest) return null;
  const realInfo = place("MediaCapabilities", "decodingInfo", info, 1);

  let last = 0;
  const may = () => new Later((done) => { waiting[++last] = done; ask(last, activation.hasBeenActive); });
  const is = (system) => { try { return `${system}` === WIDEVINE; } catch { return false; } };
  return {
    __proto__: null,
    told(number, yes) { waiting[number]?.(yes); delete waiting[number]; },
    request(page, ...given) {
      const [system, ...rest] = given;
      if (given.length < 2 || !is(system)) return apply(realRequest, page, given);
      return (async () => apply(realRequest, page, [(await may()) ? WIDEVINE : "none", ...rest]))();
    },
    info(page, ...given) {
      const [wanted] = given, keys = wanted?.keySystemConfiguration;
      if (!keys || !is(keys.keySystem)) return apply(realInfo, page, given);
      return (async () => apply(realInfo, page, [{ ...wanted, keySystemConfiguration: { ...keys, keySystem: (await may()) ? WIDEVINE : "none" } }]))();
    },
  };
}
