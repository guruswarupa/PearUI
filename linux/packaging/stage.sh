#!/bin/sh
# Puts everything PearUI installs under DESTDIR (the same layout for every package):
#   usage: stage.sh DESTDIR            (PROFILE=release by default; PROFILE=debug for a development build)
set -e
here=$(cd "$(dirname "$0")" && pwd)
linux=$(cd "$here/.." && pwd)
dest=${1:?usage: stage.sh DESTDIR}
profile=${PROFILE:-release}
bins="pear-wm pear-bar pear-wallpaper pear-dock pear-launcher pear-settings pear-search pear-clipd pear-terminal pear-system pear-finder pear-notify pear-stage pear-genie pear-snap pear-activity pear-lock pear-greeter pear-mission pear-shelf pear-snapassist pear-widgets"

install -d "$dest/usr/bin" "$dest/usr/lib/pearui" "$dest/usr/share/pearui" "$dest/usr/share/wayland-sessions" "$dest/usr/share/doc/pearui"
for b in $bins; do
    install -m755 "$linux/target/$profile/$b" "$dest/usr/bin/$b"
done
cp -r "$linux/assets" "$dest/usr/share/pearui/assets"
# The icon font the menu bar and panels draw with: fontconfig has to know it, or every icon shows as an empty box.
install -d "$dest/usr/share/fonts/pearui"
install -m644 "$linux"/assets/fonts/*.ttf "$dest/usr/share/fonts/pearui/"
install -m755 "$here/common/pearui-session" "$dest/usr/bin/pearui-session"
install -m755 "$here/common/pearui-session-inner" "$dest/usr/lib/pearui/session-inner"
install -m644 "$here/common/pearui.desktop" "$dest/usr/share/wayland-sessions/pearui.desktop"
# The boot animation (Plymouth) and the login screen (greetd): installed, and turned on with `pearui-boot-setup`.
install -d "$dest/usr/share/plymouth/themes/pearui"
install -m644 "$here"/plymouth/pearui/* "$dest/usr/share/plymouth/themes/pearui/"
install -m644 "$here/common/greetd.toml" "$dest/usr/share/pearui/greetd.toml"
install -m755 "$here/common/pearui-boot-setup" "$dest/usr/bin/pearui-boot-setup"
for f in LICENSE LICENSE.md LICENSE.txt; do
    [ -f "$linux/../$f" ] && install -m644 "$linux/../$f" "$dest/usr/share/doc/pearui/$f"
done
exit 0
