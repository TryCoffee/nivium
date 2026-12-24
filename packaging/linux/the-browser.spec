# The Browser, from the files build-in-container.sh laid out (see package.sh: rpmbuild -bb with version_,
# tree, licenses and files_list defined). Nothing is compiled here.
Name:           the-browser
Version:        %{version_}
Release:        1
Summary:        A fast, private web browser where you choose the engine, site by site
License:        GPL-3.0-only AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND LGPL-3.0-only
URL:            https://github.com/TryCoffee/the-browser
ExclusiveArch:  x86_64
Recommends:     gstreamer1-plugins-base gstreamer1-plugins-good xdg-utils

# The programs come stripped, their debug data is a separate archive.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
# Libraries of our own, next to the browser: neither offered to others nor asked of the system.
%global __provides_exclude_from ^/usr/lib/the-browser/.*$
%global __requires_exclude %{bundled}

%description
Chromium for the sites that need it, Servo or Ladybird where you prefer them, chosen per site;
ads and trackers blocked before they load. For Linux with a Wayland desktop.

%install
cp -a %{tree}/. %{buildroot}/
install -Dm644 -t %{buildroot}/usr/share/licenses/the-browser %{licenses}/*

%files -f %{files_list}
