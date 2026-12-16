#!/bin/sh
# Builds dist/transcriber-obsidian.zip, to be unpacked in a vault's .obsidian/plugins. With a vault's folder, it goes there too.
set -eu
cd "$(dirname "$0")/.."
(cd obsidian && npm ci --silent --no-fund --no-audit && npm run check --silent && npm test --silent > /dev/null && npm run build --silent)
to=dist/obsidian/transcriber
rm -rf dist/obsidian dist/transcriber-obsidian.zip
mkdir -p "$to"
cp obsidian/main.js obsidian/manifest.json obsidian/styles.css "$to/"
ditto -c -k --norsrc --noextattr --keepParent "$to" dist/transcriber-obsidian.zip
rm -rf dist/obsidian
echo "$PWD/dist/transcriber-obsidian.zip"
if [ $# -gt 0 ]; then
  [ -d "$1/.obsidian" ] || { echo "$1: no es una carpeta de Obsidian" >&2; exit 1; }
  mkdir -p "$1/.obsidian/plugins"
  ditto -x -k dist/transcriber-obsidian.zip "$1/.obsidian/plugins"
  echo "$1/.obsidian/plugins/transcriber"
fi
