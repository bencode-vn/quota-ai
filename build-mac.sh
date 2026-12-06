#!/bin/zsh
# Dựng ClaudeQuota.app (bản Rust/Tauri) và cài vào ~/Applications. Chạy: ./build-mac.sh
# Thư mục build đặt ngoài Google Drive để Drive không phải đồng bộ hàng GB file tạm.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="$HOME/Library/Caches/claude-quota-target"
cargo build --release

BIN="$CARGO_TARGET_DIR/release/claude-quota"
STAGE="$CARGO_TARGET_DIR/bundle/Quota AI.app"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$STAGE"; mkdir -p "$STAGE/Contents/MacOS" "$STAGE/Contents/Resources"
cp "$BIN" "$STAGE/Contents/MacOS/ClaudeQuota"
cp icons/icon.icns "$STAGE/Contents/Resources/icon.icns"
cat > "$STAGE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Quota AI</string>
  <key>CFBundleDisplayName</key><string>Quota AI</string>
  <key>CFBundleIdentifier</key><string>vn.bencode.quotaai</string>
  <key>CFBundleExecutable</key><string>ClaudeQuota</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <!-- KHÔNG đặt LSUIElement: app tự ẩn Dock lúc chạy bằng set_activation_policy(Accessory).
       Đặt LSUIElement sẽ khiến macOS giấu app khỏi Launchpad và Finder, nên bỏ đi để mở được từ Launchpad. -->
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# Ký bằng chứng chỉ tự ký cố định (nếu đã dựng bằng ./setup-signing.sh) để "Luôn cho phép"
# ở hộp thoại Keychain dính kể cả khi build lại; không có thì ký ad-hoc.
SIGN_ID="Quota AI (bencode.vn) self-signed"
if security find-identity -p codesigning 2>/dev/null | grep -qF "$SIGN_ID"; then
  codesign --force --sign "$SIGN_ID" "$STAGE"
  echo "Đã ký bằng: $SIGN_ID"
else
  codesign --force --sign - "$STAGE"
  echo "Đã ký ad-hoc (chưa dựng chứng chỉ tự ký)."
fi

# Tự kiểm tra trước khi thay bản đang dùng.
# SKIP_SELFTEST=1 để bỏ qua khi chỉ sửa giao diện/chuỗi và muốn tránh gọi endpoint usage (hay bị 429 khi build dồn).
if [[ "${SKIP_SELFTEST:-0}" != "1" ]]; then
  "$STAGE/Contents/MacOS/ClaudeQuota" --selftest | tee "$CARGO_TARGET_DIR/selftest.log"
  grep -q "^SELFTEST OK" "$CARGO_TARGET_DIR/selftest.log" || { echo "Tự kiểm tra không đạt, giữ nguyên bản cũ."; exit 1; }
else
  echo "Bỏ qua tự kiểm tra (SKIP_SELFTEST=1)."
fi

# Bỏ cài khi chỉ muốn tạo artifact (vd dựng bản mới để test updater mà giữ bản cũ đang chạy): NO_INSTALL=1
if [[ "${NO_INSTALL:-0}" != "1" ]]; then
  pkill -x ClaudeQuota 2>/dev/null || true
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/ClaudeQuota.app" "$HOME/Applications/Quota AI.app"  # dọn cả tên cũ
  cp -R "$STAGE" "$HOME/Applications/Quota AI.app"
  echo "Đã cài: $HOME/Applications/Quota AI.app"
else
  echo "Bỏ qua cài đặt (NO_INSTALL=1)."
fi

# Đóng gói .dmg để chia sẻ / cài trên máy khác (bỏ qua bằng: NO_DMG=1 ./build-mac.sh)
if [[ "${NO_DMG:-0}" != "1" ]]; then
  DMG="$HOME/Downloads/QuotaAI-$VERSION.dmg"
  DMGDIR=$(mktemp -d)
  cp -R "$STAGE" "$DMGDIR/Quota AI.app"
  ln -s /Applications "$DMGDIR/Applications"
  rm -f "$DMG"
  hdiutil create -volname "Quota AI" -srcfolder "$DMGDIR" -ov -format UDZO "$DMG" >/dev/null
  rm -rf "$DMGDIR"
  echo "Đã tạo DMG: $DMG"
fi
