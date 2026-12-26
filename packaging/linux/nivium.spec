# Nivium, from the files build-in-container.sh laid out (see package.sh: rpmbuild -bb with version_,
# tree, licenses and files_list defined). Nothing is compiled here.
Name:           nivium
Version:        %{version_}
Release:        1
Summary:        A fast, private web browser where you choose the engine, site by site
License:        GPL-3.0-only AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND LGPL-3.0-only
URL:            https://nivium.org
ExclusiveArch:  x86_64
# Its name until 0.1.2.
Obsoletes:      the-browser < 0.1.3
Provides:       the-browser = %{version}-%{release}
Recommends:     gstreamer1-plugins-base gstreamer1-plugins-good xdg-utils libavcodec-free

# The programs come stripped, their debug data is a separate archive.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
# Libraries of our own, next to the browser: neither offered to others nor asked of the system.
%global __provides_exclude_from ^/usr/lib/nivium/.*$
%global __requires_exclude %{bundled}
# Gecko's libraries have names that Chromium's engine wants from the system: what Gecko needs is counted apart.
%global __requires_exclude_from ^/usr/lib/nivium/gecko/.*$
Requires:       %{gecko_needs}

%description
Chromium for the sites that need it, Ladybird, Gecko or Servo where you prefer them, chosen per site;
ads and trackers blocked before they load. For Linux with a Wayland desktop.

%install
cp -a %{tree}/. %{buildroot}/
install -Dm644 -t %{buildroot}/usr/share/licenses/nivium %{licenses}/*

%files -f %{files_list}
