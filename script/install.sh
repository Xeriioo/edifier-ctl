#!/usr/bin/env bash
# Installs for the current user: binaries in ~/.local/bin, the edifierd user service, the
# desktop entry. From a release archive it uses the bundled binaries, from a source checkout it
# builds them first.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -d bin ]; then
  bin=bin
else
  cargo build --release --locked -p edifierd -p edifctl -p edifier-app
  bin=target/release
fi

install -Dm755 "$bin/edifierd" "$bin/edifctl" "$bin/edifier" -t "$HOME/.local/bin"
install -Dm644 dist/edifierd.service -t "$HOME/.config/systemd/user"
# Launchers start apps with the graphical session's PATH, which may lack ~/.local/bin:
# write the absolute path (desktop entries do not expand ~ or $HOME).
install -d "$HOME/.local/share/applications"
sed "s|^Exec=edifier$|Exec=$HOME/.local/bin/edifier|" dist/edifier.desktop \
  > "$HOME/.local/share/applications/edifier.desktop"

systemctl --user daemon-reload
systemctl --user enable edifierd.service
# Restart rather than start, so a reinstall picks up the new binary.
systemctl --user restart edifierd.service
echo "installed: edifierd (service), edifctl, edifier"
