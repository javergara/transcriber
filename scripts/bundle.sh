#!/bin/sh
# Builds dist/Transcriber.app. Signs with $TRANSCRIBER_IDENTITY (a certificate in the keychain) or, without it, ad hoc:
# macOS then asks for permissions again after each build that changes the app.
set -eu
cd "$(dirname "$0")/.."
PATH="$(brew --prefix rustup 2>/dev/null)/bin:$HOME/.cargo/bin:$PATH"
cargo build --release -p transcriber ${FEATURES:+--features "$FEATURES"}
cargo build --release -p transcriber-api --bin transcriber-mcp
app=dist/Transcriber.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/transcriber "$app/Contents/MacOS/Transcriber"
cp target/release/transcriber-mcp "$app/Contents/MacOS/transcriber-mcp"
cp -R extension "$app/Contents/Resources/extension"
cp NOTICE LICENSE "$app/Contents/Resources/"
for lang in es en; do mkdir -p "$app/Contents/Resources/$lang.lproj"; done
cp scripts/Info.plist "$app/Contents/Info.plist"
cp scripts/es.strings "$app/Contents/Resources/es.lproj/InfoPlist.strings"
cp scripts/en.strings "$app/Contents/Resources/en.lproj/InfoPlist.strings"
codesign --force --sign "${TRANSCRIBER_IDENTITY:--}" "$app/Contents/MacOS/transcriber-mcp"
codesign --force --sign "${TRANSCRIBER_IDENTITY:--}" "$app"
echo "$PWD/$app"
