# Installing by hand

## Linux

The [one command](../README.md#install) does all of this for you.

Every [release](https://github.com/TryCoffee/nivium/releases/latest) has these packages. All hold the same
build: the browser, its own Chromium engine, Gecko and Ladybird. `SHA256SUMS` is signed with
[this key](../website/nivium.asc) (`367E 3BD1 81C4 C10E 70FE 0392 DF73 2EEA F8FE 6122`), as are the packages.

| Distribution | Package | Install |
|---|---|---|
| Arch Linux, CachyOS | `nivium-VERSION-1-x86_64.pkg.tar.zst` | `sudo pacman -U nivium-*.pkg.tar.zst` |
| Debian 13, Ubuntu 26.04 | `nivium_VERSION_amd64.deb` | `sudo apt install ./nivium_*_amd64.deb` |
| Fedora 44 and 45 | `nivium-VERSION-1.x86_64.rpm` | `sudo dnf install ./nivium-*.x86_64.rpm` |
| Others with glibc 2.39 or newer | `Nivium-VERSION-x86_64.AppImage` | make it executable and start it |

The AppImage uses the libraries of your desktop (GTK's, NSS) and FUSE 3 to mount itself. Chromium's
sandbox needs user namespaces, which Ubuntu 24.04 and newer forbid to programs without an AppArmor profile: there
the AppImage starts only with the profile that `install.sh` adds.

The browser tells you when there is a new version. The AppImage then updates itself when you press Update; for a package it
shows the command to run.

H.264 video (YouTube has others, too) in Gecko tabs needs the system's FFmpeg libraries.

## macOS

For Macs with Apple's chips (M1 and newer) and macOS 14 or newer. Experimental: it is newer than the Linux version and
has been tried on few computers.

1. Open `Nivium-VERSION-macos-arm64.dmg` from the [latest release](https://github.com/TryCoffee/nivium/releases/latest)
   and drag Nivium to Applications.
2. Start it. macOS says that it could not check the app, as it is not signed with a developer account of Apple's. Close
   that message.
3. Open System Settings > Privacy & Security, scroll down to Security, and press **Open Anyway** next to Nivium. This is
   needed once for each version.

The browser tells you when there is a new version; replace the app in Applications with it. Your tabs, bookmarks and
settings stay: they are in `~/Library/Application Support`. When you save the first password, macOS asks whether Nivium
may use its key in the Keychain.

## Windows

For 64-bit Windows 11 and 10 (version 1809 and newer). Experimental: it is the newest version, and has been tried on
Windows 11 only.

1. Download `nivium-VERSION-windows-x86_64-setup.exe` from the
   [latest release](https://github.com/TryCoffee/nivium/releases/latest). Your browser may say that the file is not
   commonly downloaded: keep it.
2. Start it. Windows says that it protected your PC, as the installer is not signed. Press **More info**, then
   **Run anyway**. If Smart App Control is on, there is no such button: Windows then runs no program it does not know.
   You may also be asked whether to run a program from an unknown publisher: press **Run**.
3. It installs for you alone and needs no administrator. To remove it: Settings > Apps > Installed apps.

`SHA256SUMS` in the release has the checksum: `certutil -hashfile nivium-VERSION-windows-x86_64-setup.exe SHA256`.

The browser tells you when there is a new version; its installer updates the one you have. Your tabs, bookmarks and
settings stay: they are in `%LOCALAPPDATA%\Nivium`, also after you remove the program. Saved passwords are locked with
your Windows account.

Rather not install it? Unpack `nivium-VERSION-windows-x86_64.zip` anywhere and start `Nivium.exe`.

There is no Ladybird on Windows. Protected video and music, as on Netflix, need a Gecko tab; Nivium offers to switch.
