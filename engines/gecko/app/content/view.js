"use strict";
const { view } = window.arguments[0].wrappedJSObject;
document.documentElement.setAttribute("windowclass", `browser-view-${view.id}`);
document.documentElement.setAttribute("windowname", `browser-view-${view.id}`);
view.opening(window);
window.addEventListener("load", () => view.loaded(window), { once: true });
