#!/usr/bin/env bash
# Sets Klimpa up as a tablet app for the current user (GNOME): full screen without
# screen saver or suspend, pinned to the dock, optional autostart.
#
# Usage:  bash install-desktop.sh [--autostart]
# Uses the installed package (/usr/bin/klimpa) if there is one, otherwise a release build
# in the repository ~/klimpa (override with KLIMPA_DIR).

set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
if [[ -x /usr/bin/klimpa ]]; then
    bin=/usr/bin/klimpa
    packaged=1
else
    dir="${KLIMPA_DIR:-$HOME/klimpa}"
    bin="$dir/target/release/klimpa"
    packaged=0
    if [[ ! -x "$bin" ]]; then
        echo "Klimpa not found: install the package or run 'cargo build --release' in $dir" >&2
        exit 1
    fi
fi

apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/scalable/apps"
mkdir -p "$apps"
rm -f "$icons"/klimpa.svg "$icons"/klimpa-*.svg
if [[ $packaged == 1 ]]; then
    # The package installs the icon into the system theme.
    icon=klimpa
else
    mkdir -p "$icons"
    # The file name contains a hash of the icon: GNOME Shell caches icons by path, so a
    # changed icon only shows up at once under a new name. The absolute path is picked up
    # at once, without rescanning the icon theme.
    icon_src="$here/../assets/klimpa-icon.svg"
    icon="$icons/klimpa-$(sha256sum "$icon_src" | cut -c1-8).svg"
    install -m 0644 "$icon_src" "$icon"
fi

# gnome-session-inhibit keeps the screen on and prevents suspend while Klimpa runs,
# e.g. when only the piano is played and the touchscreen is not touched for a while.
# No folder argument: Klimpa uses the media folder chosen in its settings (default ~/klimpa).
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
