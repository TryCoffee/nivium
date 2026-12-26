"use strict";
const { view } = window.arguments[0].wrappedJSObject;
document.documentElement.setAttribute("windowclass", `browser-view-${view.id}`);
document.documentElement.setAttribute("windowname", `browser-view-${view.id}`);
view.opening(window);
// Before the window has "loaded", which is when extensions are told of it.
document.addEventListener("DOMContentLoaded", () => view.loaded(window), { once: true });
