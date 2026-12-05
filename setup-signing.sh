#!/bin/zsh
# Tạo một chứng chỉ code-signing TỰ KÝ, CỐ ĐỊNH trong Keychain đăng nhập, để ký Quota AI.
# Nhờ chữ ký cố định, "Luôn cho phép" ở hộp thoại Keychain sẽ dính kể cả khi build lại.
# Chạy MỘT LẦN: ./setup-signing.sh . Không lưu mật khẩu nào.
set -euo pipefail
CN="Quota AI (bencode.vn) self-signed"
LOGIN_KC="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -p codesigning "$LOGIN_KC" 2>/dev/null | grep -qF "$CN"; then
  echo "Đã có chứng chỉ: $CN"; exit 0
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
cat > "$TMP/cfg" <<EOF
[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = $CN
[v3]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
EOF

# Dùng openssl của macOS (LibreSSL) để p12 ở định dạng cũ mà Keychain nhập được.
OSSL=/usr/bin/openssl
# Mật khẩu vận chuyển p12 ngẫu nhiên, chỉ tồn tại trong phiên này rồi xóa cùng p12.
PW=$("$OSSL" rand -hex 16)
"$OSSL" req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes \
  -keyout "$TMP/key.pem" -out "$TMP/cert.pem" -config "$TMP/cfg"
"$OSSL" pkcs12 -export -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
  -name "$CN" -out "$TMP/id.p12" -passout pass:"$PW"
# Nhập vào Keychain đăng nhập; cho codesign dùng khóa mà không hỏi lại.
security import "$TMP/id.p12" -k "$LOGIN_KC" -P "$PW" -T /usr/bin/codesign

echo "Đã tạo chứng chỉ: $CN"
echo "Lần build đầu, nếu macOS hỏi 'codesign muốn ký bằng khóa trong Keychain', bấm \"Luôn cho phép\"."
