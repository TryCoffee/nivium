<p align="center">
  <img src="docs/images/icon.svg" width="128" height="128" alt="Nivium's icon">
</p>

<h1 align="center">Nivium</h1>

<p align="center">
  <b>A fast, private web browser where you choose the engine, site by site.</b>
</p>

<p align="center">
  <a href="https://github.com/TryCoffee/nivium/releases/latest"><img src="https://img.shields.io/github/v/release/TryCoffee/nivium?label=release&amp;labelColor=0c2a2e&amp;color=256a66" alt="Latest release"></a>
  <a href="https://github.com/TryCoffee/nivium/releases"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fnivium.org%2Fdownloads.json" alt="Downloads"></a>
  <a href="#install"><img src="https://img.shields.io/badge/runs_on-Linux_%7C_macOS_%7C_Windows-256a66?labelColor=0c2a2e" alt="Runs on Linux, macOS and Windows"></a>
  <a href="docs/DEVELOPMENT.md"><img src="https://img.shields.io/badge/engines-Chromium_%7C_Gecko_%7C_Ladybird-256a66?labelColor=0c2a2e" alt="Engines: Chromium, Gecko and Ladybird"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-256a66?labelColor=0c2a2e" alt="License: GPL-3.0-only"></a>
</p>

<p align="center">
  <a href="https://nivium.org/"><b>Website</b></a> ·
  <a href="https://github.com/TryCoffee/nivium/releases/latest">Download</a> ·
  <a href="docs/DEVELOPMENT.md">How it works</a>
</p>

<p align="center">
  <img src="docs/images/hero.png" alt="Nivium's start page, its tabs opening at the side, the engine menu and the filter lists" width="100%">
</p>

- **Your engine, per site.** Chromium, Gecko or Ladybird, switched from the address bar. Nivium remembers
  your choice.
- **Private by default.** Ads and trackers are blocked with uBlock Origin's lists, pop-up ads are closed, and harmful
  sites get a warning before they open. Nothing calls Google behind your back. Other sites' cookies are refused and
  pages load over HTTPS only (not in Ladybird tabs yet).
- **Anything else in your way? Click it, and it stays hidden.** Banners, sidebars, sign-up boxes: gone from that site for
  good, or until you want them back.
- **A different fingerprint for every site,** in tabs of all three engines, so sites cannot match you up by your computer.
- **Made to feel instant.** Pages go straight to your desktop, without a copy in between.
- **Easy on memory.** Tabs you have not looked at for half an hour go to sleep and wake where you left them. On
  Linux, if Gecko is your engine, Chromium does not even start until a site needs it.
- **If an engine hangs, the others go on.** Nivium says so and offers to restart just that one (Chromium: on Linux
  only).
- **Sync over a server of your own.** Bookmarks, history, settings and open tabs on all your computers, encrypted,
  without an account. [Run one](docs/SYNC.md) in a few minutes.
- **Extensions from both stores.** Chrome's in Chromium tabs, Firefox's in Gecko tabs, the full uBlock Origin among them.
- **What you expect from a browser.** Passwords, bookmarks, tabs on top or at the side, and import from Brave, Chrome,
  Chromium, Vivaldi and Edge.

## Install

**Linux**

```sh
curl -fsSL https://nivium.org/install.sh | sh
```

For x86_64 Linux with a Wayland desktop. It adds a signed package source on Arch, Debian 13, Ubuntu 26.04 and Fedora,
and installs the AppImage anywhere else. To remove it, end the command with `| sh -s -- --remove`. Rather by hand? See
[docs/INSTALL.md](docs/INSTALL.md).

**macOS** (experimental; macOS 14 or newer, Apple's chips): the `.dmg` of the
[latest release](https://github.com/TryCoffee/nivium/releases/latest). Apple has not checked it, so the first start
takes [one more step](docs/INSTALL.md#macos).

**Windows** (experimental; Windows 10 or 11, 64-bit): the `-setup.exe` of the
[latest release](https://github.com/TryCoffee/nivium/releases/latest). It is not signed, so Windows
[warns before it runs](docs/INSTALL.md#windows). Chromium and Gecko, no Ladybird.

> [!IMPORTANT]
> **This is early software.** Gecko (the engine of Firefox) and Ladybird are experimental, as are the
> macOS and Windows versions.

> [!NOTE]
> **Made with a lot of help from an AI.** One human decided what it should do and said "no, again" a lot; an AI wrote
> most of the code. If the words "AI slop" are already forming in your head, this is not your browser, and that's
> fine: Firefox is lovely.

## Build it yourself

You need Rust, the usual build tools and the Chromium Embedded Framework (Arch's `cef` package, or
[our own build of it](docs/DEVELOPMENT.md)).

```sh
./setup-cef.sh && ./build.sh
./target/release/browser
```

## License

[GPL-3.0-only](LICENSE). The patches in `engines/cef` also stay under the license of what they change, Chromium and CEF
(BSD-3-Clause), and `engines/gecko/app/content/ext` under that of the code it follows, Mozilla's (MPL-2.0). Filter lists and uBlock Origin's scripts are not part of this repository; the
browser downloads them. Gecko comes as Mozilla has built it (MPL-2.0); Nivium is not made or endorsed by Mozilla.
