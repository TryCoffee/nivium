<p align="center">
  <img src="docs/images/icon.svg" width="128" height="128" alt="The Browser's icon">
</p>

<h1 align="center">The Browser</h1>

<p align="center">
  <b>A fast, private web browser where you choose the engine, site by site.</b>
</p>

<p align="center">
  <a href="https://trycoffee.github.io/the-browser/"><b>Website</b></a> ·
  <a href="https://github.com/TryCoffee/the-browser/releases/latest">Download</a> ·
  <a href="docs/DEVELOPMENT.md">How it works</a>
</p>

<p align="center">
  <img src="docs/images/hero.png" alt="The Browser's start page, its tabs opening at the side, the engine menu and the filter lists" width="100%">
</p>

- **Your engine, per site.** Chromium, Ladybird or Servo, switched from the address bar. The Browser remembers
  your choice.
- **Private by default.** Ads and trackers are blocked with uBlock Origin's lists, and nothing calls Google behind
  your back. Other sites' cookies are refused and pages load over HTTPS only (not in Ladybird tabs yet).
- **A different fingerprint for every site,** in Chromium tabs, so sites cannot match you up by your computer.
- **Made to feel instant.** Pages go straight to your desktop, without a copy in between.
- **What you expect from a browser.** Chrome extensions (in Chromium tabs), passwords, bookmarks, tabs on top or
  at the side, and import from Brave, Chrome, Chromium, Vivaldi and Edge.

## Install

```sh
curl -fsSL https://trycoffee.github.io/the-browser/install.sh | sh
```

For x86_64 Linux with a Wayland desktop. It adds a signed package source on Arch, Debian 13, Ubuntu 26.04 and Fedora,
and installs the AppImage anywhere else. To remove it, end the command with `| sh -s -- --remove`. Rather by hand? See
[docs/INSTALL.md](docs/INSTALL.md).

> [!IMPORTANT]
> **This is early software.** Ladybird and Servo are experimental, and Windows and macOS versions are still to come.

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

[GPL-3.0-only](LICENSE). The patches in `engines/` also stay under the licenses of what they change: Chromium and CEF
(BSD-3-Clause) and Servo (MPL-2.0). Filter lists and uBlock Origin's scripts are not part of this repository; the
browser downloads them.
