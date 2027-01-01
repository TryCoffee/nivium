# Development notes

How Nivium is built, why it is built that way, and how to test it. For what it is and does, see the
[README](../README.md).

## Layout

- `ui/src/main.rs`: state and actions (tabs, navigation, engine choice per site, settings, shortcuts).
  `App` is the whole browser: its windows and what they share (`Shared`: engines, settings, downloads,
  closed tabs, the start page's picture). `Browser` is one window; its messages come as `Message::In` with
  its id. An engine's events go to the window that has the page.
- `ui/src/view.rs`: everything on screen. No system window frame: the tab strip is the title bar.
- `ui/src/engine.rs`: **the engine contract.** One view per tab; the UI sends `Command`s, engines
  answer `Event`s on a channel from their own threads. Gecko and Ladybird are helper processes (`remote.rs`, `engines/protocol.rs`),
  and on Linux so is Chromium, in its own way (next item).
- `ui/src/chromium/`: CEF. On macOS and Windows it is part of the browser's process (`mod.rs`). **On Linux it is a program of its
  own**, `browser-chromium` (`engines/chromium/`, made of the same files): `mod.rs` and what belongs to it run there under
  `far.rs`, and what the browser has as `crate::chromium` is `near.rs`, which offers the UI the same. They talk in JSON
  lines (`wire.rs`: mostly the contract's own `Command`s and `Event`s); input and pictures do not go that way but over
  Wayland, as before, so typing takes as long as it did (median 9.4 ms against 9.2). The first Chromium tab
  runs after 253 ms instead of 232, the next ones after 90 as before. It starts with the first page, unless
  Chromium is the engine for new pages, and ends a minute after the last one (`Message::Idle`, `Chromium::rest`), once its downloads are
  there. If it crashes, its tabs say so and come back with Reload; the others notice nothing. What belongs to the user stays with the
  browser: the passwords (a page's program is told one login, when it is picked), the filter lists' download, the profile's lock.
  The browser does not load `libcef.so` at all. Memory, with one small Gecko tab: 448 MB instead of 529; with a Chromium tab
  opened and closed again: 440 instead of 858. Traps: `devtools::prepare` takes the descriptors 3 and 4 and so comes before any thread or
  file; a new Chromium waits for the last one to let go of the profile (`chromium.lock`), or it would hand its address over
  to that one and end; `Rest` is asked, not ordered, as only Chromium knows whether something still goes on. Cookies without a
  date go when Chromium's last window closes: Chrome does that by itself, wherever it runs. Tests: `cr_ends`, `cr_quick`,
  `cr_dies`, `gk_alone`.
- One Chromium window per tab, drawing into
  `compositor.rs`, our own small Wayland compositor (Smithay). `desktop.rs` hands its finished
  frames to the desktop as they are, as a layer (subsurface) on top of our window: no copy, no UI
  redraw. Each window of ours shows one page; a page whose tab moves to another window simply goes on
  there. Keys go to the page of the window the desktop gave the keyboard, also right after a tab switch (`enter_page`). While a menu of ours or the find bar is open, the page goes beneath the window and the UI
  leaves a transparent hole for it. The desktop's display times go back to Chromium. Windows are matched to tabs in the
  order they are asked for. Frames wait for Chromium's GPU work (explicit sync, linux-drm-syncobj):
  without it pages came out black about half the time on NVIDIA.
  While one of our own pages is on screen, the layer holds nothing (`Page`, `Desktop::empty`): what was left of the last web page
  used to stick out from under the window once that got smaller (up to 0.7.0).
  Dropdowns and menus are Wayland popups: placed inside the page area, shown above it as their own
  desktop layers.
- The scale of a monitor (`ToCompositor::Scale`, Linux): the UI, the pointer and all places in our compositor count in the
  window's own units, which stay the same on every monitor (`Browser::page_scale`). The engines are told the scale
  (`wp_fractional_scale_v1`) and draw in the monitor's pixels; `Cut` in `desktop.rs` keeps which part of such a picture is
  shown and in what size. A page may begin between two pixels: `Cut::on_grid` leaves out the row the desktop has no room
  for, or it would squeeze the picture, and all of it would be blurred. KWin rounds differently than others (`Grid`). Only
  places of menus that helpers send are in pixels. Tests: `gk_scaled`, `gk_sharp`, `gk_odd` and their sisters in `engines.sh`.
- `ui/src/chromium/compositor/keyboard.rs`: gives our compositor's keyboard the desktop's layout and lock keys. Pages of
  every engine work out from it what a key means; without it all had a US keyboard with Num Lock off (up to 0.3.1).
- A mouse's back and forward buttons go to the page as BTN_SIDE and BTN_EXTRA (`BUTTONS` in `chromium/mod.rs`). Chromium and
  Ladybird do the rest by themselves; Gecko says it as an event of its window (`AppCommand` in `view.sys.mjs`), and on the Mac,
  where it gets its input from us, `mac.sys.mjs` does it.
- `ui/src/chromium/compositor/transfer.rs`: the clipboard, the primary selection (middle-click paste) and
  dragging between pages and other programs, in all their types (pictures, HTML, files). Our compositor stands
  in for the pages on the desktop and for the desktop towards the pages, with a seat, keyboard and pointer of
  its own there for the serials the desktop wants. Data never passes through us: the reader's pipe goes on to
  the writer. A drag from the desktop becomes a drag over the page under the pointer; a page's drag goes out on
  the desktop with its picture (when Chromium draws it into shared memory), and comes back in the same way over
  our own windows. Dragged links and pictures also get `text/uri-list`, made from Chromium's `text/x-moz-url`,
  for file managers. Test client: `testing/kit/wayclient.py`; page: `testing/kit/pages/transfer.html`.
- `testing/widgets.html`: dropdowns, text fields, cursors and an event log for testing those.
- `ui/src/direct.rs`: sends page input straight to the engine when the UI has nothing to decide; a
  message to the UI would redraw all windows just when the page needs the GPU.
  All pages of all engines share one keyboard (our compositor's), so a key left down for one is down for all of them:
  every press a page was told of needs its release, also when that page or its window is gone (`release_all`; until 0.4.0
  closing a window with a shortcut of the desktop left the Super key down: no Backspace, no shortcuts on pages). The
  modifiers we press for a page that gets the keyboard later than the user pressed them (`lend_modifiers`) are always the
  left ones; they end when the desktop says that the modifier is over, whichever key it was.
- `ui/src/field.rs`: every text field of ours goes through it, for its right-click menu. What is picked there is given to
  the field as the keys for it (Ctrl+C and so on). A menu of ours must be counted in `covered` (`settle`), or the page hides it.
- `ui/src/blocker.rs`: tracker blocking. Every http(s) request of a page is checked against EasyList and
  EasyPrivacy, uBlock Origin's lists and those the user chose, with Brave's `adblock` crate (MPL-2.0).
  `ui/src/lists.rs` is the catalogue for Settings > Filter lists (after Brave's); the one for the system's
  language is on by itself. Which are in use is written to `filters/in-use.json`.
  Rules CSS cannot express (`:has-text()` and the like) are carried out in `hide.js`.
  `$removeparam` takes tracking codes out of addresses. Test: `testing/kit/rules.sh`. The lists are downloaded on first use into `$XDG_DATA_HOME/browser/filters` and renewed
  as often as they ask; they are not shipped (GPL-3.0 / CC BY-SA 3.0).
  On the first run requests wait for them, at most 5 s; pages in Gecko and Ladybird, which read them at the start, are
  loaded only then (`blocker::pending`). So they are fetched side by side, and used once most are there; one after
  another they took about 15 s, with nothing blocked. Test: `testing/kit/first.sh`. At every
  later start the rules take a moment to be read from the disk, and a page itself waits for that, too (`when_read`): a harmful
  one, opened from another program, was sometimes quicker than its warning. Chromium asks through `Network` in
  `chromium/mod.rs`: CEF takes that handler only from a request context, so each tab has its own handle
  to the shared profile. The shield counts distinct hosts.
  Beyond "no" (test: `testing/kit/shields.sh`):
  - **Stand-ins** (`$redirect`): many pages break, or complain of an ad blocker, when an ad script is simply missing.
    uBlock's harmless copies (`STAND_INS` in `scriptlets.rs`) are given in its place: `Verdict::StandIn`, a "data:" address.
    Chromium: `chromium/stand_in.rs`, with the headers that let any page read it. Gecko: `address.sys.mjs` (below).
  - **Harmful pages:** the group "Harmful sites" in `lists.rs`. Each of its `||server^` rules is for pages, too; so are other
    lists' `$document` rules. `Verdict::Barred`, `Event::Barred`, `Tab::warn`: a page of ours asks first. "Open anyway"
    is for that site, until the browser ends (`open_anyway`).
  - **Limits** (`$csp`): `limits`. Chromium takes them as a `<meta>` policy from the page's first script, Gecko as a header.
  - **The wish not to be tracked or sold** (Global Privacy Control): the header `Sec-GPC: 1` and
    `navigator.globalPrivacyControl`, on where trackers are blocked.
- `ui/src/pages.rs`: rules the `adblock` crate does not know, taken out of the lists (`Sorter`) before it reads them.
  `$popup`: a tab that a page opens and that is an ad, at once or by where it leads within 5 s (`opens_ad`, `became_ad`
  in `main.rs`), is closed; the shield's menu lists it and can open it. `$urlskip`: a link by way of a tracker goes
  straight to its goal; only from trusted lists. `denyallow` becomes `to=~...`. The crate refuses `$csp` together
  with a type, so the type goes. `strict1p`/`strict3p` (the page's very own server, or any but that), exceptions with
  `$cname` or a nameless `$redirect-rule`: small sets of their own, asked in `blocker::check`. `$reason`: taken off; "tracker"
  changes what the warning says. `#@#x` for all sites takes `##x` out of every list. Still unknown to the crate: `replace`,
  `uritransform`, `permissions`, `header`, `ipaddress`, HTML filters (`##^`).
- `ui/src/chromium/uncover.rs`: what only our own CEF tells. WebSockets of pages and workers come by the rules
  before they open (`cef_set_socket_check`). And the real names of servers (`cef_find_host_names`): a tracker
  may stand behind a name of the site itself, which DNS gives away with an alias (CNAME); each alias is checked
  like an address of its own, as uBlock Origin does, unless a list lets the first name through. It is the same
  lookup that the request needs anyway, by the same way (encrypted if Chromium's is), and its answer is kept for
  an hour, in memory. Not looked up: the page's own server, local ones, anything behind a proxy (this computer
  must not ask then). No answer within a second: the request goes out. Chromium's own DNS client tells all
  aliases, the system's only the last one. Test: `sockets` in `testing/kit/regress.sh`.
- `ui/src/scriptlets.rs`: scripts for sites where blocking is not enough. YouTube's ads come from the same
  servers as its videos; a script takes them out of what its player is told. uBlock Origin's lists
  (`blocker::UBLOCK`) say which script runs where, the scripts are uBlock Origin's, too: GPL-3.0, so not
  shipped but downloaded, one pinned version, every file checked by its SHA-256. Update them now and then
  (`SOURCE`, `FILES`, `VERSION`; `cargo test scriptlets -- --include-ignored` compares our reading of them
  with uBlock's). Our own CEF asks for a page's script when it commits (`cef_set_page_script_source`) and
  runs it before any of the page's, in frames, too. Arch's CEF cannot. Test:
  `testing/kit/youtube.sh`.
- `ui/src/import.rs`: bookmarks, history and passwords from Chromium's relatives (Settings > Import). Their
  files are read from copies in `$XDG_RUNTIME_DIR`, deleted at once; their key comes from the keyring after the
  user pressed the button. What is here stays; `places.json` remembers up to when a profile's history was
  taken, so importing again adds only newer visits. Needs the system's SQLite. Test: `testing/kit/import.sh`.
- Slim side tabs (`Settings::side_slim`, `Browser::slim_tabs` in `view.rs`): a strip of marks that opens over
  the page under the pointer; the page keeps its size, and lies beneath our window meanwhile (`side_over`).
  Hidden ones (`side_hidden`, `SideRest`) leave nothing beside the page and slide in when the pointer is at the window's
  edge; on macOS and Windows a few pixels stay (`side_strip`), as the pointer over a page is the page's window's there.
  Test: `testing/kit/side.sh`.
- `ui/src/motion.rs`: animations, 0.13 to 0.45 s. They change only how things are drawn: layout and clicks
  are at the end of a movement from its first frame. Off by the setting, or when the desktop asks for less
  motion (its portal). Moving text is kept to whole pixels and never scaled (letters would be drawn anew for
  each step). The tab strip (`Strip`) draws the active tab's background. Nothing redraws while idle; the
  spinner does at 30 Hz, the loading line at 60. To look at a movement: `testing/kit/film.sh`.
- `ui/src/chromium/leave.rs`: closing pages. The page goes to `about:blank` first, its tab already off the
  screen, and is shut 3 s later (at quitting: 0.3 s). So Chromium asks it about unsaved changes, and its last
  requests get out; CEF aborts those of a page that is simply shut. If it objects, the tab comes back with
  the question (`Browser::bring_back` in `main.rs`). Closing a window asks only pages that may object
  (`cef_page_may_ask`, a function of our CEF; with Arch's, it does not ask), one after the other. Ctrl+Q
  closes the windows in turn, the one it was pressed in first; a window goes as soon as its pages have let go, and
  the next one asks (brought to the front where the desktop allows); staying with a page stops all of it, and
  windows closed by then come back with Ctrl+Shift+T. Closing the last window quits.
  Gecko's pages are asked the same way (`AskClose`, `WhoAsks`), Ladybird's are not. Test: `testing/kit/leave.sh`.
- `ui/src/scene.rs`: the start page's mountains, another view each day (and for the dark and the light
  theme), drawn in about 0.2 s on threads of its own; `main.rs` keeps the picture on the GPU, so new tabs
  open with it at once. `ui/src/clock.rs`: its clock. The sites on it are the most visited ones
  (`places::top`, worked out every few seconds at most, not per frame); their icons are kept in
  `icons/` in the data folder and go with the history. Nothing is downloaded for this page.
- `ui/src/chromium/hide.rs`, `hide.js`: hides the boxes blocked ads leave. The script runs in each page
  (renderer process) before the page's own, reports new class names and ids, and gets back only the CSS
  that applies. It listens for the first change only, then looks at the whole page once it is idle: looking
  at every change cost 11 % in Speedometer. CEF traps: a native function without a name is never called, and `eval` without a place
  for the exception does nothing; neither says so. EasyList exempts `localhost` from hiding.
- `ui/src/parts.rs`, `ui/src/chromium/parts.rs`, `parts.js`: the user hides parts of a page for good (the shield's menu, or the
  page's own; test: `testing/kit/parts.sh`). The script runs only once they ask for it, in Chromium's pages and beside Gecko's
  (`parts.sys.mjs`). It marks what is under the pointer on a layer of its own, hides what is clicked at once, and names it by a CSS
  selector that fits nothing else on the page: from the nearest box with a name of its own, without names that look made up for
  the day. The browser keeps the selectors by site (`Settings::hidden`) and gives them to the page the next time with the
  other CSS (`blocker::hide`). They are not filter rules, so nothing is read anew, and since a page chooses the names in them,
  only plain ones count (`parts::is_one`). With something that covers the page goes that the page cannot scroll; a dialog is taken
  out of the page, or it would keep everything else from working.
- `engines/gecko`: Gecko as a helper process, without building it: Mozilla's own Firefox ESR, started as
  `firefox-bin -app nivium/application.ini`, which runs our layer (`app/`, the engine's own
  JavaScript) instead of Firefox's interface. `layout.sh` fetches it (pinned by SHA-256), leaves out `browser/`,
  the updater and the crash reporter, and puts our layer in; a newer ESR is a new version and sum there. `ui/src/remote.rs`
  starts `browser-gecko` locked in (`confined.rs`); Gecko's own sandbox works inside that.
  - Each view is a bare chrome window with a `<browser>` in it, app id `browser-view-N`. `hidechrome` is needed:
    GTK's invisible title bar otherwise moves every click down by 47 pixels.
  - It gets that id only after its first commit, which our compositor answers without a size. The size goes out as soon as
    the id is there (`app_id_changed`); else the page keeps Gecko's own until something else changes it.
  - A page that is not on screen puts a new size aside, and Gecko reminds nobody of it later: one that sits still kept its old
    size inside the larger window. `View.#fit` asks it to lay itself out once it is back.
  - Messages come through a worker that calls `read` itself: the engine's own streams wait until 32 KB are there.
    They go out through a pipe of their own (3), as pages can print.
  - **Trackers:** `address.sys.mjs` asks the browser about every request before it goes out (`Address`), so that all engines
    follow the same rules. It costs about 0.5 ms for one, 5 ms when 20 start together. Gecko has a blocker of its own (Brave's
    `adblock` crate, as ours), but that never looks at what a site asks of itself (on purpose, `ContentClassifierEngine.cpp`),
    and gets servers only as sites: a third of all rules, those like `||stats.a.test^`, never fit. It is only a head start:
    what it refuses is not even looked up. It takes `gecko.txt` (`for_gecko`: such rules without their anchor, no hiding)
    under the name of its test list, only when told to while running (`onListsChanged`), and says when it is ready only
    with the pref for tests; pages wait for that. A request it has refused is asked for once more if something stands in for it
    (answered by us, `setResponseOverride`) or if it was wrong.
    Real names (CNAME, see `uncover.rs` above): `namesOf` asks Gecko's resolver, which gives them with every lookup
    (`network.dns.always_ai_canonname`). With the request's own flags and partition it is the lookup that the request needs
    anyway. If Gecko starts to look up each family by itself (`network.http.happy_eyeballs_enabled`), it no longer is.
    Dead ends: a redirect to a "data:" address fails for everything the page may read (CORS wants http); leaving
    refused requests to us from the start (`replace()`) makes Gecko look up the tracker's address first; its lists that only
    mark requests skip a site's own, too; asking earlier (`http-on-opening-request`) saves 0.3 ms at most.
  - **Ad boxes, the user's own rules, the lists' scripts:** `hide.sys.mjs` holds back each document
    (`blockParsing`) until the browser has answered (`Page` in `protocol.rs`, about 4 ms), then runs the lists' script in the page and
    Chromium's `hide.js` beside it. CSS goes in as a user sheet, which the page cannot see.
  - **Fingerprinting** (`rules.sys.mjs`): the engine's own protection, with what it leaves out: its "efficient" way with
    canvases skips pixels read by scripts, and WebGL (Mozilla's bug 2013976). A single pixel may then be read one step
    off. Its lists of common fonts know only some distributions, and on Ubuntu turned Hindi or Thai into boxes; on Linux
    ours takes their place (`font.system.whitelist`). A font that is not allowed does not exist at all, so those that
    other scripts need are allowed, too (`scripts.html`). On macOS its list with fonts for other languages is used; it
    does not know the newer name of the Amharic one (Kefa III), whose text is boxes. Not `resistFingerprinting`: a
    wrong time zone, twice the scale, and noise instead of pictures.
    The engine has one sound and one thread count for everybody, and Cover Your Tracks then says "unique" (below): both
    are per site, too (`vary.sys.mjs`), by functions of ours put in the engine's place before the page's scripts run,
    about 0.5 ms for each document. Frames without a site of their own (sandboxed, `data:`) get the page's values.
    Workers are reached as a debugger would (`worker.js`, 2 ms for each), or they would contradict their page.
  - Fullscreen: every document between the window and the video must agree, by process (`fullscreen.sys.mjs`).
  - Texts of the engine's own pages need a `brand.ftl`, under an address that pages' processes know, too (`resource://nivium`,
    not `resource://app`); without it they are empty.
  - Killed with the browser, GTK aborts: its lost display. Tests must quit; memory dumps are off.
  - Mozilla is never asked for anything (`nivium.js`, and `shouldSkipRemoteActivity` in `services.sys.mjs`), unless
    there are extensions: then once a day for new versions of them and for its list of harmful ones (`askMozilla`).
  - **Windows pages open** (`window.open`, for signing in with another site): `NewWindows` in `view.sys.mjs` makes the page
    at once, as its opener holds on to it, and the browser gets a tab for it (`Opened`). One that nothing holds on to
    follows the user's rules for its site, so it may go to another engine (`alone`).
  - **Extensions** are the engine's own, but their tabs, windows, buttons, menus and shortcuts belong to Firefox's interface.
    Ours are in `app/content/ext/` (registered in `chrome.manifest` and `nivium.json`), written after Mozilla's for Android
    and desktop; `parts.sh` takes three scripts and the descriptions of those interfaces out of Firefox as they are, and
    the starting list of harmful extensions. `extensions.sys.mjs`: buttons, questions before installing, what the settings
    page does. `popup.sys.mjs`: popups lie in the page's own window, over the page. Only signed ones from
    addons.mozilla.org are installed. Private tabs have none: theirs is another process with a profile that is thrown away.
    - `tidy.sys.mjs`: an extension's message to a page that never answers is kept in three processes (the extension's, the
      main one, the page's) until each has cleaned up fully, which the engine does not do by itself: 7 GB in half an hour
      with a coupon extension that sends its state every 15 seconds. Firefox's main process grows the same way. Once a
      minute, if there are extensions and those two processes grew by 256 MB, both clean up (15 to 40 ms); pages only if
      that gave less than half of it back.
    - The engine holds extensions back until it is told of a first window (`tabs.started`). From the second start on
      an ad blocker is ready before the first page asks for anything.
    - The layer must give the engine's version as its own (`number` in `parts.sh`): the store offers updates by it. The
      build number follows from the layer's content, or the engine keeps running an older copy of it.
    - The engine expects some of Firefox's objects in each window and says so only in its error console, which
      `Services.console.registerListener` makes visible: without `SidebarController`, extensions with a shortcut for
      the sidebar start halfway.
    - Missing: the sidebar, bookmarks, history, sessions, the address bar's keywords, developer tools, themes.
  - **Login forms:** `logins.sys.mjs` runs Chromium's `logins.js` beside a page, once it has a password field. The
    saved logins stay with the browser; the one picked goes to the helper with the origin it was picked for, and into the
    page only if that is still on screen.
  - **Camera and microphone:** `media.sys.mjs`. The engine announces what a page wants in the page's process; the browser
    asks, and the answer is kept as the engine's own permission, for the site of the page (also when a frame asks that the
    page lets). Tests use the engine's made-up devices (`media.navigator.streams.fake`).
  - **Notifications:** `notify.sys.mjs` answers the engine's question (only after a click or key; never in private tabs) and
    stands in for the desktop's service, which the helper cannot reach: the browser shows them (`ui/src/notify.rs`, Linux
    only), with the site's name and without the page's formatting. A click goes back to the page or its worker; a page that
    asks for the focus gets its tab in front, and the window with the desktop's leave (the token the click came with).
  - **Logins that a server itself asks for** (Basic): the engine's prompt service lands in `pageParent.sys.mjs`; the
    browser's box starts with the saved login that was used last. The helper never writes such an answer into its log.
  - **Printing:** `print.sys.mjs` and `ui/src/print.rs`. The desktop's own dialog (portal) asks first; the engine then makes
    a PDF for that paper in the helper's folder, and the desktop prints it. Without such a dialog (macOS, Windows, no portal)
    the PDF is opened instead. The engine makes a hidden copy of the page for each print; after `window.print()` the
    page waits until that is gone. Up to ten pages take the engine about half a second each: it pauses between them.
    Not through `ashpd`, which refuses a dialog's answer that leaves a value out. Ctrl+P goes to the page first; the
    engine hands back what the page leaves alone (`Unused`). Test stand-in: `testing/kit/portal.py`.
  - **Tracking codes in addresses:** `address.sys.mjs` holds back a page (or frame) whose address has a query until the
    browser's rules (`$removeparam`) have looked at it. Not at `http-on-opening-request`: there a request cannot wait yet.
  - **Questions of the engine itself** (`questions.sys.mjs`): leave a page with unsaved changes, send a form again, upload a
    folder. Firefox keeps these in its window code; without them the engine silently leaves the page, and neither loads a
    form's page again nor uploads folders. Page processes ask some of them, so the words are ours (`pageParent.sys.mjs`).
  - **The address shown:** the browser shows a typed address at once. If it never becomes a page (no content, a download,
    stopped, the user stays), `stillHere()` says which page there is; in Chromium `still_here`. Test: `still` in `engines.sh`.
  - **Saving a page** (`save.sys.mjs`): the browser asks where, the engine puts the page as it is now into the helper's
    folder, with a folder for what belongs to it, and the browser takes both to the place chosen. The helper itself may write
    to the downloads only. What is not HTML is downloaded. Ctrl+S goes to the page first, like Ctrl+P.
  - **Developer tools** (F12, "Inspect"): Firefox's own, unchanged, about 3 MB of the download. `parts.sh` takes them and
    their settings out of Firefox, `chrome.manifest` puts them where they expect to be, and `tools.sys.mjs` gives them what they
    look for in Firefox's window: a tab, and the boxes around the page they dock to (`view.xhtml`). Left out: a window of
    their own, performance profiles (shown on a website of Mozilla's), the view for small screens. Their menus are
    drawn in plain memory, not by the GPU: the compositor copies such popups to the desktop (`popup_picture`).
  - **Protected media** (`protected.sys.mjs`): Netflix, Spotify and others need Widevine, a closed module by Google.
    Nothing is downloaded, and nobody is contacted, until the user lets the first site. Then Firefox's own code
    (`GMPInstallManager`) gets it: a signed list of Mozilla's names the file at Google and its checksum. The list is looked
    at again once a day, for security updates. The module runs in Firefox's sandbox for such modules. Each site has
    to be let (`media.eme.require-app-approval` brings the engine's question to `notify.sys.mjs`). No page waits for the
    answer: it hears "no" at once, and is loaded again after a yes, by its address if it came from a form. Many players only
    look what there is while they load, so before the first click in a page the question is a button in the address bar
    (`quiet`). Private tabs use the same module, but keep nothing. The switch in the settings deletes it, and what it kept
    for sites. Firefox's own manager of such modules is replaced in `chrome.manifest`: it would ask Mozilla at every start.
    Test: `gk_protected` in `engines.sh`, with public test files of Google's.
  - Missing: location, sharing the screen.
- `ui/src/outside.rs`: links for other programs (`mailto:`). An engine only says that a page wants one
  (`Event::Outside`); the browser asks each time, without a click once per page, and starts the program itself.
  Chromium: `on_before_browse`; without it the link's error page took the page's place (up to 0.4.0). Gecko: `Chooser` in
  `services.sys.mjs`, and `allSchemes`, as the engine drops links it knows no program for. A tab opened just for such a link
  is closed again. Ladybird opens `mailto:` itself after a click and ignores the others (`ExternalURLHandler.cpp`).
- `ui/src/remote.rs`: the helper processes, over `engines/protocol.rs` (JSON lines). Each view is a window in our compositor,
  like Chromium's. One process for normal tabs, one for private ones, started when needed; a crash takes down only that
  engine's tabs. Dropdowns, context menus and alert() are drawn by our UI.
  - **An engine that hangs** (`pulse.rs`; Chromium's program on Linux, too): while one of its pages is on screen it is asked every 4 s
    whether it is there (`Ping`), and the thread that all its pages need answers. Three rounds without an answer (15 after its
    start): a bar over the page offers to restart it or to wait. A restart kills it (`Event::Restarted`): the tab on screen loads
    again at once, the others when they are looked at. Closing its last tab, or the browser, ends it as well, without waiting. A page
    that is busy forever is not meant: its engine answers. On macOS and Windows Chromium is part of the browser: not there.
    Tests: `testing/kit/stuck.sh`, which stops the engine with a signal.
  - `confine.rs` locks them in with Landlock: system files, fonts, their own data, the compositor and sound;
    not the user's files, nor D-Bus. Uploads are handed over as copies. So they open no local files.
  - Chromium leaves its files open for child processes: start programs with `downloads::program`.
- Servo was an engine here until 0.4.0 (its helper and patches: `git show v0.3.2:engines/servo/...`). It was the
  weakest of the engines and the one with the most upkeep: a build of its own (880 crates, four of them patched).
  Settings and saved tabs that name it mean Chromium now (`EngineKind`), and its data is deleted at the start.
- `ui/src/profile.rs`: who may use Chromium's data folder, and "clear data on exit". Clearing deletes all of
  `$XDG_DATA_HOME/browser/chromium` but the spelling dictionaries, after CEF has shut down, and again
  before the next start in case the browser was killed. It deletes files, it does not overwrite the disk.
  `browser/lock` is held while a browser runs: a second launch hands its address to the first (Linux: `again.rs`, a
  socket next to the lock; elsewhere Chromium's own singleton, which also tells a running version before 0.7) and
  ends; one started while the first is closing waits for it.
- `ui/src/pick.rs`: file pickers, always the desktop's own (xdg-desktop-portal, `ashpd`).
- `ui/src/chromium/asks.rs`: what pages must ask for. Files go to `pick.rs`; camera, microphone,
  notifications, clipboard and so on become a question under the address bar (`Event::Ask`). Answers are
  kept in Chromium's profile as site settings, listed under the lock. Clicks in a question's first half
  second do nothing. Location is refused without asking: Chromium only has a Google service for it, which
  needs a key and gets the nearby Wi-Fi networks. Screen sharing needs GLib's main loop running in its
  process (`run_glib` in `far.rs`), else the page gets a live but empty stream.
- `ui/src/chromium/privacy.rs`: cookies of other sites (Chromium's own setting; the shield's switch makes
  exceptions per site) and https only. Chromium's own https mode ends on a blank page under CEF, so it is
  switched off and every http request is turned into https in `on_before_resource_load`; where that
  fails, our UI asks (`Event::NoHttps`). A bad certificate stays an error. Gecko asks with a
  page of its own, for both; Ladybird has no such mode.
- Nothing goes to Google on its own: `OFF`, `LENS` and `QUIET` in `ui/src/chromium/mod.rs`, the settings in
  `privacy::apply` (downloads and passwords are not looked up there), and `privacy::prepare` for the spelling dictionary of a
  new profile. Every run of the kit watches whom Chromium speaks to (`at_home`), and the job `asks` does what else might make
  it ask. After each update of CEF, check also some minutes of idling. The price: no warning about dangerous downloads or
  leaked passwords, revoked certificates are updated only with CEF, a new profile has no spelling check.
- **Protected media in Chromium** (`ui/src/chromium/protected.rs`, `protected.js`): on Linux it plays with the module that Gecko
  has downloaded. `module::place` links it into Chromium's profile, where Chromium's own downloads would put it; Chromium
  reads that folder only when it starts, so the browser has to restart once (`Message::Restart`). If Gecko has no module at a
  start, or the user has switched it off, Chromium's goes too. Newer versions come through Gecko, which is started for that
  once a day at most, when something plays, and ended again (`Engines::rest`).
  Chromium has no question per site on Linux, so `protected.js` stands before the two functions a page can ask with
  (`requestMediaKeySystemAccess`, and `decodingInfo` with a `keySystemConfiguration`) and waits for the browser's word. A site
  that may not gets the engine's own "no". The answers are in `protected.json`, those of private tabs in memory only.
  To pages the stand-ins look like the engine's functions, but for what `?look` of `protected.html` reports.
  Test: `cr_protected` and `cr_protected_no` in `engines.sh`.
- **Where it cannot play** (Chromium on macOS and Windows, or when all data goes at exit; Ladybird) the browser offers to load the
  page in a Gecko tab (`Instead` in `engine.rs`, `Tab::wants_protected`). "Not now" counts for that address; the next page asks
  again. As in Gecko, a page that asks before the first click only gets the button in the address bar, except on well-known
  streaming sites (`address::streams`). Ladybird's pages cannot ask at all: there that list decides.
- **Chrome style** (`RuntimeStyle::CHROME`, both places in `chromium/mod.rs`): Chromium's own browser
  machinery runs underneath, so extensions work as in Chrome. `chromium/extensions.rs` reads them from
  the `extensions.settings` preference (installing, removing, switching off is Chromium's, in its store
  and chrome://extensions) and presses their buttons. CEF has no call for that: `chromium/devtools.rs`
  speaks Chromium's DevTools protocol over two socket pairs that never leave the process
  (`--remote-debugging-pipe` on fds 3 and 4) and calls `Extensions.triggerAction`. Pages are not told
  (`AutomationControlled` off). Chromium pins every extension it installs to its own
  toolbar, which is there but never seen; with buttons in it, it was laid out anew for every frame, on screen or not (half a
  processor core, up to 0.7.0). `extensions::unpin` keeps it empty; ours has its own setting. Chromium's own windows: an extension's popup is a subsurface of the
  page window (`Shell::Bubble`, put under our toolbar's buttons); dialogs ("Add this extension?") are
  toplevels with no title (`Shell::Dialog`, centred over the tab on screen); a window `chromium-browser`
  with a title is a tab an extension opens and becomes a tab of ours (`on_before_browse`). Our tab
  windows have no title either: they are matched in the order asked for, at their first commit.
  Downloads of `.crx` files are left to Chromium's installer.
- `ui/src/passwords.rs`: the password manager, for Chromium's and Gecko's pages. One file,
  `$XDG_DATA_HOME/browser/passwords`, XChaCha20-Poly1305; the key is in the desktop's keyring (Secret
  Service, `oo7`), made with the first saved password. No keyring, no saving: the passwords page says
  why. `chromium/logins.js` runs in each main frame: it reports where a login field with the keyboard
  is, and what a login form sends; it fills only what the user picked in our list (`Tab::login_menu`).
  Chrome's own password manager, form history, address and card autofill are off (`privacy.rs`), and so
  is its session restore (`prepare` deletes `Default/Sessions`). Tests: `withkeyring.sh`-style private
  bus with its own gnome-keyring, never the real keyring.
- `ui/src/certificate.rs`: the lock in the address bar: the certificate, read from what the engine got (DER)
  in the same way for both engines. A bad one turns the lock into a warning, also after "open anyway".
- `ui/src/chromium/label.rs`: where a link leads. Drawn without the GPU, shown by our compositor as a small
  layer: a redraw of the UI's window at every link would cost speed.
- Printing, saving a page, the developer tools and the page's menu are Chromium's. Entries that hand
  something to Google are taken out (`menu_ids::NOT_OURS`; the numbers may change with CEF), searching for
  selected text uses the user's engine. Ctrl+P and Ctrl+S go to the page first (`engine::PageKey`).
- Chromium's own windows do not say what they are (the developer tools): the compositor
  is told before one comes (`ToCompositor::DevTools`). "Leave this page?" is a question of ours.
- `ui/src/updates.rs`: whether a newer version is out, from the GitHub releases (Settings > General, on by default):
  once a day, the first time a minute after the start, without cookies (over Chromium's network stack or `net.rs`); drafts,
  prereleases and a 404 (the project still private) say nothing. Nothing is installed by itself: a message on the
  page, once for each version, a dot on the menu button, "Update to VERSION" in the menu, which brings the message
  back, and a line in the settings. What they offer fits how the browser was installed: a package gets the command
  for a terminal, by the package source that `install.sh` left on the system (none: `install.sh` itself), an
  AppImage a button. Kept in `updates.json` in the data folder.
- `ui/src/updating.rs`: that button. The new AppImage is written next to the old one, checked (the release's
  `SHA256SUMS`, signed with `website/nivium.asc`; the version is in the file's name there, so an old release cannot pass for
  a new one) and renamed over it: the running browser keeps its own file, the path stays (Ubuntu's AppArmor
  profile and menu entries name it), and the next start is the new version. "Restart now" brings the tabs back whatever
  the settings say. Only the AppImage the browser really runs from: `APPIMAGE` alone may be that of the program that
  started it. The signature must be RSA with SHA-512 (`publish.sh` asks gpg for that); a new signing key needs a release
  signed with the old one first.
- A build with the feature `fake-updates` asks where `NIVIUM_RELEASES` says, takes the key in
  `NIVIUM_KEY`, and is the package of the system under `NIVIUM_SYSTEM`; the kit's server has
  `/release?VERSION` and `/files/`, and its configs switch the check off unless a test switches it on
  (`testing/kit/update.sh`).
- `ui/src/places.rs`: history and bookmarks for every engine, `$XDG_DATA_HOME/browser/places.json`,
  written every few seconds off the UI thread. Private tabs record nothing; "clear data on exit" clears
  history (not bookmarks) on quit and again at the next start. It is the only history: Chromium and Gecko are told to
  keep none (`history.saving_disabled`, `places.history.enabled`), at the price of the colour of visited links, and
  what they wrote before, and Chromium's list of open tabs, is deleted at the start (`profile::forget_visits`; Chromium's
  also on quit). The kit's job `visits` looks through all files for a visited address. The address bar's list (`Offer`): open
  tabs, bookmarks, history, and the search engine's suggestions only if the user switches them on.
- Everyday things: site icons in tabs, a tab menu (reload, duplicate, pin, mute, close others/right),
  tabs move by dragging (`direct::DRAGGING`; let go well outside the window, or by the tab's menu, they
  go on in a window of their own, page and all), windows (Ctrl+N, Shift+click on a link, window.open with
  window features), fullscreen (F11 and pages'; while fullscreen the page lies
  beneath our window, else the desktop stops giving our window frames), zoom kept per site and Ctrl+wheel,
  page source (Ctrl+U), windows and tabs back after a restart (`session.rs`, off by default; written every few
  seconds while they change, so also after a crash, with Ctrl+Shift+T if the setting is off; not by themselves after
  two crashes in a row within 30 s of the start; only the tab that was on screen loads, the others when they are
  shown: `Browser::fill`, `wake`), making it the default browser (`desktop_file.rs`: the
  installed entry if a package put one there, else it writes its own into `~/.local/share/applications`; for
  an AppImage, with the AppImage file as the program).
- Tabs that sleep (`ui/src/sleep.rs`, `Settings::sleep_after`: 30 minutes, 0 is never; after 5 minutes when less than a
  tenth of the memory is left): the page is unloaded and loads again when its tab is shown (`Tab::asleep`). `Tab::may_sleep`
  holds what the browser itself knows (pinned, a question open, recording ...); the engine then decides, as only it knows
  whether something would be lost, and answers `Event::Slept` only if the page is gone; else it is asked again after the
  same time. Chromium: `SleepPage` in our CEF patch discards the page with the checks of Chromium's own Memory Saver, which
  cannot be used itself (it knows 2, 4 and 6 hours, and never touches a window's active tab: every tab of ours is one).
  An engine without the patch leaves the pages awake. Gecko: `sleep.sys.mjs` collects history, scroll position, fields and
  session storage as Firefox's session restore does, `View.#busy` and `NiviumPageChild.#rest` say what must stay awake. The
  browser gets all that as text (`Tab::kept`), closes the tab in Gecko, and gives it to a new one when it is shown
  (`Command::Restore`), so extensions do not see tabs that sleep. Ladybird's tabs never sleep: its helper has no way to give
  a history back. Tests: `testing/kit/sleep.sh`.
- Gecko ends when it has had no tab for a minute (`Message::Idle`, `Remotes::rest`), unless it is the engine for new pages,
  has tabs that sleep (it takes 1.5 s to start again: a tab is back after 1.9 s instead of 0.45), or something still goes on in
  it: a download, an extension being added. If memory is short it ends in the first two cases, too. Session cookies exist only
  in its memory: the
  browser holds them until the next one starts (`ToHelper::Cookies`). The Gecko for private tabs never ends early, as all
  that they have stored goes with it.
- Linux, Gecko tabs out of sight: the engine keeps what it has drawn of a page on the graphics card as long as the page's
  window has its size, 150 MB each at 2560x1440. Hiding or minimizing the window changes nothing. So ten seconds after a tab was
  left our compositor makes its window tiny (`ToCompositor::Small`), while the page inside is held at its size and notices
  nothing (`View.#shrink`); then Gecko is told to drop its caches of drawn things (`forgetDrawn`) and the page's process to
  clean up (`#slim`). Five tabs: 221 MB on the card instead of 931, RAM 914 MB instead of 1005.
- Gecko draws one blank frame as a page is hidden, and more when it is shown again, until the page has drawn itself. The
  compositor shows the last picture from before (`Held`) until Gecko says `Whole`: after 9 ms instead of a white flash and the
  page after 55. Tests: `shown_again`, `gk_shown_again`.
- Memory of the main process: large blocks go back to the system when they are freed (`give_back` in `main.rs`: glibc
  keeps them otherwise), and the start page's picture is kept packed once the graphics card has it (`scene::packed`).
  With five small pages it has 112 MB of its own (139 before); of these the filter lists are 11, the graphics driver 25,
  Chromium's own work most of the rest.
- Linux: Chromium's program runs only while something needs it (above). Our compositor always runs: every engine's pages are
  shown by it. The browser's own small
  requests (filter lists, updates, sync) then go through `net.rs` (ureq, rustls, the system's certificates), or start Chromium
  if the desktop has a proxy; so do the parts of an update (`net::parts`); never through Gecko, whose word the browser would have to take for an update. macOS and
  Windows start Chromium at once as before: there it shares the main thread or brings up its own windows. Tests: `gk_alone`,
  `gk_lists` (`windows.sh`), `sync_alone`.
- The last windows close at once (`App::quit_now`), and only then the engines end: Gecko takes 0.2 s for it on Linux and up to 3 s
  on Windows. Waiting is done on a thread of its own. Not in a `Task`: iced takes its first step on the main thread, and what blocks
  there blocks the interface, so work goes to a thread and the task waits for its channel.
- Quitting (`chromium::shutdown`): cookies are flushed first, every browser is closed and waited for
  (`ALIVE`), Chrome's spare page process is off. It takes 0.7 to 0.8 s. Chrome style ends its message loop
  only when nothing keeps it alive, so `on_before_close` must close the window around each page
  (`PageWindow::can_close` has to say yes: an unanswered question counts as no), and
  `--no-startup-window` must not be used together with the DevTools pipe. Should it ever hang again, the
  process ends with `_exit` after 8 s and says so; look at `KeepAliveRegistry` then. (A thread that waits
  for the zygote is only Chromium's normal reaper.) Never stop the zygote by a signal (Chromium then
  crashes on a failed check), never hang up the DevTools pipe first (Chrome style then closes all windows
  itself during shutdown and crashes).
- **Glass** (settings `glass` and `glass_kind`; `ui/src/glass.rs`, `glass.wgsl`, `Look::glassed`): the window paints its own
  background, the start page's picture out of focus and brought to a light that words can be read on, and panes of glass on
  it. Nothing of the desktop shows through, so it needs no blur from the desktop and looks the same everywhere. The page
  always lies beneath the window here, under an opening with round corners.
  - *Frosted glass* is the first look: the picture far out of focus (48x27 pixels, in 16-bit floats), still, smoked panes
    (`fs` in the shader).
  - *True glass* has the picture up to 384 pixels wide, in five sizes, so every pane picks how blurred it sees it. Its edge
    is a lens: it bends the picture and splits its colours a little (`liquid` in the shader). Two bodies can melt together
    (the drop under the active tab), panes swell and light up under the pointer, menus grow out of a drop; springs move all
    of it (`motion.rs`: `Spring`, `Flow`) and stop asking for frames when they rest. A pane sees the window's background,
    not the page or the words under it: that would mean copying the finished picture for every pane, every frame.
  - The sharper picture takes some 30 ms, so it is made on a thread (`scene::sharp_backdrop`), a quick one stands in.
  - Unit tests check that words can be read on many pictures and through every kind of pane (`words_can_be_read_*`).

  `glass::on` puts a widget on a pane, `motion::drop_in` does it for every menu and box. WGSL reserves many words (`from`):
  the unit test `the_shader_is_valid` finds that before the browser does. Code taken over from others has its licence in
  `ui/licenses/`; `packaging/rust-licenses.py` puts those into the packages.
- `ui/src/downloads.rs`, `ui/src/chromium/download.rs`: downloads into the user's download folder without
  asking, as `name.part` until complete, never over an existing file. CEF stops reporting a download when
  its page closes, so a closed tab's page stays, emptied, until its downloads end.
- `ui/src/sync/`, `server/`: sync over a server of the user's own ([SYNC.md](SYNC.md) is for users). Off, it makes no
  request. On, one thread waits for news (`GET ?after=N` is answered at the next change) and one brings both sides
  together (`round.rs`), 2 s after a change here (tabs: 15 s), never on the UI thread; settings are taken in by the UI
  (`Event::Settings`). `code.rs`: one secret of 160 bits gives the vault's name, the token and the key (SHA-256 with a
  label each); a change there locks out every code in use. `merge.rs`: three versions, ours, theirs and the last common
  one (`sync-bookmarks.json`, `sync-settings.json`). That one counts only if `places.json` / `settings.toml` name it
  (`synced`), and if it is in the other side's past (`Doc::was`): so neither a lost or restored file here nor an old
  copy put back on the server ever deletes anything. A new setting is synced unless `settings::OWN` has it. Settings and
  values a version does not know are passed on. If older versions would read a part wrongly, raise `round::FORMAT`.
  The history has its own way (`history.rs`), as it is large: a small part for each computer (`recent.COMPUTER`, at most
  once a minute) and one for each month (`history.202612`), written only once a computer has more than 200 pages that are
  new. Taking the same in twice or in another order changes nothing, so it needs no common version; what is known of the
  parts is in `places.json`, with the history. What was forgotten is a time, for one page (named by a hash) or for all.
  The server stands alone, outside the workspace, with a `Cargo.lock` of its own.
- `ui/src/keys.rs`: physical keys as evdev codes for the page.
- `ui/src/content.rs`: the page area: pointer input, its place in the window, the hole.
- `vendor/iced_wgpu/`: iced's drawing part at the pinned revision, with two changes of ours. On Linux it asks for
  OpenGL only where Vulkan has no graphics card (`Compositor::request`): asking alone loads a second driver and Mesa's
  compiler, for good. And a fix: a large picture is uploaded by
  a thread of its own; when that handed over work while a window got its surface (opened, resized), wgpu 30 ended the
  whole browser ("Failed to wait for GPU to come idle before reconfiguring the Surface"). They now take turns
  (`SUBMISSIONS`). To see it: a program that loads 8 MB pictures, eight at a time, in a window that is resized all the
  time dies within seconds without the fix (iced-rs/iced#3562 has one). wgpu 31 is said to have it fixed: drop that
  part once iced uses it, after trying the same again. A new iced revision needs the
  folder made anew.
- `vendor/wgpu-hal/`: for Windows only: our picture is handed to DirectComposition on a surface of its own that lies above
  the pages, with see-through parts where a page is. DX12 only there.
- `ui/src/style.rs`, `ui/src/icons.rs` (icons drawn for this project), `ui/src/settings.rs`
  (`$XDG_CONFIG_HOME/browser/settings.toml`), `ui/src/address.rs` (what typed text becomes).

## Build

```
./setup-cef.sh DIR         # links our own CEF into ./cef; without DIR, Arch's `cef` package
cargo build --release
cargo test --release
cargo test --manifest-path server/Cargo.toml --target-dir server/target   # the sync server
./target/release/browser [address]
./build.sh                 # the same, with Gecko (240 MB)
```

To replace the browser in use by a finished, tested build, its engine included, once it is closed:
`./install-when-closed.sh target-fp/release`.

### Packages

```
packaging/linux/build.sh [arch|debian|fedora|appimage|all] [OUTDIR]   # default all, dist/
packaging/linux/smoke-test.sh debian|fedora|arch PACKAGE              # install on a fresh container, start it
packaging/linux/smoke-test.sh debian|fedora|arch APPIMAGE PACKAGE     # the AppImage, with what the package needs
packaging/linux/desktop-test.sh PACKAGE|APPIMAGE                       # unpacked, in the kit's desktop, with the GPU
```

The browser is compiled once, in a Debian 13 container (`Dockerfile.build`; glibc 2.41,
the oldest of the systems; it needs 2.39), against our own CEF (`CEF=DIR`, default the one `./cef` points to;
`libcef.so` needs only glibc 2.25: it is built with Chromium's own sysroot). The same files then go into
each package, made in a container of its system, whose own tools say what the package needs: `dpkg-shlibdeps`,
rpm's automatic requirements, pacman's file lists (`packaging/arch/PKGBUILD` gets them filled in). Debug data
(the programs' and libcef's function names) goes into `nivium-VERSION-debug.tar.zst`; it is found by
build id (`gdb` with `debug-file-directory`). cargo's downloads and the build folders stay in `target-pkg/`.

Until 0.1.2 it was called The Browser (package `the-browser`, id `io.github.trycoffee.TheBrowser`, repository
`TryCoffee/the-browser`, which GitHub leads on to the new one as long as nothing else gets that name). What brings
old installs over: `replaces` in the PKGBUILD, `Obsoletes` in the .spec, the empty `the-browser` .deb (`package.sh`),
the pacman index under both names (`publish.sh`), and `OLD` in `website/install.sh`. The programs, the data folder
and the settings folder were never called that: they are `browser`.

Layout: everything in `/usr/lib/nivium` (the programs are found next to each other, libcef by
`$ORIGIN`), `/usr/bin/nivium` a link to it, the desktop entry and AppStream data under the id
`org.nivium.Nivium`, which is also the windows' app id (`desktop_file::APP_ID`). Chromium's
sandbox helper `chrome-sandbox` is setuid root, as in Chrome's packages: Chromium uses it where user namespaces
are not allowed (in docker, for one), else it uses those. The AppImage has no helper (it cannot be setuid)
and needs user namespaces. appimagetool and its runtime are fetched from their GitHub releases, pinned by
SHA-256 (`build.sh`, `tools`); update information for AppImageUpdate is in the AppImage, the `.zsync` next to it.

The smoke test starts the browser in a headless sway without a GPU (pixman) and checks its window and app id;
Chromium needs a GPU to hand its frames to the desktop, so there it only says that it is not available.
`desktop-test.sh` runs the unpacked package (or the AppImage itself) in the test kit's desktop with the GPU: a
page in every engine, and Chromium's page processes in their sandbox (seccomp, namespaces of their
own). The AppImage's runtime unmounts it when the program closes a descriptor of the runtime's, which sat where
the DevTools pipe goes (`chromium/devtools.rs` moves it aside).

`.github/workflows/packages.yml` cannot build CEF (hours, 130 GB). It takes our CEF build from a release
asset of this repository (`cef-*.tar.zst`, a tar of the `dist-fp/cef_binary_*` folder) and builds and tests
everything else.

### Releases, the package source and the website

1. Push the tag `vVERSION`: the workflow attaches the packages to a draft release.
2. `packaging/repository/publish.sh vVERSION`, on the computer that has the signing key: signs the packages,
   publishes the release, and points the package sources for pacman, dnf and apt at it. There is no server; they are
   the files of the release tagged `repodata` (the script says how). Then it has the website built again.
3. `packaging/repository/test-install.sh IMAGE` for debian:trixie, ubuntu:26.04, ubuntu:24.04, fedora:45, fedora:44,
   archlinux:latest and opensuse/tumbleweed, with `SITE=https://nivium.org`: the command from the
   website, in a fresh container.

`website/` is the page, `install.sh` and the public key; `.github/workflows/website.yml` puts it on GitHub Pages at every
change and once a day, with `downloads.json` for the README's badge: how often the browser's own files were downloaded
(GitHub's total counts checksums, sources and our engine builds too). Its mountains are the browser's own (`ui/src/scene.rs`, views 0, 2, 9, 11, 12, 13, 15 and 19).
What containers cannot show: they have this computer's kernel. Ubuntu's forbids Chromium's sandbox to programs without
an AppArmor profile; that was tried in virtual machines (24.04 with the AppImage and the profile `install.sh` adds, 26.04
with the package, whose setuid helper needs none).

### Our own CEF

After a change in Chromium's source: `engines/cef/diff.sh` first (the build refuses a source that does not
match the patch), `start.sh compile`, wait until `progress.log` says `compile exit 0`, `pack.sh`. Functions of
ours that Chromium calls through a pointer need `NO_SANITIZE("cfi-icall")` at the call, else it stops with
SIGILL.

160.0.8195.92 (CEF itself still names an older release; three of its patch hunks are redone for it) with H.264/AAC, our protection from fingerprinting (below) and Chrome's own speed profiles
(PGO), which Arch leaves out. Together with the newer version that is worth 29 % in Speedometer 3.1: 12.7
against 9.8 with Arch's 158 (2026-12-15, three runs each in turns).

```
engines/cef/start.sh all       # fetch and compile in the background, lowest priority, ~/projects/cef-build
engines/cef/start.sh compile   # goes on after a stop or a reboot; only what changed is compiled
engines/cef/pack.sh            # dist-fp/..., the DIR for setup-cef.sh
```

A full build takes 2 h 42 min on 16 threads and 130 GB of disk. `libcef.so` keeps its function names, for
`gdb`.

A newer patch release of the same branch (160.0.8195.86 to .88) needs no `fetch`, after which everything would be compiled
anew: take only the difference and apply it to the source as it stands, with our changes in it. Then `compile`,
`compile-win` and `compile-mac` take three to five minutes each. If `DEPS` is in it with new versions of Skia, Dawn
or ANGLE only (.88 to .92): in each of `third_party/{skia,dawn,angle}` `git fetch --depth=1 origin COMMIT` and `git checkout COMMIT`,
and leave them out of the patch (`git apply --exclude=third_party/skia ...`); then it takes about a quarter of an hour.

```
curl -sS 'https://chromium.googlesource.com/chromium/src/+/refs/tags/OLD..refs/tags/NEW/?format=TEXT' | base64 -d > new.patch
git -C chromium/src apply --check new.patch && git -C chromium/src apply new.patch     # and CHROMIUM= in build.sh
```

One file changed, but everything would be compiled anew (the tools were unpacked again, so all looks older)? Take its
command from `ninja -t commands`, compile it alone, and link `libcef.so` with it by the last link command: minutes, not hours.

The patch also takes out CEF's `SetBackgroundVisible(false)`: pages that name no background were see-through, so black text
stood on our dark window. Now they are white, or dark if they ask for that (`color-scheme`), as in Chrome. Where the official
CEF is used, `background.js` stands in.

For macOS (Apple's chips), also on Linux: the macOS SDK from Xcode first (into `mac-sdk/` in the build folder: `build.sh`
copies it to its place, as every update of the source clears that; Apple does not allow passing it on), then

```
engines/cef/start.sh fetch-mac     # what Chromium needs besides, after `fetch`
engines/cef/start.sh compile-mac   # "compile for macOS exit 0" in progress.log; 2 h on 36 threads, 2 min after a small change
engines/cef/pack.sh mac            # mac-dist/, to be copied to cef/own/ in the source folder on the Mac
```

`packaging/macos/bundle.sh` takes the framework from `cef/own/` if there is one. The browser is still built with
the headers of the official CEF 158: its calls are the same. The V8 snapshot is the plain one, as Chromium cannot make
the other when it is built on another system; start-up takes as long as with the official build. Fonts: pages see those
that come with macOS, not the user's (`IsFromSystem` in `platform/fingerprint.cc`). The graphics card stays what it
is: Macs have few, and nothing else fits them.

A minimised window: macOS takes attached windows off the screen first, and a Chromium page is one. A still picture of it stands in
inside our window until it is back (`mac_still.rs`, `shrink` in `mac.rs`). Test: `testing/mac/dock.sh APP`.

Test on the Mac: `testing/mac/buttons.sh APP` (close, minimise and zoom clicks, closing, quitting) and
`testing/mac/drive.sh APP "steps" ADDRESS` (clicks, keys, wheel and pictures of the window, in any engine; it says what
it can do). Behind the lock screen a single new frame can show up to two seconds late (the browser has drawn it), and
pages in Chromium get keys, but no clicks. On an unlocked Mac they get neither, nor the wheel, as the app is not in front
and Chromium's page is a window of its own; the address bar and the other engines' pages do.

The Mac has keys of its own (`shortcut_for` in `main.rs`): ⌘[ and ⌘] go back and forward, ⌘⌥← and ⌘⌥→ or ⇧⌘[ and ⇧⌘]
switch tabs, ⌘Y is the history. ⌘H stays the system's, and Option belongs to text.

### macOS: the other engines, the disk image

On the Mac, in this order; `bundle.sh` puts in what it finds and signs it for this computer only:

```
engines/gecko/layout-mac.sh target-pkg/gecko/mac          # Mozilla's own build, our layer
packaging/ladybird/mac.sh SOURCE                          # from a finished build of the fork (`Meta/ladybird.py build`)
cargo build --release && packaging/macos/bundle.sh OUT    # OUT/Nivium.app
packaging/macos/dmg.sh OUT/Nivium.app Nivium.dmg
```

The helpers draw into IOSurfaces, which the browser shows in a layer beneath its own picture. Not signed by a developer
account: whoever downloads it has to allow it once in System Settings (docs/INSTALL.md).

### Windows

Built on Linux, engine and browser. Microsoft's headers and libraries come from Microsoft (`engines/cef/win-sdk.sh`, and
`cargo-xwin` for the browser); neither may be passed on.

```
engines/cef/start.sh fetch-win && engines/cef/start.sh compile-win    # after `fetch`; "compile for Windows exit 0" in progress.log
engines/cef/pack.sh win                                               # win-dist/..., the CEF_DIR
engines/gecko/layout-win.sh GECKO_DIR                                 # Mozilla's own build for Windows, our layer; needs 7z
RUSTFLAGS="-C target-feature=+crt-static" cargo xwin build --release --target x86_64-pc-windows-msvc \
    -p browser --features library --example nivium
packaging/windows/package.sh nivium.dll CEF_DIR GECKO_DIR OUT         # the program's folder and a zip
ISCC.exe /DVersion=X nivium.iss                                       # in OUT, on Windows: the installer (Inno Setup)
```

- What `win-cross.patch` and `win-sdk.sh` are for: Chromium's build files expect Windows as the host, and its sources write the
  names of Microsoft's files with other capitals than Microsoft does (links in the SDK's folder stand in).
- The V8 snapshot is the plain one, as on the Mac. No RLZ (Google's count of who brought it a user), which CEF's own build has.
- The program is a library: Chromium's sandbox needs the browser and page processes to be the same starter, so CEF's
  `bootstrap.exe` is our `Nivium.exe` (`brand.mjs` gives it our icon and name) and loads `Nivium.dll` (`RunWinMain`).
- Pages are child windows of ours (`chromium/win.rs`); our picture lies above them by DirectComposition. Extension popups are
  Chromium's own windows, caught as they are made and kept under our button.
- **Gecko** is started by the browser itself (`gecko` in `remote.rs`; no script): Mozilla's `firefox.exe`, unchanged, with
  our layer as its application. Widevine only trusts programs with Mozilla's signature files beside them. Its processes
  are in a job of ours (`windows::Leash`) and end with the browser, however that ends.
  - Its page is a window of its own process, which becomes a child of ours: `Layer` names it, `Put` says where it belongs. The
    layer moves it itself (`win.sys.mjs`, by js-ctypes), so that none of our threads waits for Gecko. Around it lies a frame of
    ours (`frame` in `chromium/win.rs`), which we can move, switch off and take away whatever Gecko does.
  - When Gecko hangs, a message takes the page's place (`stuck_page`) instead of a bar above it. Windows hands a click to the
    thread of the lowest window there, also if that is switched off, and leaves it to that thread to pass it on. And a window
    shares its queue for input with its child: the two are taken apart until Gecko answers again (`Stuck`), or the click
    somebody made in the page would hold up all that follow.
  - Alt+F4 pressed in a page is ours to handle (`Shortcut::CloseWindow`). Chromium would close its own window with it: one tab.
  - Keys go to the page's window as Windows gives them. So the layer knows our shortcuts (`Chords`), and hands them back
    (`Chord`). Gecko goes by whether its window is the active one, which a child never is: it is told so (`focus`).
  - It speaks over its standard input and output, which it opens itself: the engine has no such pipes on Windows (`pipe.sys.mjs`).
  - Mozilla's programs note in the registry how they started (`HKCU\Software\Mozilla\Firefox`, by path); the uninstaller
    removes that. An empty `C:\ProgramData\Mozilla-...` stays.
- Full screen: winit leaves the taskbar's place free if the window was maximized; `windows::fill` answers for it. Another
  scale: Gecko hears of it only as a whole window, so the layer tells it (`put` in `win.sys.mjs`).
- Windows locks files for reading, too: what a second start reads lies in `lock.note`, beside the lock.
- The end: winit asks the program before it waits, and waits even if the answer was "stop". Without a window no message comes
  to wake it, and the browser stayed for good, unseen. So it sends itself some (`windows::wake`).
- Data: `%LOCALAPPDATA%\Nivium`. The key of saved passwords is sealed by Windows for the user (DPAPI).

### Protection from fingerprinting

`engines/cef/fingerprint.patch`, about 1,800 lines; the rules are in `platform/fingerprint.h` there. The
browser process has a secret, new in each run, and hashes it with the top-level site (registrable domain)
into a number. Each page, frame and worker under that site gets it (`ContentBrowserClient::GetFingerprintToken`,
then `ExecutionContext::FingerprintToken`; Chromium already had a slot for such a number). With it:

- pictures read back (canvas, WebGL): single steps of color, at edges only; plain areas, transparency and
  reads up to 64 pixels stay exact, or click detection on canvases breaks;
- sound, text and box sizes: tiny changes, the same for the same value; boxes never get smaller (text
  would wrap) and sizes in 1/8 px stay;
- another graphics card of the same maker and another thread count (6 to 16, never above the true one),
  also per site. Not one card for everybody: "GTX 980", thought to be common, was one browser in 63,000 at
  EFF's Cover Your Tracks, and so marked ours everywhere. No value that stays the same may be a guess:
  look there how rare it is ("detailed view");
- no WebGPU architecture, and only the fonts of the large distributions (on macOS: those of the system). Memory is 8 GB at most for
  everybody, as request headers carry it.

CEF's preferences `cef.fingerprint_protection` and `cef.fingerprint_exceptions` switch it
(`chromium/privacy.rs`); the UI shows the switches only if the CEF has them. `testing/kit/fingerprint.sh`
shows what a page sees with and without, after a restart and on another site. Not covered: SVG text sizes, byte-sized sound data, screen size, time zone, languages, browser version. Cover Your
Tracks says "randomized" if four of five values differ between two of its sites: ours are picture, WebGL,
sound and threads. About one time in six both sites get the same thread count and it says "unique". In Ladybird the
same rules are in our fork (`Libraries/LibWeb/Bindings/Rust/src/fingerprint.rs`; the helper gets the switch and the
excepted sites as `Fingerprinting`), without tiny changes to text and box sizes: 9 ms per million pixels, not 1.6. A script that works against this
very protection can get past some of it; ones that only hash what they read cannot. Reading back a
picture where every pixel differs takes 10 ms per million pixels, not 4.

The same patch has what blocking needs (`uncover.rs`): `ContentBrowserClient::AllowWebSocket`, asked by
`WebSocketConnectorImpl`, and a lookup of names in CEF's `request_context_impl.cc`; Chromium's lookups through the
system now always ask for the real name, too (`AI_CANONNAME`).

## Testing without touching the desktop

`testing/kit`: run with `bash`, `WORK` is a scratch folder, `B` the browser to test. The kit needs
`browser-latency` (a headless sway with an input probe) next to this folder: a separate project, not
published (yet).

- `all.sh [quick]`: everything that worked must still work: `regress.sh`, `leave.sh`, `import.sh`, `settings.sh`,
  `side.sh`, `sync.sh` (two browsers and a sync server; `sync_history` takes 2 minutes: build `server/` with `--release` first) and more side by side (each check in its own folder, desktop and web server port), the typing test alone afterwards.
  20 minutes. At most 2 desktops: 4 and another program once hung the graphics driver of the real desktop; the
  kit stops everything at the first driver error. It waits while a game runs (`game.py`; `FORCE=1` does not), at nice 10.
  In every run Chromium writes down whom it speaks to; a job fails if that is anybody but the kit's server
  ("Chromium speaks to nobody else"). A job whose pages are about another host names it in `outside` (`lib.sh`).
  Each script also runs alone. `film.sh`: eight shots of a movement.
- `upgrade.sh OLD NEW`: a profile made by one version works in a newer one.
- `menus.sh`: modifier keys that must not stay down for pages, in all engines, and the menus of tabs and text fields.
- `engines.sh`: what the helper engines Gecko and Ladybird can do, in normal and private tabs; in every engine the size of
  pages, and everyday use of several tabs.
- `stuck.sh`: an engine that stops answering.
- `fingerprint.sh`: what sites can tell this computer by (`ENGINE=Gecko` or `Ladybird` for those; Ladybird needs a short path as `WORK`). `foreign.sh ENGINE`:
  cookies and storage of sites embedded in a page. `quit.sh`: how long quitting takes. `speedometer.sh ROUNDS NAME=BROWSER...`: scores, taking turns.

Below it:

`~/projects/browser-latency` runs apps in a private headless sway; its probe follows scripts:

```
~/projects/browser-latency/bench/run.sh NAME script:FILE ./target/release/browser
```

Pickers, permissions and notifications: `testing/ask.html` with `testing/fakeportal.py DIR` running on the
same private bus; `--use-fake-device-for-media-stream` gives a fake camera (it fakes screen sharing too).
KDE's real dialogs work inside Pier's nested KWin: start `xdg-desktop-portal-kde`, then
`xdg-desktop-portal`, by hand there with `XDG_CURRENT_DESKTOP=KDE`, and kill both before `quit`.

Script commands: `move X Y`, `click`, `type TEXT`, `key CODE`, `ctrl CODE`, `ctrlshift CODE`,
`alt CODE`, `altgr CODE`, `locks N` (lock keys that are on: 2 Caps Lock, 16 Num Lock), `wait MS`, `shot FILE` (raw RGB 2560x1440), `time NAME CODE|click X Y W H` (ms from
input to changed pixels). `LAYOUT=pl` gives the test desktop that keyboard layout. Codes are evdev (28 Enter, 1 Esc, 20 T, 33 F, 38 L, 51 comma).

## Measured (2026-12-14, headless 2560x1440 at 180 Hz)

Input to changed pixels, median (95th percentile). UI alone: address bar 6.8 ms (7.1), menu 6.7
(10.3), tab switch 6.8 (10.5); taken before the probe's timing fix (see `RESULTS.md` there).

In a real page, after that fix, runs interleaved:

| | click | key |
|---|---|---|
| Chromium itself | 8.7 (13.0) | 9.1 (12.0) |
| CEF in its own window | 8.5 (11.9) | 9.5 (12.3) |
| this browser | 10.4 (14.1) | 10.2 (13.6) |

## Not there yet

- Protected media in Chromium tabs on macOS and Windows: services want the browser signed for Widevine, by Google or castLabs.
  Ladybird has nothing for it.
- Ladybird does not block trackers behind a site's own subdomain (CNAME), nor in WebSockets. WebTransport is not checked.
  Ad boxes with scrambled class names stay (wp.pl).
- Ladybird has its own reading of the lists: some stand-ins, limits, no Global Privacy Control, and harmful pages
  (it refuses them itself; `load_now` and its `Url` event show our warning instead).
- Location, clicks on a page's notifications (they show as "Chromium"), resuming downloads after a restart. Ladybird's pages are not asked about unsaved changes. Clearing data without closing; folders for
  bookmarks (imported ones lose theirs); cursors that are a page's own picture (the arrow stands in).
- Gecko: location and sharing the screen are refused; no
  extensions in private tabs. Which camera or microphone is used, the engine decides.
- Ladybird: links for other programs do nothing, except `mailto:`, which is opened without asking.
- macOS: input methods and dead keys in the helper engines. Windows: Ladybird, notifications of
  pages in Gecko tabs, a test on Windows 10.
- Linux: Wayland only. Data: `$XDG_DATA_HOME/browser/chromium` (macOS: `~/Library/Application Support/browser`).
