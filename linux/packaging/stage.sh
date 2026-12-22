#!/bin/sh
# Puts everything PearUI installs under DESTDIR (the same layout for every package):
#   usage: stage.sh DESTDIR            (PROFILE=release by default; PROFILE=debug for a development build)
set -e
here=$(cd "$(dirname "$0")" && pwd)
linux=$(cd "$here/.." && pwd)
dest=${1:?usage: stage.sh DESTDIR}
profile=${PROFILE:-release}
bins="pear-wm pear-bar pear-wallpaper pear-dock pear-launcher pear-settings pear-search pear-clipd pear-terminal pear-system pear-finder pear-notify pear-stage pear-genie"

install -d "$dest/usr/bin" "$dest/usr/lib/pearui" "$dest/usr/share/pearui" "$dest/usr/share/wayland-sessions" "$dest/usr/share/doc/pearui"
for b in $bins; do
    install -m755 "$linux/target/$profile/$b" "$dest/usr/bin/$b"
done
cp -r "$linux/assets" "$dest/usr/share/pearui/assets"
install -m755 "$here/common/pearui-session" "$dest/usr/bin/pearui-session"
install -m755 "$here/common/pearui-session-inner" "$dest/usr/lib/pearui/session-inner"
install -m644 "$here/common/pearui.desktop" "$dest/usr/share/wayland-sessions/pearui.desktop"
for f in LICENSE LICENSE.md LICENSE.txt; do
    [ -f "$linux/../$f" ] && install -m644 "$linux/../$f" "$dest/usr/share/doc/pearui/$f"
done
exit 0
