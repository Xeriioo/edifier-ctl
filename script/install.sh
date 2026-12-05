#!/usr/bin/env bash
# Builds in release mode and installs for the current user:
# binaries in ~/.local/bin, the edifierd user service, the desktop entry.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --locked -p edifierd -p edifctl -p edifier-app

install -Dm755 target/release/edifierd target/release/edifctl target/release/edifier -t "$HOME/.local/bin"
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
echo "installé : edifierd (service), edifctl, edifier"
