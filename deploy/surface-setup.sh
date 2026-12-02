#!/usr/bin/env bash
# One-time system setup for running Klimpa on a Microsoft Surface (x86) with Ubuntu.
#
# - installs all updates
# - adds the linux-surface repository and installs the Surface kernel (touchscreen, pen)
# - installs everything needed to build and run Klimpa
#
# Run as root:  sudo bash surface-setup.sh
#
# Note on Secure Boot: the linux-surface kernel is signed with the linux-surface key, not
# Microsoft's. Either disable Secure Boot in the Surface UEFI (Volume Up + Power) before
# rebooting, or install `linux-surface-secureboot-mok` and enroll the key (needs a keyboard
# in the blue MOK manager, password "surface").

set -euo pipefail

if [[ $EUID -ne 0 ]]; then
    echo "Please run with sudo: sudo bash $0" >&2
    exit 1
fi

export DEBIAN_FRONTEND=noninteractive
# Retry downloads: the Surface kernel is fetched from GitHub releases, which can fail transiently.
echo 'Acquire::Retries "5";' > /etc/apt/apt.conf.d/80-retries

step() { printf '\n\033[1;33m==> %s\033[0m\n' "$*"; }

step "Updating the system"
apt-get update
apt-get -y full-upgrade
# Not part of a minimal Ubuntu desktop install, but needed for the repository key.
apt-get -y install curl gpg ca-certificates

step "Adding the linux-surface repository"
install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://raw.githubusercontent.com/linux-surface/linux-surface/master/pkg/keys/surface.asc \
    | gpg --dearmor --yes -o /etc/apt/keyrings/linux-surface.gpg
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/linux-surface.gpg] https://pkg.surfacelinux.com/debian release main" \
    > /etc/apt/sources.list.d/linux-surface.list
apt-get update

step "Installing the Surface kernel (touchscreen and pen support)"
apt-get -y install linux-image-surface linux-headers-surface libwacom-surface iptsd

step "Installing build tools and libraries for Klimpa"
apt-get -y install \
    build-essential pkg-config git curl rsync \
    libfluidsynth-dev libasound2-dev libudev-dev libinput-dev libxkbcommon-dev \
    libgbm-dev libdrm-dev libfontconfig-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
    gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
    gstreamer1.0-libav intel-media-va-driver fonts-inter

step "Updating the boot menu"
update-grub

step "Done"
echo "Installed Surface kernels:"
ls /boot/vmlinuz-*surface* 2>/dev/null || echo "  (none found - check the output above)"
echo
echo "Next: disable Secure Boot in the Surface UEFI (or enroll the linux-surface key),"
echo "then reboot. Check afterwards with: uname -r   (should end in -surface)"
