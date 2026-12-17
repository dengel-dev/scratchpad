#!/bin/sh
# Scratchpad CLI 0.7.0. No sudo, configuration changes or replacement of binaries.
set -eu
dest="${HOME:?}/.local/bin/scratchpad"
if [ -e "$dest" ] || [ -L "$dest" ]; then
  echo "Already exists: $dest. Check scratchpad --version." >&2
  exit 1
fi
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target=aarch64-apple-darwin ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Linux-x86_64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64|Linux-arm64) target=aarch64-unknown-linux-gnu ;;
  *) echo "Unsupported platform. Build from source with Cargo." >&2; exit 1 ;;
esac
mkdir -p "$HOME/.local/bin"
tmp=$(mktemp -d "$HOME/.local/bin/.scratchpad.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
(
  cd "$tmp"
  curl -fsS --proto '=https' "https://scratchpad.md/downloads/v0.7.0/scratchpad-$target" -o scratchpad
  case "$target" in
    aarch64-apple-darwin) sha=3ce80ec9a70eff01bbdbc54e43c518addc279970476d8c38c87fb41e791f141a ;;
    aarch64-unknown-linux-gnu) sha=44bbba621a0fdd46c77363893e312d939b98dd37facd835f2969b572323b8b4e ;;
    x86_64-apple-darwin) sha=8c496dc4d1dd215a69d0895e818c4b2ee7d8384e7985991ad33b7a64e890903c ;;
    x86_64-unknown-linux-musl) sha=1623118d4ccf1507355de0a4d6e456c53040c6c5349f464ae2c462dfe81e627e ;;
  esac
  if command -v sha256sum >/dev/null; then
    actual=$(sha256sum scratchpad)
  else
    actual=$(shasum -a 256 scratchpad)
  fi
  if [ "${#sha}" -ne 64 ] || [ "${actual%% *}" != "$sha" ]; then
    echo "Scratchpad SHA-256 mismatch" >&2
    exit 1
  fi
  chmod 755 scratchpad
  ./scratchpad --version
  ln scratchpad "$dest"
)
echo "Installed in ~/.local/bin. If needed, add that directory to your PATH."
