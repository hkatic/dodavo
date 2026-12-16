#!/bin/bash
# Writes and verifies target/linux/update-linux.json, the signed update
# manifest of the Linux version, from the archive that linux/release.sh
# made, release-notes/<version>/<lang>.txt and the secret key in
# $DODAVO_UPDATE_KEY_FILE or --key. With --publish, adds it and the archive
# to the GitHub release v<version>, which is a draft by then
# (installer/publish.ps1 makes it) or is made as one here.
#
#   linux/publish.sh [--key <file>] [--publish]
#
# Installed copies look for the manifests of the latest published release,
# each system for its own: a release without one of them breaks that
# system's check. So a release goes public only when it has all of them,
# and one for one system only still carries the others' manifests, of the
# versions those systems are on.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
key="${DODAVO_UPDATE_KEY_FILE:-}"
publish=0
while [ $# -gt 0 ]; do
    case "$1" in
    --key) key="$2"; shift 2 ;;
    --publish) publish=1; shift ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done
[ -n "$key" ] || { echo "give the secret key: --key or \$DODAVO_UPDATE_KEY_FILE" >&2; exit 2; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
archive="target/linux/Dodavo-$version-linux.tar.gz"
sha="$archive.sha256"
manifest="target/linux/update-linux.json"
[ -f "$archive" ] || { echo "$archive is missing: run linux/release.sh" >&2; exit 1; }

cargo build --release --features release-tool --bin dodavo-release
tool=target/release/dodavo-release
"$tool" manifest --platform linux --installer "$archive" --key "$key" \
    --notes "release-notes/$version" --out "$manifest"
"$tool" verify --platform linux --manifest "$manifest" --installer "$archive"

[ "$publish" = 1 ] || exit 0
tag="v$version"
if ! gh release view "$tag" >/dev/null 2>&1; then
    gh release create "$tag" --draft --title "Dodavo $version" \
        --notes-file "release-notes/$version/en.txt"
fi
gh release upload "$tag" "$archive" "$sha" "$manifest" --clobber
state=$(gh release view "$tag" --json isDraft --jq .isDraft)
echo "Added to $tag (draft: $state). It goes public with: gh release edit $tag --draft=false"
echo "Check first that it has update.json and update-macos.json as well."
