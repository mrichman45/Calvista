#!/bin/sh
# Installs Calvista for the current user (no root needed).
# Usage: ./install.sh            (uses a prebuilt ./calvista binary if present, otherwise builds)
set -e
cd "$(dirname "$0")"
# Built-in sign-in credentials (see oauth.env.example) need a fresh build.
if [ -f oauth.env ]; then
    set -a; . ./oauth.env; set +a
    FORCE_BUILD=1
fi
if [ -x ./calvista ] && [ -z "$FORCE_BUILD" ]; then
    BIN=./calvista
else
    command -v cargo >/dev/null || { echo "Rust is needed to build: sudo pacman -S rust"; exit 1; }
    cargo build --release
    BIN=target/release/calvista
fi
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m755 "$BIN" "$HOME/.local/bin/calvista"
install -m644 assets/calvista.desktop "$HOME/.local/share/applications/calvista.desktop"
install -m644 assets/calvista.svg "$HOME/.local/share/icons/hicolor/scalable/apps/calvista.svg"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
# Plasma widget (KDE only): right-click the desktop or panel → Add Widgets → "Calvista Agenda".
if command -v kpackagetool6 >/dev/null; then
    kpackagetool6 -t Plasma/Applet -u plasmoid >/dev/null 2>&1 || kpackagetool6 -t Plasma/Applet -i plasmoid >/dev/null 2>&1 || true
fi
echo "Installed. Launch Calvista from your app menu, or run: calvista"
