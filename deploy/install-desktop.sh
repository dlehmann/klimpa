#!/usr/bin/env bash
# Installs Klimpa as a desktop app for the current user (GNOME):
# app grid entry with icon, pinned to the dock, optional autostart.
#
# Usage:  bash install-desktop.sh [--autostart]
# Expects the repository (with a release build) in ~/klimpa; override with KLIMPA_DIR.

set -euo pipefail

dir="${KLIMPA_DIR:-$HOME/klimpa}"
bin="$dir/target/release/klimpa"
here="$(cd "$(dirname "$0")" && pwd)"

if [[ ! -x "$bin" ]]; then
    echo "Release build not found: $bin (run 'cargo build --release' in $dir first)" >&2
    exit 1
fi

apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/scalable/apps"
mkdir -p "$apps" "$icons"
# The file name contains a hash of the icon: GNOME Shell caches icons by path, so a changed
# icon only shows up at once under a new name.
icon_src="$here/../assets/klimpa-icon.svg"
icon="$icons/klimpa-$(sha256sum "$icon_src" | cut -c1-8).svg"
rm -f "$icons"/klimpa.svg "$icons"/klimpa-*.svg
install -m 0644 "$icon_src" "$icon"
# Absolute icon path: GNOME Shell picks it up at once, without rescanning the icon theme.

# gnome-session-inhibit keeps the screen on and prevents suspend while Klimpa runs,
# e.g. when only the piano is played and the touchscreen is not touched for a while.
# No folder argument: Klimpa uses the media folder chosen in its settings. Starting in the
# repository lets a first start take over the state.json that older versions kept there.
exec_line="$bin --fullscreen"
if command -v gnome-session-inhibit >/dev/null; then
    exec_line="gnome-session-inhibit --inhibit idle:suspend --reason Klimpa $exec_line"
fi

cat > "$apps/klimpa.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Klimpa
Comment=Play and learn piano
Exec=$exec_line
Path=$dir
Icon=$icon
Terminal=false
Categories=Audio;Music;Education;
StartupWMClass=klimpa
EOF

update-desktop-database "$apps" 2>/dev/null || true
gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

# Pin to the dock (GNOME favorites) if not already there.
if command -v gsettings >/dev/null; then
    favs="$(gsettings get org.gnome.shell favorite-apps)"
    if [[ "$favs" != *"'klimpa.desktop'"* ]]; then
        if [[ "$favs" == "@as []" || "$favs" == "[]" ]]; then
            new="['klimpa.desktop']"
        else
            new="['klimpa.desktop', ${favs#[}"
        fi
        gsettings set org.gnome.shell favorite-apps "$new"
    fi
fi

if [[ "${1:-}" == "--autostart" ]]; then
    mkdir -p "$HOME/.config/autostart"
    cp "$apps/klimpa.desktop" "$HOME/.config/autostart/klimpa.desktop"
    echo "Autostart enabled."
fi

echo "Klimpa installed: app grid and dock."
