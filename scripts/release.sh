#!/bin/bash
# Releases the version in Cargo.toml: tests it, builds it, and puts it on GitHub with its part of the
# changelog. Every Letters that's running finds it within a few hours.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=shaferllc/letters
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -z "$(git status --porcelain)" ] || { echo "Commit first."; exit 1; }
[ "$(gh repo view "$repo" --json visibility -q .visibility)" = PRIVATE ] || { echo "$repo isn't private."; exit 1; }
gh release view "v$version" -R "$repo" >/dev/null 2>&1 && { echo "v$version is already out."; exit 1; }
notes=$(awk -v v="$version" '/^## /{on=($2==v); next} on' CHANGELOG.md | sed 's/ \[Try It\]([^)]*)$//')
[ -n "${notes//[[:space:]]/}" ] || { echo "CHANGELOG.md says nothing about $version."; exit 1; }

cargo test --release --locked --lib
scripts/mac-app.sh
signed=$(codesign -dvv dist/Letters.app 2>&1)
[[ $signed == *"Authority=Apple Development"* ]] || { echo "It isn't signed, so no Letters would take it."; exit 1; }
[ -f dist/Letters.app/Contents/Resources/google-client.json ] || { echo "google-client.json is missing, so no one could sign in to Google."; exit 1; }
zip="dist/Letters-$version.zip"
rm -f "$zip"
ditto -c -k --keepParent dist/Letters.app "$zip"
git push -q "https://github.com/$repo.git" HEAD:main
gh release create "v$version" "$zip" -R "$repo" --target "$(git rev-parse HEAD)" --title "Letters $version" --notes "$notes"
rm -f "$zip"
echo "Released $version"
