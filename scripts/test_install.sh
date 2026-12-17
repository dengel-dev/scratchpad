#!/bin/sh
# Offline installer regression. Supply the executable under test as argument 1.
set -eu
test -x "$1"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home" PATH="$tmp:$PATH"
cp "$1" "$tmp/binary"
cat > "$tmp/curl" <<'STUB'
#!/bin/sh
cp "$HOME/../binary" scratchpad
STUB
chmod +x "$tmp/curl"
dest=$HOME/.local/bin/scratchpad
for hash in 00 0000000000000000000000000000000000000000000000000000000000000000; do
  sed "s/sha=[0-9a-f]*/sha=$hash/" install.sh > "$tmp/install"
  if sh "$tmp/install" 2>"$tmp/error"; then exit 1; fi
  grep -q 'SHA-256 mismatch' "$tmp/error"
  test ! -e "$dest"
done
if command -v sha256sum >/dev/null; then
  sum=$(sha256sum "$tmp/binary")
else
  sum=$(shasum -a 256 "$tmp/binary")
fi
sed "s/sha=[0-9a-f]*/sha=${sum%% *}/" install.sh > "$tmp/install"
sh "$tmp/install" > "$tmp/output"
test "$(head -n 1 "$tmp/output")" = "$("$1" --version)"
grep -Fx "scratchpad 0.7.0 (Protocol 0.7)" "$tmp/output"
cmp "$dest" "$tmp/binary"
if sh "$tmp/install" 2>"$tmp/error"; then exit 1; fi
grep -q 'Already exists' "$tmp/error"
echo "Installer checks passed"
