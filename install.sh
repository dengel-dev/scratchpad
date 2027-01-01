#!/bin/sh
# Scratchpad CLI 0.7.2. No sudo, configuration changes or replacement of binaries.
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
  curl -fsS --proto '=https' "https://scratchpad.md/downloads/v0.7.2/scratchpad-$target" -o scratchpad
  case "$target" in
    aarch64-apple-darwin) sha=138d450bedbbbc1e1c773feb5713b5af13f16b832bdff037af45b4aecba7d449 ;;
    aarch64-unknown-linux-gnu) sha=7923bff6b82adad937a521cc06f0827d62ab339d9449900d793184d016eba11f ;;
    x86_64-apple-darwin) sha=d9ef6f8bf33c48e9cbe670cefe34b83ba0adfab42f0aa9986898087604760712 ;;
    x86_64-unknown-linux-musl) sha=cce9f7ada8e614690e805f1e7de90f5324e2b0f09934712110aa172b853f673f ;;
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
