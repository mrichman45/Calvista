#!/bin/sh
# Installs Calvista for the current user (no root needed).
# Usage: ./install.sh   (uses the prebuilt ./calvista if present, otherwise builds)
set -e
cd "$(dirname "$0")"
# Built-in sign-in credentials (see oauth.env.example).
# The first oauth.env the installer sees is saved to ~/.config/calvista/oauth.env,
# so later installs find it without copying the file around.
SAVED="${XDG_CONFIG_HOME:-$HOME/.config}/calvista/oauth.env"
if [ -f oauth.env ]; then
    mkdir -p "$(dirname "$SAVED")"
    install -m600 oauth.env "$SAVED"
    echo "Saved your oauth.env to $SAVED for future installs."
fi
ENVFILE=""
[ -f oauth.env ] && ENVFILE=./oauth.env
[ -z "$ENVFILE" ] && [ -f "$SAVED" ] && ENVFILE="$SAVED"

has_keys() { LC_ALL=C grep -aqE "[0-9]{6,}-[a-z0-9]{20,}\.apps\.googleusercontent\.com" "$1" 2>/dev/null; }

if [ -x ./calvista ] && has_keys ./calvista; then
    BIN=./calvista                       # prebuilt, keys already inside
elif [ -n "$ENVFILE" ]; then
    set -a; . "$ENVFILE"; set +a
    command -v cargo >/dev/null || { echo "Rust is needed to build: sudo pacman -S rust"; exit 1; }
    echo "Building with sign-in keys from $ENVFILE (about 5 minutes)..."
    cargo build --release
    BIN=target/release/calvista
elif [ -x ./calvista ]; then
    BIN=./calvista
    echo "Note: no oauth.env found; Google sign-in will ask for a client ID."
else
    command -v cargo >/dev/null || { echo "Rust is needed to build: sudo pacman -S rust"; exit 1; }
    cargo build --release
    BIN=target/release/calvista
fi
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m755 "$BIN" "$HOME/.local/bin/calvista"
install -m644 assets/calvista.desktop "$HOME/.local/share/applications/calvista.desktop"
install -m644 assets/calvista.svg "$HOME/.local/share/icons/hicolor/scalable/apps/calvista.svg"
for n in 16 22 24 32 48 64 128 256; do
    install -Dm644 "assets/icons/calvista-$n.png" "$HOME/.local/share/icons/hicolor/${n}x${n}/apps/calvista.png"
done
# Let the desktop notice the new icon without logging out.
touch "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
gtk-update-icon-cache -q -t -f "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
# Plasma widgets (KDE only): right-click the desktop or panel → Add Widgets → "Calvista Agenda" or "Calvista Notes".
if command -v kpackagetool6 >/dev/null; then
    for w in plasmoid plasmoid-notes; do
        kpackagetool6 -t Plasma/Applet -u "$w" >/dev/null 2>&1 || kpackagetool6 -t Plasma/Applet -i "$w" >/dev/null 2>&1 || true
    done
fi
# Start at login (in the tray, no window), unless it was turned off in
# Calvista's settings. Rewritten each time so it points at this install.
CFG="${XDG_CONFIG_HOME:-$HOME/.config}"
if [ ! -f "$CFG/calvista/autostart-off" ]; then
    mkdir -p "$CFG/autostart"
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Calvista" "Comment=Calendar" \
        "Exec=$HOME/.local/bin/calvista --hidden" "Icon=calvista" "Terminal=false" \
        "X-GNOME-Autostart-enabled=true" > "$CFG/autostart/calvista.desktop"
    echo "Calvista will start at login (turn this off in Settings → General)."
fi

# A copy already running (it keeps going in the tray) would hide the update.
if pgrep -x calvista >/dev/null 2>&1; then
    pkill -x calvista || true
    sleep 1
    (nohup "$HOME/.local/bin/calvista" --hidden >/dev/null 2>&1 &)
    echo "Restarted Calvista so the new version is running (it's in the tray)."
fi
echo "Installed. Launch Calvista from your app menu, or run: calvista"
