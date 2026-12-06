#!/bin/zsh
# Build the self-updating release artifacts into ./dist :
#   - QuotaAI.app.tar.gz        (the app bundle, what the updater downloads)
#   - QuotaAI.app.tar.gz.sig    (minisign signature)
#   - latest.json               (updater manifest)
#   - QuotaAI-<version>.dmg      (drag-to-install image, copied from ~/Downloads)
#
# Requires the PRIVATE updater key (kept OUTSIDE this repo). Point to it with the
# UPDATER_KEY env var, or keep it at ../updater-key/quota-ai.key (default).
# Run ./build-mac.sh first so the signed .app exists.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/Library/Caches/claude-quota-target}"

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="$CARGO_TARGET_DIR/bundle/Quota AI.app"
KEY="${UPDATER_KEY:-../updater-key/quota-ai.key}"
REPO="bencode-vn/quota-ai"

[[ -d "$APP" ]] || { echo "Missing $APP — run ./build-mac.sh first."; exit 1; }
[[ -f "$KEY" ]] || { echo "Missing updater private key: $KEY (set UPDATER_KEY)."; exit 1; }

DIST="dist"; rm -rf "$DIST"; mkdir -p "$DIST"
TAR="$DIST/QuotaAI.app.tar.gz"
# COPYFILE_DISABLE + --no-mac-metadata: KHÔNG nhét file AppleDouble "._*" vào tarball,
# nếu không updater của Tauri báo "failed to unpack ._<app>".
COPYFILE_DISABLE=1 tar --no-mac-metadata -czf "$TAR" -C "$(dirname "$APP")" "Quota AI.app"

export TAURI_SIGNING_PRIVATE_KEY_PATH="$KEY"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
cargo tauri signer sign "$TAR" >/dev/null
SIG=$(cat "$TAR.sig")

cp -f "$HOME/Downloads/QuotaAI-$VERSION.dmg" "$DIST/" 2>/dev/null || echo "note: dmg not found in ~/Downloads"

cat > "$DIST/latest.json" <<JSON
{
  "version": "$VERSION",
  "notes": "See the release notes on GitHub.",
  "pub_date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "platforms": {
    "darwin-aarch64": {
      "signature": "$SIG",
      "url": "https://github.com/$REPO/releases/latest/download/QuotaAI.app.tar.gz"
    }
  }
}
JSON

echo "dist ready:"; ls -1 "$DIST"
