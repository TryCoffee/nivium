// Firefox's own values for Windows. Each system counts these differently: a number unknown to one means no sandbox there.
pref("security.sandbox.content.level", 9);
pref("security.sandbox.logging.enabled", false);
pref("general.autoScroll", true);
// The page's window is a child of the browser's (app/content/win.sys.mjs), which the engine would take for covered.
pref("widget.windows.window_occlusion_tracking.enabled", false);
// A page's fullscreen: the browser's window does it, and the page's stays in it.
pref("full-screen-api.ignore-widgets", true);
// Windows would start it after a restart of the computer, without the browser.
pref("toolkit.winRegisterApplicationRestart", false);
