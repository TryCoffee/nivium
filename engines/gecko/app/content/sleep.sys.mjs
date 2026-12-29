// What brings a page back that has given its memory back (view.sys.mjs, sleep()), maybe in the next run of the engine: its
// history, its place, what stood in its fields, and what the site keeps for this tab alone. As Firefox does it for the tabs
// of the last session.

const lazy = {};
ChromeUtils.defineESModuleGetters(lazy, {
  SessionHistory: "resource://gre/modules/sessionstore/SessionHistory.sys.mjs",
  SessionStoreHelper: "resource://gre/modules/sessionstore/SessionStoreHelper.sys.mjs",
});

/** What the page's frames say (page.sys.mjs), in the order the engine wants it. Null: something there must not be lost. */
async function look(context, storage) {
  const global = context.currentWindowGlobal;
  const said = await global?.getActor("NiviumPage").sendQuery("Rest");
  if (!said || said.typed) {
    return null;
  }
  if (said.storage) {
    storage[global.documentStoragePrincipal.origin] = said.storage;
  }
  const children = [];
  for (const child of context.children) {
    const below = await look(child, storage);
    if (!below) {
      return null;
    }
    children.push(below);
  }
  const all = what => (children.some(c => c[what]) ? { children: children.map(c => c[what]) } : {});
  const whole = what => (said[what] || children.some(c => c[what]) ? { ...said[what], ...all(what) } : null);
  return { form: whole("form"), scroll: whole("scroll") };
}

/** All of it, or null if the page must stay as it is. */
export async function keep(browser) {
  const context = browser.browsingContext;
  const storage = {};
  const page = await look(context, storage);
  if (!page || browser.browsingContext !== context) {
    return null;
  }
  const history = lazy.SessionHistory.collectFromParent(browser.currentURI.spec, true, context.sessionHistory);
  return history.entries.length ? { ...page, storage, history } : null;
}

/** Puts it into a new <browser>, which has shown nothing yet, and goes there. */
export function bring(browser, { form, scroll, storage, history }) {
  const context = browser.browsingContext;
  lazy.SessionHistory.restoreFromParent(context.sessionHistory, history);
  if (Object.keys(storage).length) {
    SessionStoreUtils.restoreSessionStorageFromParent(context, storage);
  }
  if (form || scroll) {
    SessionStoreUtils.initializeRestore(context, lazy.SessionStoreHelper.buildRestoreData(form, scroll));
  }
  context.sessionHistory.reloadCurrentEntry();
}

/** The cookies that live until the browser ends. The engine keeps them in its memory only, and may end before that. */
export function cookies() {
  // Their time never comes. (The engine's own number for that is too large for a script: the cookie would be over at once.)
  const never = Number.MAX_SAFE_INTEGER;
  const kept = ({ host, path, name, value, isSecure, isHttpOnly, originAttributes, sameSite, schemeMap, isPartitioned }) =>
    [host, path, name, value, isSecure, isHttpOnly, true, never, originAttributes, sameSite, schemeMap, isPartitioned];
  return JSON.stringify(Services.cookies.sessionCookies.map(kept));
}

export function bringCookies(all) {
  for (const cookie of JSON.parse(all)) {
    try {
      Services.cookies.add(...cookie);
    } catch (e) {
      console.error("gecko: a cookie is lost:", e.message);
    }
  }
}
