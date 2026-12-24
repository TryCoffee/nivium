<p align="center">
  <img src="docs/images/icon.svg" width="128" height="128" alt="The Browser's icon">
</p>

<h1 align="center">The Browser</h1>

<p align="center">
  <b>A fast, private web browser where you choose the engine, site by site.</b><br>
  Chromium for the sites that need it, Servo or Ladybird where you prefer them, and no trackers in any.
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence: GPL-3.0" src="https://img.shields.io/badge/licence-GPL--3.0-555?style=for-the-badge"></a>
  <img alt="Linux, Wayland" src="https://img.shields.io/badge/Linux-Wayland-c94f1c?style=for-the-badge">
  <img alt="Early software" src="https://img.shields.io/badge/status-early-ff9a3c?style=for-the-badge">
  <br>
  <sub>Linux with a Wayland desktop (tried on KDE Plasma and sway) · free software, GPL v3</sub>
</p>

<p align="center">
  <img src="docs/images/hero.png" alt="The Browser's start page, its tabs opening at the side, the engine menu and the filter lists" width="100%">
</p>

Most browsers pick an engine for you and keep it. The Browser lets you pick, and remembers it per site:
Chromium where a site only works there, Servo or Ladybird (experimental) where you would rather not use
Google's engine at all. Either way, ads and trackers are blocked before they load, and nothing about you leaves your computer
unless a page you opened asks for it.

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>Your engine, per site</h3>
      Chromium, Ladybird or Servo, switched from the address bar. Choose once for a site and it opens there every time.
    </td>
    <td width="33%" valign="top">
      <h3>Private by default</h3>
      Ads and trackers blocked with uBlock Origin's lists, other sites' cookies refused, HTTPS only, and a fingerprint that changes from site to site.
    </td>
    <td width="33%" valign="top">
      <h3>Made to feel instant</h3>
      Pages are handed straight to your desktop, without a copy in between, and your typing goes straight to the page.
    </td>
  </tr>
</table>

> [!IMPORTANT]
> **The Browser is early software, for Linux with a Wayland desktop only.** Windows and macOS versions are
> planned.

> [!NOTE]
> **Made with a lot of help from an AI.** One human decided what it should do, tried every version and said
> "no, again" a lot; an AI wrote most of the code. If the words "AI slop" are already forming in your head,
> this is not your browser, and that's fine: Firefox is lovely. If you would rather judge it by whether it
> works, the tests are in [`testing/kit`](testing/kit), all 178 of them.

## What makes it different

- **Two engines in one browser.** Every tab can use another engine, and a site you have chosen an engine for
  opens there on its own. Your bookmarks, history, passwords and settings are the same for both.
- **Blocking that does not slow you down.** The blocker is Brave's, the lists are uBlock Origin's and the ones
  you pick (cookie notices, YouTube Shorts, newsletters, ads in 33 languages). In Chromium tabs it also takes
  YouTube's ads out before the player sees them.
- **A fingerprint of its own for every site.** Sites tell computers apart by their graphics, sound and fonts.
  Here each site gets slightly different values, new ones each time the browser starts, so two sites cannot
  match you up. A site that misbehaves can be let off with one switch.
- **It does not talk behind your back.** Chromium's own calls home (to Google, for field hints, its time
  server, spelling dictionaries and more) are switched off, and the tests check that the browser makes no requests
  of its own.
- **Your passwords stay on your computer.** Encrypted, with the key in your desktop's keyring, never in
  anybody's cloud.

## Features

**Browsing**
- Tabs on top, or at the side, slim until you point at them
- Several windows; move a tab to its own window, and back
- Bookmarks with folders and a bookmarks bar
- Suggestions from your history and bookmarks as you type
- Import bookmarks, history and passwords from Brave, Chrome, Chromium, Vivaldi and Edge
- Chrome extensions from the Chrome Web Store (in Chromium tabs)
- Downloads, find in page, zoom per site, print, save, developer tools
- Asks before a tab with unsaved changes closes
- Drag files onto pages, and pictures, links and text out of them; copy pictures; middle-click paste

**Privacy**
- Ads, trackers and the empty boxes they leave behind, blocked
- Filter lists to choose from, and rules of your own
- Cookies of other sites refused; HTTPS only, with a question before an unencrypted site opens
- Protection from fingerprinting, per site
- Private tabs, and everything cleared on exit if you like

**Look**
- Light and dark, following your desktop
- A start page with a new mountain view every day, drawn by the browser itself: nothing is downloaded
- True glass: the browser's frame turns to frosted glass over your desktop, where the desktop supports it
- Small animations, which you can switch off

## Install

```sh
curl -fsSL https://trycoffee.github.io/the-browser/install.sh | sh
```

For x86_64 Linux with a Wayland desktop (KDE Plasma, GNOME, sway and the like). On Arch, Debian 13, Ubuntu 26.04,
Fedora and what is made from them it adds the browser's signed package source, so new versions come with your
system's updates. Anywhere else it installs the AppImage for you alone. `| sh -s -- --remove` takes it all away
again, and [the script](website/install.sh) is short enough to read first.

<details>
<summary><b>By hand</b>: packages and the AppImage</summary>

<br>

Every [release](https://github.com/TryCoffee/the-browser/releases/latest) carries them. All hold the same build:
the browser, its own Chromium engine, Servo and Ladybird. `SHA256SUMS` is signed with
[this key](website/the-browser.asc) (`367E 3BD1 81C4 C10E 70FE 0392 DF73 2EEA F8FE 6122`), as are the packages.

| Distribution | Package | Install |
|---|---|---|
| Arch Linux, CachyOS | `the-browser-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U the-browser-*.pkg.tar.zst` |
| Debian 13, Ubuntu 26.04 | `the-browser_VERSION_amd64.deb` | `sudo apt install ./the-browser_*_amd64.deb` |
| Fedora 44 and 45 | `the-browser-VERSION-1.x86_64.rpm` | `sudo dnf install ./the-browser-*.x86_64.rpm` |
| Others with glibc 2.39 or newer | `The_Browser-VERSION-x86_64.AppImage` | make it executable and start it |

The AppImage uses the libraries of your desktop (GTK's, NSS, GStreamer) and FUSE 3 to mount itself. Chromium's
sandbox needs user namespaces, which Ubuntu 24.04 and newer forbid to programs without an AppArmor profile: there
the AppImage starts only with the profile that `install.sh` adds.

Video and sound in Servo tabs need GStreamer's base and good plugins, which most desktops have already.

</details>

## Build it yourself

You need Rust, the usual build tools and a Wayland desktop. The Browser runs on your system's Chromium
Embedded Framework (Arch's `cef` package) or, better, on its own build of it, which is faster and protects
you from fingerprinting. That build takes a few hours and about 130 GB of disk.

```sh
./setup-cef.sh            # use the system's CEF (or ./setup-cef.sh DIR for our own build)
./build.sh                # the browser and its Servo engine
./target/release/browser
```

Everything else, from our own Chromium build to how the tests run in an invisible desktop, is in
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## What's next

- Windows and macOS versions
- Updates for the Chromium engine
- Syncing between your computers
- Ladybird tabs: HTTPS only, cookie blocking and extensions

## License

The Browser is free software under the [GNU General Public License, version 3](LICENSE)
(GPL-3.0-only). Two files change other projects, and stay under those projects' licenses as well:

- `engines/cef/fingerprint.patch` changes Chromium and CEF: BSD-3-Clause, as they are.
- `engines/servo/servo.patch` changes crates of Servo: MPL-2.0, as Servo is.

Not part of this repository: what the browser downloads while it runs (uBlock Origin's scripts and
lists, GPL-3.0; the other filter lists have their own licenses). Rust crates it uses keep their own
licenses; all of them may be combined with the GPL (Brave's `adblock` and Servo are MPL-2.0).
