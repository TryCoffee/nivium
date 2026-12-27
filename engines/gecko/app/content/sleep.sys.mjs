// What brings a page back that has given its memory back (view.sys.mjs, sleep()): its history, its place, what stood in
// its fields, and what the site keeps for this tab alone. As Firefox does it for the tabs of the last session.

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

/** Puts it into a new <browser>, which has shown nothing yet. `load`: and goes there. */
export function bring(browser, { form, scroll, storage, history }, load) {
  const context = browser.browsingContext;
  lazy.SessionHistory.restoreFromParent(context.sessionHistory, history);
  if (Object.keys(storage).length) {
    SessionStoreUtils.restoreSessionStorageFromParent(context, storage);
  }
  if (load) {
    if (form || scroll) {
      SessionStoreUtils.initializeRestore(context, lazy.SessionStoreHelper.buildRestoreData(form, scroll));
    }
    context.sessionHistory.reloadCurrentEntry();
  }
}
