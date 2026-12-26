// Firefox's own value for Linux. Each system counts these differently: a number unknown to one means no sandbox there.
pref("security.sandbox.content.level", 6);
pref("widget.gtk.rounded-bottom-corners.enabled", false);
pref("widget.wayland.fractional-scale.enabled", true);
// Without a name the engine may take a typewriter's font for these, when only common fonts are allowed (`rules.sys.mjs`).
pref("font.name-list.sans-serif.he", "Noto Sans Hebrew, Liberation Sans, sans-serif");
pref("font.name-list.serif.he", "Noto Serif Hebrew, Liberation Serif, serif");
pref("font.name-list.sans-serif.ar", "Noto Sans Arabic, DejaVu Sans, sans-serif");
pref("font.name-list.serif.ar", "Noto Naskh Arabic, DejaVu Sans, serif");
