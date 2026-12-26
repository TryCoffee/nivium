"use strict";
// Which APIs have a part in the extension's own process: these are Firefox's (../../../layout.sh).
extensions.registerModules({
  menusInternal: {
    url: "chrome://nivium/content/firefox/child/ext-menus.js",
    scopes: ["addon_child"],
    paths: [["contextMenus"], ["menus"]],
  },
  tabs: {
    url: "chrome://nivium/content/firefox/child/ext-tabs.js",
    scopes: ["addon_child"],
    paths: [["tabs"]],
  },
});
