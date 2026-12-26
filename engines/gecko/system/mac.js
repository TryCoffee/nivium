// Firefox's own values for macOS. Each system counts these differently: a number unknown to one means no sandbox there.
pref("security.sandbox.content.level", 3);
pref("security.sandbox.content.mac.disconnect-windowserver", true);
// The engine takes a hidden window for the one in use (app/content/mac.sys.mjs), and draws in it.
pref("focusmanager.testmode", true);
pref("widget.macos.window_occlusion_tracking.enabled", false);
