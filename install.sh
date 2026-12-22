#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "==> Building emwave-cli and emwave-gui (release)..."
(cd "$REPO_DIR/emwave-rs" && cargo build --release)

mkdir -p "$REPO_DIR/bin"
cp "$REPO_DIR/emwave-rs/target/release/emwave-cli" "$REPO_DIR/bin/emwave-cli"
cp "$REPO_DIR/emwave-rs/target/release/emwave-gui" "$REPO_DIR/bin/emwave-gui"
chmod +x "$REPO_DIR/hypr-feedback.sh" "$REPO_DIR/bin/emwave-cli" "$REPO_DIR/bin/emwave-gui"

echo "==> Built binaries into $REPO_DIR/bin/"
echo "    If installed via 'omarchy plugin add', reload plugins with: omarchy-shell shell reloadPlugins"
