# Installing by hand

The [one command](../README.md#install) does all of this for you.

Every [release](https://github.com/TryCoffee/the-browser/releases/latest) has these packages. All hold the same
build: the browser, its own Chromium engine, Servo and Ladybird. `SHA256SUMS` is signed with
[this key](../website/the-browser.asc) (`367E 3BD1 81C4 C10E 70FE 0392 DF73 2EEA F8FE 6122`), as are the packages.

| Distribution | Package | Install |
|---|---|---|
| Arch Linux, CachyOS | `the-browser-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U the-browser-*.pkg.tar.zst` |
| Debian 13, Ubuntu 26.04 | `the-browser_VERSION_amd64.deb` | `sudo apt install ./the-browser_*_amd64.deb` |
| Fedora 44 and 45 | `the-browser-VERSION-1.x86_64.rpm` | `sudo dnf install ./the-browser-*.x86_64.rpm` |
| Others with glibc 2.39 or newer | `The_Browser-VERSION-x86_64.AppImage` | make it executable and start it |

The AppImage uses the libraries of your desktop (GTK's, NSS, GStreamer) and FUSE 3 to mount itself. Chromium's
sandbox needs user namespaces, which Ubuntu 24.04 and newer forbid to programs without an AppArmor profile: there
the AppImage starts only with the profile that `install.sh` adds.

The browser tells you when there is a new version. The AppImage then updates itself when you press Update; for a package it
shows the command to run.

Video and sound in Servo tabs need GStreamer's base and good plugins, which most desktops have already.
