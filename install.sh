#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PLUGIN_DEST="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/plugins/jasone.emwave"

echo "==> Building emwave-cli and emwave-gui (release)..."
(cd "$REPO_DIR/emwave-rs" && cargo build --release)

echo "==> Installing standalone plugin to $PLUGIN_DEST..."
rm -rf "$PLUGIN_DEST"
mkdir -p "$PLUGIN_DEST/bin"
cp -a "$REPO_DIR/plugin/." "$PLUGIN_DEST/"
cp "$REPO_DIR/emwave-rs/target/release/emwave-cli" "$PLUGIN_DEST/bin/emwave-cli"
cp "$REPO_DIR/emwave-rs/target/release/emwave-gui" "$PLUGIN_DEST/bin/emwave-gui"
chmod +x "$PLUGIN_DEST/hypr-feedback.sh" "$PLUGIN_DEST/bin/emwave-cli" "$PLUGIN_DEST/bin/emwave-gui"

if command -v omarchy >/dev/null 2>&1; then
  echo "==> Validating and enabling Omarchy plugin..."
  omarchy plugin validate "$PLUGIN_DEST"
  omarchy-shell shell reloadPlugins >/dev/null 2>&1 || true
  omarchy plugin enable jasone.emwave || true
  omarchy bar put jasone.emwave --section right || true
fi

echo "==> Done! Click the heart icon on your Omarchy bar to configure emWave HRV."
