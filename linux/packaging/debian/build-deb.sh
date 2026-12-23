#!/bin/sh
# Builds pearui_<version>_<arch>.deb from an already built tree (cargo build --release --workspace).
#   usage: build-deb.sh VERSION [OUTDIR]
set -e
here=$(cd "$(dirname "$0")" && pwd)
version=${1:?usage: build-deb.sh VERSION [OUTDIR]}
out=${2:-.}
deb_version=$(echo "$version" | tr '-' '~')-1
arch=$(dpkg --print-architecture)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT

PROFILE=release sh "$here/../stage.sh" "$root"
mkdir -p "$root/DEBIAN"
size=$(du -sk "$root/usr" | cut -f1)
# Everything the desktop uses is a dependency, so installing PearUI is enough to use it.
cat > "$root/DEBIAN/control" <<CONTROL
Package: pearui
Version: $deb_version
Section: x11
Priority: optional
Architecture: $arch
Installed-Size: $size
Maintainer: PearUI <https://github.com/guruswarupa/PearUI>
Homepage: https://github.com/guruswarupa/PearUI
Depends: libgtk-4-1 (>= 4.12), libgtk4-layer-shell0, libvte-2.91-gtk4-0, cage, dbus-user-session, libxkbcommon0, libegl1, libgles2, libwayland-client0, librsvg2-common, pciutils, wl-clipboard, playerctl, brightnessctl, grim, slurp, pipewire-pulse, wireplumber, network-manager, bluez, curl, zip, unzip, libarchive-tools, polkitd | policykit-1, xdg-desktop-portal-gtk, udisks2, fonts-inter, fonts-noto-core, fonts-noto-cjk, fonts-noto-color-emoji, papirus-icon-theme, adwaita-icon-theme
Recommends: greetd, plymouth
Description: PearUI, a macOS-style desktop
 A Wayland desktop with its own compositor, a menu bar, a Dock with window
 previews, All Apps, Finder, Terminal, Control Center, notifications, Stage
 Manager and system settings. Choose "PearUI" at the login screen.
CONTROL
mkdir -p "$out"
dpkg-deb --root-owner-group --build "$root" "$out/pearui_${deb_version}_${arch}.deb"
