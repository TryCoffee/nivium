#!/bin/bash
# Signs a release's packages, publishes it, and points the package sources for Arch, Fedora and Debian at it:
#   packaging/repository/publish.sh v0.1.1
# after the packages workflow has attached them to the (draft) release. Needs gh, repo-add, rpmsign, docker (for
# createrepo_c) and the signing key, which stays on this computer and never goes to GitHub's.
# TRY=DIR changes nothing on GitHub: DIR gets what .../releases/download would have, to test the sources with.
#
# There is no server: all three sources are files of the release tagged `repodata`, whose address works for each.
#   Arch    Server  = .../releases/download/repodata    its index and the package itself, side by side
#   Fedora  baseurl = .../releases/download             reads repodata/repomd.xml, the packages from v0.1.1/
#   Debian  URIs    = .../releases/download, suite repodata/     the same
# Signed: Arch, each package and the index; Fedora, each package and the index; Debian, the index, which has the
# packages' checksums. SHA256SUMS is signed too, for the AppImage (website/install.sh checks it).
set -euo pipefail
tag=${1:?usage: publish.sh vVERSION}; v=${tag#v}
repo=TryCoffee/nivium
key=367E3BD181C4C10E70FE0392DF732EEAF8FE6122   # also in website/install.sh
base=https://github.com/$repo/releases/download
work=$(mktemp -d "${TMPDIR:-/var/tmp}/nivium-repository.XXXXXX"); trap 'rm -rf "$work"' EXIT
mkdir "$work"/{release,index}; cd "$work/release"
sign() { gpg --batch --yes --local-user "$key" "$@"; }

echo "== $tag: signing"
gh release download "$tag" --repo "$repo" --pattern '*.pkg.tar.zst' --pattern '*.rpm' --pattern '*.deb' --pattern SHA256SUMS
sha256sum --quiet -c --ignore-missing SHA256SUMS
rpm=nivium-$v-1.x86_64.rpm; deb=nivium_${v}_amd64.deb; former=the-browser_${v}_all.deb; pkg=nivium-$v-1-x86_64.pkg.tar.zst
ls "$rpm" "$deb" "$former" "$pkg" > /dev/null
if ! rpm -qp --qf '%{RSAHEADER:pgpsig}%{SIGPGP:pgpsig}\n' "$rpm" 2>/dev/null | grep -qi "${key: -16}"; then
    rpmsign --define "_gpg_name $key" --addsign "$rpm" > /dev/null
    # The signature is inside the package: another file, another checksum.
    sed -i "s/^[0-9a-f]*  $rpm\$/$(sha256sum "$rpm")/" SHA256SUMS
    sha256sum --quiet -c --ignore-missing SHA256SUMS
    [ -n "${TRY:-}" ] || gh release upload "$tag" --repo "$repo" --clobber "$rpm" SHA256SUMS
fi
# SHA-512: the browser takes no other (ui/src/updating.rs).
sign --digest-algo SHA512 --armor --detach-sign --output SHA256SUMS.asc SHA256SUMS
[ -n "${TRY:-}" ] || gh release upload "$tag" --repo "$repo" --clobber SHA256SUMS.asc
if [ -z "${TRY:-}" ] && [ "$(gh release view "$tag" --repo "$repo" --json isDraft --jq .isDraft)" = true ]; then
    gh release edit "$tag" --repo "$repo" --draft=false > /dev/null; echo "   published"
fi

echo "== Arch"
i=$work/index
cp "$pkg" "$i/"; sign --detach-sign --output "$i/$pkg.sig" "$pkg"
(cd "$i" && repo-add --quiet --sign --key "$key" nivium.db.tar.gz "$pkg")
for f in db files; do
    rm -f "$i/nivium.$f" "$i/nivium.$f.sig"
    mv "$i/nivium.$f.tar.gz" "$i/nivium.$f"; mv "$i/nivium.$f.tar.gz.sig" "$i/nivium.$f.sig"
    # The same under the source's name until 0.1.2, for those who have it from then.
    cp "$i/nivium.$f" "$i/the-browser.$f"; cp "$i/nivium.$f.sig" "$i/the-browser.$f.sig"
done

echo "== Fedora"
# An index of nothing but this version: older ones stay on their release's page.
mkdir "$work/rpm"; ln "$rpm" "$work/rpm/"
docker run --rm --network host -v "$work/rpm:/r" fedora:45 sh -c "dnf -q -y install createrepo_c > /dev/null 2>&1 \
    && createrepo_c --quiet --no-database --location-prefix '$tag/' /r && chown -R $(id -u):$(id -g) /r/repodata"
cp "$work"/rpm/repodata/* "$i/"
sign --armor --detach-sign --output "$i/repomd.xml.asc" "$i/repomd.xml"

echo "== Debian"
# The second is the empty one with the old name, which brings the first.
for d in "$deb" "$former"; do
    ar p "$d" control.tar.zst | zstd -dc | tar -xO ./control | sed '/^$/d'
    echo "Filename: $tag/$d"; echo "Size: $(stat -c %s "$d")"; echo "SHA256: $(sha256sum "$d" | cut -d' ' -f1)"; echo
done > "$i/Packages"
gzip -9nk "$i/Packages"
# Origin and Label stay what they were before 0.1.3, and no Codename comes: apt refuses a source that changes them, and
# with it the whole `apt update`. Suite is the folder's name, else apt warns at every update.
{ printf 'Origin: The Browser\nLabel: The Browser\nSuite: repodata/\nArchitectures: amd64\nDate: %s\nSHA256:\n' "$(LC_ALL=C date -Ru)"
  for f in Packages Packages.gz; do echo " $(sha256sum "$i/$f" | cut -d' ' -f1) $(stat -c %s "$i/$f") $f"; done; } > "$work/Release"
sign --clearsign --output "$i/InRelease" "$work/Release"

if [ -n "${TRY:-}" ]; then
    mkdir -p "$TRY/repodata" "$TRY/$tag"; cp "$i"/* "$TRY/repodata/"; cp "$work"/release/* "$TRY/$tag/"
    echo "== nothing published; $TRY has it all"; exit
fi

echo "== uploading the indexes"
gh release view repodata --repo "$repo" > /dev/null 2>&1 || gh release create repodata --repo "$repo" --prerelease --latest=false \
    --title "Package sources" --notes "What pacman, dnf and apt read to install and update Nivium. Nothing here is for downloading by hand: see https://nivium.org/ or the latest release."
id=$(gh api "repos/$repo/releases/tags/repodata" --jq .id)
# Again when GitHub stumbles: stopping between an old index and its new one leaves that package source broken.
again() { local n out; for n in 1 2 3 4 5; do out=$("$@") && { [ -z "$out" ] || printf '%s\n' "$out"; return 0; }; sleep $((n * ${PAUSE:-2})); done; return 1; }
assets() { again gh api --paginate "repos/$repo/releases/$id/assets?per_page=100" --jq '.[] | "\(.id) \(.name)"'; }
gone() { gh api -X DELETE "repos/$repo/releases/assets/$1" || { local left; left=$(assets) && ! grep -q "^$1 " <<< "$left"; }; }
# A failed run's leftovers, then all of it under other names, then each in the place of the old one: an update that
# runs meanwhile finds the old index or the new one, but for a moment.
assets | awk '$2 ~ /^new-/{print $1}' | while read -r a; do again gone "$a"; done
mkdir "$work/up"; for f in "$i"/*; do ln "$f" "$work/up/new-$(basename "$f")"; done
again gh release upload repodata --repo "$repo" --clobber "$work"/up/new-*
old=$(assets | awk '$2 !~ /^new-/')
# The packages and what the indexes name first, the indexes themselves last.
for f in $(cd "$i" && ls | grep -vE '^(repomd\.xml|InRelease|(nivium|the-browser)\.db)'; cd "$i" && ls | grep -E '^(repomd\.xml|InRelease|(nivium|the-browser)\.db)'); do
    was=$(awk -v f="$f" '$2 == f{print $1}' <<< "$old"); new=$(assets | awk -v f="new-$f" '$2 == f{print $1}')
    [ -z "$was" ] || again gone "$was"
    again gh api -X PATCH "repos/$repo/releases/assets/$new" -f name="$f" > /dev/null
done
# What only the old indexes named.
assets | while read -r a name; do [ -e "$i/$name" ] || again gone "$a"; done

echo "== as the world sees it"
for f in repomd.xml repomd.xml.asc InRelease nivium.db nivium.db.sig "$pkg.sig"; do
    curl -fsSL "$base/repodata/$f" | cmp - "$i/$f" && echo "   $f"
done
for f in "$tag/$rpm" "$tag/$deb" "$tag/$former" "repodata/$pkg" "$tag/SHA256SUMS.asc"; do
    curl -fsSLI -o /dev/null -w "   $f %{http_code}\n" "$base/$f"
done
gh workflow run website.yml --repo "$repo" && echo "   the website gets the version"
