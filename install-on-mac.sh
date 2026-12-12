#!/usr/bin/env bash
# Build this copy of EffectCraft on a Mac and install it as /Applications/EffectCraft.app,
# replacing the version that is there. The old app is moved to the Trash (not deleted), so it
# can be put back. Project files (.ecproj) are not touched.
#
# Run from Terminal:  bash install-on-mac.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DEST="/Applications/EffectCraft.app"

say() { printf '\n==> %s\n' "$*"; }

# 1. Apple's command line tools (compiler, codesign).
if ! xcode-select -p >/dev/null 2>&1; then
  say "Installing Apple's command line tools. Click Install in the window that opens, then run this script again."
  xcode-select --install || true
  exit 1
fi

# 2. Rust.
if [[ -f "$HOME/.cargo/env" ]]; then . "$HOME/.cargo/env"; fi
if ! command -v cargo >/dev/null 2>&1; then
  say "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  . "$HOME/.cargo/env"
fi
rustup update stable >/dev/null 2>&1 || true

# 3. Build (the first build takes a while; later ones are much faster).
say "Building EffectCraft (first time: 10-30 minutes)"
cd "$ROOT"
export MACOSX_DEPLOYMENT_TARGET=11.0
export EFFECTCRAFT_BUILD_SHA="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
cargo build --release --locked -p effectcraft -p effectcraft-cli

# 4. Put the app bundle together.
say "Assembling EffectCraft.app"
VERSION="$(awk '/^\[/ { p = ($0 == "[workspace.package]"); next } p && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }' Cargo.toml)"
WORK="$ROOT/target/mac-install"
APP="$WORK/EffectCraft.app"
rm -rf "$WORK"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/effectcraft "$APP/Contents/MacOS/EffectCraft"
cp target/release/effectcraft-cli "$APP/Contents/MacOS/effectcraft-cli"
cp assets/app-icon/effectcraft.icns "$APP/Contents/Resources/EffectCraft.icns"
cp NOTICE "$APP/Contents/Resources/NOTICE"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/${VERSION%%-*}/g" -e "s/@BUILD_SHA@/$EFFECTCRAFT_BUILD_SHA/g" \
  packaging/macos/Info.plist.in >"$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"
# Local (ad-hoc) signature: enough to run on this Mac.
codesign --force --sign - --timestamp=none "$APP/Contents/MacOS/effectcraft-cli"
codesign --force --sign - --timestamp=none --entitlements packaging/macos/entitlements.plist "$APP/Contents/MacOS/EffectCraft"
codesign --force --sign - --timestamp=none --entitlements packaging/macos/entitlements.plist "$APP"

# 5. Replace the installed app.
osascript -e 'tell application "EffectCraft" to quit' >/dev/null 2>&1 || true
if [[ -d "$APP_DEST" ]]; then
  say "Moving the old EffectCraft.app to the Trash"
  osascript -e "tell application \"Finder\" to delete POSIX file \"$APP_DEST\"" >/dev/null
fi
say "Installing to $APP_DEST"
ditto "$APP" "$APP_DEST"

say "Done. Open EffectCraft from Applications (or Launchpad)."
