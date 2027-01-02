#!/bin/bash
# Builds dist/Letters.app on a Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
# Runs of instructions found in several places are kept once. It takes a tenth off the app.
RUSTFLAGS="${RUSTFLAGS:-} -C llvm-args=-enable-machine-outliner=always" cargo build --profile ship --no-default-features --locked
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=$(cargo metadata --format-version 1 --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')

app=dist/Letters.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/ship/letters" "$app/Contents/MacOS/Letters"
swiftc -Osize -swift-version 5 helper/LettersWeb.swift -o "$app/Contents/MacOS/LettersWeb"

# What macOS hands links and Spotlight results to.
link="$app/Contents/Library/LettersLink.app"
mkdir -p "$link/Contents/MacOS" "$link/Contents/Resources"
swiftc -Osize -swift-version 5 helper/LettersLink.swift -o "$link/Contents/MacOS/LettersLink"
cat > "$link/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Letters</string>
  <key>CFBundleDisplayName</key><string>Letters</string>
  <key>CFBundleIdentifier</key><string>app.letters.link</string>
  <key>CFBundleExecutable</key><string>LettersLink</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSUserActivityTypes</key><array><string>com.apple.corespotlightitem</string></array>
  <key>CFBundleURLTypes</key>
  <array>
    <dict><key>CFBundleURLName</key><string>Letters</string><key>CFBundleTypeRole</key><string>Viewer</string><key>CFBundleURLSchemes</key><array><string>letters</string><string>mailto</string></array></dict>
  </array>
</dict>
</plist>
PLIST

# How Google knows Letters. It ships in the app, and stays out of the repository.
if [ -f google-client.json ]; then cp google-client.json "$app/Contents/Resources/"; else echo "No google-client.json, so people will be asked for their own."; fi

set=$(mktemp -d)/icon.iconset
mkdir "$set"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$set/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png --out "$set/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$app/Contents/Resources/icon.icns"
# That one is only ever seen small, in a list of apps.
rm "$set"/icon_256x256@2x.png "$set"/icon_512x512*.png
iconutil -c icns "$set" -o "$link/Contents/Resources/icon.icns"
strip -x "$app/Contents/MacOS/LettersWeb" "$link/Contents/MacOS/LettersLink"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Letters</string>
  <key>CFBundleIdentifier</key><string>app.letters</string>
  <key>CFBundleExecutable</key><string>Letters</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCalendarsFullAccessUsageDescription</key><string>Shows your calendar in Letters and beside invitations, and adds, moves or deletes an event when you do that there. It stays on this Mac.</string>
  <key>NSCalendarsUsageDescription</key><string>Shows your calendar in Letters and beside invitations, and adds, moves or deletes an event when you do that there. It stays on this Mac.</string>
  <key>NSRemindersFullAccessUsageDescription</key><string>Adds a reminder when you ask for one, and shows yours on the calendar when you turn that on.</string>
  <key>NSRemindersUsageDescription</key><string>Adds a reminder when you ask for one, and shows yours on the calendar when you turn that on.</string>
  <key>NSMicrophoneUsageDescription</key><string>Writes down what you say when you press Dictate or Talk to Letters. Your voice stays on this Mac.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Turns what you say into words, on this Mac.</string>
  <key>NSLocalNetworkUsageDescription</key><string>Asks the AI model you chose, when it’s on another computer at home.</string>
  <key>NSContactsUsageDescription</key><string>Shows your contacts beside their mail, and saves a card when you change one there. They stay on this Mac.</string>
</dict>
</plist>
PLIST
# Signed with a certificate, updates keep their access to the Keychain. Without one, macOS takes each
# build for a new app and asks again. LETTERS_SIGN picks another certificate, and - means none.
#
# LETTERS_SIGN=developer-id signs it for other people's Macs, in the way Apple asks before it will
# notarize an app. scripts/release.sh does the notarizing.
have() { security find-identity -v -p codesigning | sed -n "s/.*\"\($1: .*\)\"/\1/p" | head -1; }
extra=()
if [ "${LETTERS_SIGN:-}" = developer-id ]; then
  sign=$(have "Developer ID Application")
  [ -n "$sign" ] || { echo "There's no Developer ID certificate on this Mac."; exit 1; }
  extra=(--options runtime --timestamp --entitlements scripts/letters.entitlements)
else
  sign=${LETTERS_SIGN:-$(have "Apple Development")}
fi
for part in "$app/Contents/MacOS/LettersWeb" "$link" "$app"; do
  # Apple's time stamp doesn't always answer, and one miss shouldn't lose a whole build.
  for try in 1 2 3 4 5 6; do
    codesign --force --sign "${sign:--}" ${extra[@]+"${extra[@]}"} "$part" && break
    [ "$try" = 6 ] && exit 1
    sleep $((try * 20))
  done
done
codesign --verify --strict "$app"
du -sh "$app"
