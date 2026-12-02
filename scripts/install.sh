#!/bin/sh
set -eu

REPO="smithdak/base"
VERSION="${BASE_VERSION:-}"
INSTALL_DIR="${BASE_INSTALL_DIR:-$HOME/.local/bin}"

if [ -z "$VERSION" ]; then
  VERSION="$(curl -fsSL -H "Accept: application/vnd.github+json" "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
fi

if [ -z "$VERSION" ]; then
  echo "error: could not determine latest release tag from GitHub" >&2
  exit 1
fi

case "$VERSION" in
  ""|-*|.*|*..*|*[!0-9A-Za-z._+-]*)
    echo "error: invalid BASE_VERSION '$VERSION': expected a release tag such as v2.0.0" >&2
    exit 1
    ;;
esac

case "$VERSION" in
  v*) ;;
  *) VERSION="v${VERSION}" ;;
esac

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS:$ARCH" in
  Linux:x86_64|Linux:amd64)
    TARGET="x86_64-unknown-linux-gnu"
    ;;
  Darwin:arm64|Darwin:aarch64)
    TARGET="aarch64-apple-darwin"
    ;;
  Darwin:x86_64)
    TARGET="x86_64-apple-darwin"
    ;;
  *)
    echo "error: unsupported platform '$OS $ARCH' (prebuilt archives target Linux x86_64 and macOS arm64/x86_64)" >&2
    exit 1
    ;;
esac

ASSET="base-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

echo "Downloading ${ASSET} and SHA256SUMS.txt..."
curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"
curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"

EXPECTED="$(awk -v asset="$ASSET" '
  {
    gsub(/\r$/, "", $2)
    sub(/^\*/, "", $2)
    if ($2 == asset) { print tolower($1); exit }
  }
' "${TMP_DIR}/SHA256SUMS.txt")"

case "$EXPECTED" in
  *[!0-9a-f]*) EXPECTED="" ;;
esac
if [ "${#EXPECTED}" -ne 64 ]; then
  echo "error: invalid or missing SHA-256 checksum entry for ${ASSET} in SHA256SUMS.txt" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{print tolower($1)}')"
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{print tolower($1)}')"
else
  echo "error: neither sha256sum nor shasum is installed" >&2
  exit 1
fi

case "$ACTUAL" in
  *[!0-9a-f]*) ACTUAL="" ;;
esac
if [ "${#ACTUAL}" -ne 64 ]; then
  echo "error: failed to compute valid SHA-256 digest for ${ASSET}" >&2
  exit 1
fi

if [ "$EXPECTED" != "$ACTUAL" ]; then
  echo "error: SHA-256 verification failed for ${ASSET} (expected ${EXPECTED}, got ${ACTUAL})" >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
mv "${TMP_DIR}/base" "${INSTALL_DIR}/base"
chmod +x "${INSTALL_DIR}/base"

echo "Verified SHA-256 (${ACTUAL}) and installed $("${INSTALL_DIR}/base" --version) to ${INSTALL_DIR}/base"
case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *) echo "Add ${INSTALL_DIR} to your PATH: export PATH=\"${INSTALL_DIR}:\$PATH\"" ;;
esac
