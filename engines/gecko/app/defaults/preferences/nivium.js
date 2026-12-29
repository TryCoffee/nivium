// What the engine must know before it starts; what differs between systems is in ../../../system. The browser's own switches come over the pipe (helper.sys.mjs).
pref("toolkit.defaultChromeURI", "chrome://nivium/content/start.xhtml");
pref("toolkit.defaultChromeFeatures", "chrome,dialog=no,titlebar=no,width=100,height=100");
pref("browser.dom.window.dump.enabled", true);
pref("devtools.console.stdout.chrome", true);
// No question of its own after crashes ("Troubleshoot mode?"): nobody would see it.
pref("toolkit.startup.max_resumed_crashes", -1);

// Where "Learn more" on the engine's warnings leads, once clicked.
pref("app.support.baseURL", "https://support.mozilla.org/1/firefox/%VERSION%/%OS%/%LOCALE%/");

// Nothing goes to Mozilla, or to anyone the user did not ask for.
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
pref("datareporting.healthreport.uploadEnabled", false);
pref("datareporting.usage.uploadEnabled", false);
pref("toolkit.telemetry.enabled", false);
pref("toolkit.telemetry.unified", false);
pref("toolkit.telemetry.server", "");
pref("toolkit.telemetry.archive.enabled", false);
pref("app.normandy.enabled", false);
pref("app.shield.optoutstudies.enabled", false);
pref("app.update.enabled", false);
pref("app.update.auto", false);
// (The engine's own word for "ask nobody"; heeded because of MOZ_REMOTE_SETTINGS_DEVTOOLS in browser-gecko.)
pref("services.settings.server", "data:,#remote-settings-dummy/v1");
// It complains on the console about each list it is not to fetch.
pref("services.settings.loglevel", "off");
pref("messaging-system.rsexperimentloader.enabled", false);
pref("nimbus.rollouts.enabled", false);
pref("browser.safebrowsing.malware.enabled", false);
pref("browser.safebrowsing.phishing.enabled", false);
pref("browser.safebrowsing.downloads.enabled", false);
pref("browser.safebrowsing.downloads.remote.enabled", false);
pref("browser.safebrowsing.provider.google4.updateURL", "");
pref("browser.safebrowsing.provider.google.updateURL", "");
pref("browser.safebrowsing.provider.google5.updateURL", "");
pref("browser.safebrowsing.provider.mozilla.updateURL", "");
pref("network.captive-portal-service.enabled", false);
pref("network.connectivity-service.enabled", false);
pref("extensions.getAddons.cache.enabled", false);
pref("extensions.systemAddon.update.enabled", false);
// Protected media (content/protected.sys.mjs): Mozilla's list is asked for it only once the user has let a site, and
// told no more than the engine's version. The engine asks us before a page gets the keys.
pref("media.gmp-manager.url", "https://aus5.mozilla.org/update/3/GMP/%VERSION%/%BUILD_ID%/%BUILD_TARGET%/en-US/release/default/default/default/update.xml");
pref("media.eme.enabled", false);
pref("media.gmp-widevinecdm.visible", true);
pref("media.gmp-widevinecdm.enabled", true);
pref("media.eme.require-app-approval", true);
pref("dom.push.connection.enabled", false);
pref("dom.push.enabled", false);
pref("geo.enabled", false);
pref("geo.provider.network.url", "");
pref("browser.region.network.url", "");
pref("browser.region.update.enabled", false);
pref("signon.management.page.breach-alerts.enabled", false);
pref("browser.ml.enable", false);
pref("browser.translations.enable", false);
pref("captivedetect.canonicalURL", "");
pref("breakpad.reportURL", "");
pref("beacon.enabled", true);
pref("network.trr.mode", 5);
// The engine's own blocker works with the browser's lists (rules.sys.mjs).
pref("privacy.trackingprotection.content.protection.engines", "test_block");
pref("privacy.trackingprotection.content.protection.engines.pbmode", "test_block");
pref("privacy.trackingprotection.content.testing", true);
// No connections ahead of a click.
pref("network.prefetch-next", false);
pref("network.dns.disablePrefetch", true);
pref("network.dns.disablePrefetchFromHTTPS", true);
pref("network.http.speculative-parallel-limit", 0);
pref("network.predictor.enabled", false);

// No way in from outside.
pref("devtools.debugger.remote-enabled", false);
pref("devtools.chrome.enabled", false);
pref("remote.active-protocols", 0);
pref("general.aboutConfig.enable", false);
pref("xpinstall.signatures.required", true);
pref("extensions.enabledScopes", 0);
pref("extensions.startupScanScopes", 0);
pref("extensions.experiments.enabled", false);
pref("extensions.langpacks.signatures.required", true);
// Extensions: from Mozilla's store only, signed, each in the engine's locked-in process for them.
pref("xpinstall.enabled", true);
pref("xpinstall.whitelist.add", "https://addons.mozilla.org");
pref("extensions.postDownloadThirdPartyPrompt", false);
pref("extensions.webextensions.remote", true);
pref("extensions.webextOptionalPermissionPrompts", true);
pref("extensions.dataCollectionPermissions.enabled", true);
pref("extensions.logging.enabled", false);
pref("extensions.strictCompatibility", false);
// Those that Mozilla found to be harmful are switched off (services.sys.mjs, askMozilla).
pref("extensions.blocklist.enabled", true);
// New versions, once a day, if there are extensions at all. The store learns which ones and nothing else; it knows only
// Firefox by its number.
pref("extensions.update.enabled", true);
pref("extensions.update.autoUpdateDefault", true);
pref("extensions.update.url", "https://versioncheck.addons.mozilla.org/update/VersionCheck.php?reqVersion=%REQ_VERSION%&id=%ITEM_ID%&version=%ITEM_VERSION%&appID={ec8030f7-c20a-464f-9b0e-13a3a9e97384}&appVersion=%APP_VERSION%&currentAppVersion=%CURRENT_APP_VERSION%");
pref("extensions.update.background.url", "https://versioncheck-bg.addons.mozilla.org/update/VersionCheck.php?reqVersion=%REQ_VERSION%&id=%ITEM_ID%&version=%ITEM_VERSION%&appID={ec8030f7-c20a-464f-9b0e-13a3a9e97384}&appVersion=%APP_VERSION%&currentAppVersion=%CURRENT_APP_VERSION%");
pref("extensions.autoDisableScopes", 15);

// What Firefox sets in its interface's settings, not in the engine's.
pref("security.mixed_content.block_active_content", true);
pref("security.mixed_content.upgrade_display_content", true);
pref("security.insecure_connection_text.enabled", false);
pref("dom.disable_open_during_load", true);
pref("dom.disable_window_move_resize", true);
pref("network.http.referer.disallowCrossSiteRelaxingDefault", true);
pref("network.cookie.cookieBehavior", 1);
pref("network.cookie.cookieBehavior.pbmode", 1);
pref("privacy.partition.network_state", true);
pref("privacy.partition.serviceWorkers", true);
pref("privacy.query_stripping.enabled", true);
pref("privacy.bounceTrackingProtection.mode", 1);
pref("privacy.globalprivacycontrol.functionality.enabled", true);
pref("privacy.globalprivacycontrol.enabled", true);
pref("signon.rememberSignons", false);
pref("signon.autofillForms", false);
pref("browser.formfill.enable", false);
// The browser has its own history, which the user can clear.
pref("places.history.enabled", false);
pref("extensions.formautofill.addresses.enabled", false);
pref("extensions.formautofill.creditCards.enabled", false);
pref("media.autoplay.default", 1);
pref("media.peerconnection.ice.default_address_only", true);

// Every window a page opens is a tab (view.sys.mjs).
pref("browser.link.open_newwindow", 3);
pref("browser.link.open_newwindow.restriction", 0);

// The rest of what Firefox's interface sets for the engine (its firefox.js).
pref("browser.tabs.remote.desktopbehavior", true); // dropdowns go to the interface: to the browser
pref("browser.tabs.remote.separatePrivilegedContentProcess", true);
pref("security.allow_parent_unrestricted_js_loads", false);
pref("dom.disable_window_flip", true);
pref("browser.send_pings", false);
pref("browser.backspace_action", 2);
pref("browser.sessionhistory.max_entries", 50);
pref("network.protocol-handler.expose-all", true);
pref("media.peerconnection.mtransport_process", true);
// The camera itself, not through the desktop's portal: that is on D-Bus, which this process cannot reach.
pref("media.webrtc.camera.allow-pipewire", false);
pref("privacy.authPromptSpoofingProtection", true);
pref("security.certerrors.mitm.priming.enabled", false);
// Going on past a warning about a certificate counts until the browser closes. (Without this line the button does nothing.)
pref("security.certerrors.permanentOverride", false);
// Asking the user for these is not connected yet: refused, or the page would wait forever.
pref("permissions.default.geo", 2);
pref("permissions.default.xr", 2);
pref("media.videocontrols.picture-in-picture.enabled", false);
pref("media.videocontrols.picture-in-picture.video-toggle.enabled", false);

// How it looks and feels: as in the browser's other engines.
pref("browser.tabs.remote.autostart", true);
pref("fission.autostart", true);
// Tabs are kept by the browser.
pref("browser.sessionstore.disable_platform_collection", true);
pref("full-screen-api.transition-duration.enter", "0 0");
pref("full-screen-api.transition-duration.leave", "0 0");
pref("full-screen-api.warning.timeout", 0);
pref("full-screen-api.pointer-lock-warning.timeout", 0);
pref("general.smoothScroll", true);
pref("accessibility.typeaheadfind", false);
pref("browser.display.windows.non_native_menus", 0);
pref("ui.key.menuAccessKeyFocuses", false);
pref("pdfjs.disabled", false);
pref("dom.ipc.processPrelaunch.enabled", true);
pref("dom.ipc.processCount.webIsolated", 1);
pref("toolkit.cosmeticAnimations.enabled", false);
pref("browser.shell.checkDefaultBrowser", false);
pref("prompts.contentPromptSubDialog", false);

// Downloads: straight to the folder; the browser lists them.
pref("browser.download.useDownloadDir", true);
pref("browser.download.folderList", 2);
pref("browser.download.always_ask_before_handling_new_types", false);
pref("browser.download.manager.addToRecentDocs", false);
pref("browser.helperApps.deleteTempFileOnExit", true);
