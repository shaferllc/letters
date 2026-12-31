#!/bin/bash
# Releases the version in Cargo.toml: tests it, builds it, and puts it on GitHub with its part of the
# changelog. Every Letters that's running finds it within a few hours, unless LETTERS_DRAFT=1 holds it back.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=shaferllc/letters
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -z "$(git status --porcelain)" ] || { echo "Commit first."; exit 1; }
gh release view "v$version" -R "$repo" >/dev/null 2>&1 && { echo "v$version is already out."; exit 1; }
notes=$(awk -v v="$version" '/^## /{on=($2==v); next} on' CHANGELOG.md | sed 's/ \[Try It\]([^)]*)$//')
[ -n "${notes//[[:space:]]/}" ] || { echo "CHANGELOG.md says nothing about $version."; exit 1; }

cargo test --release --locked --lib
# What it may cost: time for each key, work at rest, and memory, with 50,000 messages.
big=$(mktemp -d)
# Every screen can be named by VoiceOver and reached from the keyboard.
cargo test --release --locked --lib tests::nothing_stumbles_voiceover_or_the_keyboard -- --ignored --exact
LETTERS_BIG="$big" cargo test --release --locked --lib tests::limits -- --ignored --nocapture --exact
rm -rf "$big"
scripts/mac-app.sh
signed=$(codesign -dvv dist/Letters.app 2>&1)
[[ $signed == *"TeamIdentifier=4BM8GL6K74"* ]] || { echo "It isn't signed, so no Letters would take it."; exit 1; }
size=$(stat -f %z dist/Letters.app/Contents/MacOS/Letters)
[ "$size" -lt 32000000 ] || { echo "The app has grown to $((size / 1000000)) MB. Find out why, or raise the limit here."; exit 1; }
[ -f dist/Letters.app/Contents/Resources/google-client.json ] || { echo "google-client.json is missing, so no one could sign in to Google."; exit 1; }
zip="dist/Letters-$version.zip"
rm -f "$zip"
if [ "${LETTERS_SIGN:-}" = developer-id ]; then
  # Apple looks it over, and what it says is stapled on, so macOS opens it anywhere. The password is kept
  # in the Keychain by: xcrun notarytool store-credentials letters
  ditto -c -k --keepParent dist/Letters.app "$zip"
  # It ends well even when Apple says no, but then the stapling below fails and nothing goes out.
  xcrun notarytool submit "$zip" --keychain-profile letters --wait
  xcrun stapler staple dist/Letters.app
  spctl --assess --type execute dist/Letters.app
  rm -f "$zip"
fi
ditto -c -k --keepParent dist/Letters.app "$zip"
git push -q "https://github.com/$repo.git" HEAD:main
gh release create "v$version" "$zip" -R "$repo" --target "$(git rev-parse HEAD)" --title "Letters $version" --notes "$notes" ${LETTERS_DRAFT:+--draft}
rm -f "$zip"
echo "Released $version${LETTERS_DRAFT:+ as a draft}"
