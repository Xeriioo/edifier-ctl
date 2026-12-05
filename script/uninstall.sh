#!/usr/bin/env bash
set -euo pipefail
systemctl --user disable --now edifierd.service 2>/dev/null || true
rm -f "$HOME/.local/bin/"{edifierd,edifctl,edifier} \
  "$HOME/.config/systemd/user/edifierd.service" \
  "$HOME/.local/share/applications/edifier.desktop"
systemctl --user daemon-reload
echo "uninstalled"
