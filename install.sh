#!/bin/sh
# Scratchpad CLI 0.3.0. No sudo, configuration changes or replacement of binaries.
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
  curl -fsS --proto '=https' "https://scratchpad.md/downloads/v0.3.0/scratchpad-$target" -o scratchpad
  case "$target" in
    aarch64-apple-darwin) sha=4d2f2d02c22df8c2a659f18a4c342d429cd6d7992ce550a2a4e803c7bee29150 ;;
    aarch64-unknown-linux-gnu) sha=8dec1026a7252f80a7a30706ce3547cd071acc8b8a0b1c1b2cb3373e136edcc7 ;;
    x86_64-apple-darwin) sha=dbbdd4a616afaa93eaa613fba0aee902fcd899bdaf08e389b4ba1cb52bba0e73 ;;
    x86_64-unknown-linux-musl) sha=7a1f7ee86e2b849d67829a6745fc788a470af11d4705e20e8501bac2ed4fa692 ;;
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
