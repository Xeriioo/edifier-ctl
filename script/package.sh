#!/usr/bin/env bash
# Builds the release archive: binaries, service, desktop entry and install scripts, plus its
# SHA-256. Prints the archive path. Used by the release workflow; works the same locally.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --format-version 1 --no-deps --locked |
  python3 -c 'import json, sys; print(json.load(sys.stdin)["packages"][0]["version"])')
name="edifier-ctl-$version-x86_64-linux"
out="target/package"

cargo build --release --locked -p edifierd -p edifctl -p edifier-app

rm -rf "$out/$name"
install -Dm755 target/release/edifierd target/release/edifctl target/release/edifier -t "$out/$name/bin"
install -Dm644 dist/edifierd.service dist/edifier.desktop -t "$out/$name/dist"
install -Dm755 script/install.sh script/uninstall.sh -t "$out/$name/script"
install -Dm644 README.md LICENSE -t "$out/$name"

tar -C "$out" --owner=0 --group=0 --sort=name -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
