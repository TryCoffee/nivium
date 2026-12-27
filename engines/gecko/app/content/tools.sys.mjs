// Firefox's developer tools, as they are (parts.sh), at an edge of the page. They look for Firefox's window around the page:
// what they need of it is here.

const lazy = {};
ChromeUtils.defineLazyGetter(lazy, "tools", () => {
  const registrar = Components.manager.QueryInterface(Ci.nsIComponentRegistrar);
  const provide = (id, contract, object) => registrar.registerFactory(Components.ID(id), "", contract, { createInstance: iid => object.QueryInterface(iid) });
  const { AboutDevtoolsToolbox } = ChromeUtils.importESModule("resource://nivium/tools/about.sys.mjs");
  const about = new AboutDevtoolsToolbox();
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a07}", about.contractID, about);
  // What starts them in Firefox: they ask it for Firefox's keys.
  const start = { QueryInterface: ChromeUtils.generateQI([]), KeyShortcuts: [] };
  start.wrappedJSObject = start;
  provide("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a08}", "@mozilla.org/devtools/startup-clh;1", start);
  const { require } = ChromeUtils.importESModule("resource://devtools/shared/loader/Loader.sys.mjs");
  // No window of their own: the browser would not know whose it is.
  delete require("devtools/client/framework/toolbox").Toolbox.HostType.WINDOW;
  const { gDevTools } = require("devtools/client/framework/devtools");
  // Not without Firefox: profiles are shown on a website of Mozilla's, and small screens in a tab of a special kind.
  gDevTools.unregisterTool("performance");
  const { ToolboxButtons } = require("devtools/client/definitions");
  ToolboxButtons.splice(0, Infinity, ...ToolboxButtons.filter(b => b.id !== "command-button-responsive"));
  return gDevTools;
});

/** What stands for the tab of a view, for as long as its page lives. */
function tabOf(view) {
  if (view.toolsTab?.linkedBrowser === view.browser) {
    return view.toolsTab;
  }
  const { window, browser } = view;
  const tab = window.document.createXULElement("tab");
  Object.assign(tab, { linkedBrowser: browser, label: browser.contentTitle });
  window.gBrowser = {
    tabs: [tab], browsers: [browser], selectedTab: tab, selectedBrowser: browser,
    getTabForBrowser: b => (b === browser ? tab : null),
    getBrowserContainer: () => browser.parentNode,
    getPanel: () => browser.parentNode.parentNode,
  };
  // Links in the tools, to explanations for one.
  window.openWebLinkIn = window.openTrustedLinkIn = url => /^https?:/.test(url) && view.newTab(url, false);
  return (view.toolsTab = tab);
}

const failed = e => console.error("gecko: tools:", e, e?.stack);

/** Opens the tools of a view, or closes them. */
export function toggle(view) {
  const tab = tabOf(view);
  (lazy.tools.hasToolboxForTab(tab) ? lazy.tools.closeToolboxForTab(tab) : lazy.tools.showToolboxForTab(tab)).catch(failed);
}

export function open(view) {
  return !!view.toolsTab && lazy.tools.hasToolboxForTab(view.toolsTab);
}

/** Shows an element of the page in them, named by ContentDOMReference. */
export function inspect(view, element) {
  lazy.tools.inspectNode(tabOf(view), element, ChromeUtils.now()).catch(failed);
}

/** The page goes. */
export function gone(view) {
  view.toolsTab?.dispatchEvent(new view.window.CustomEvent("TabClose"));
  view.toolsTab = null;
}
