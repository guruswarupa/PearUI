# Packaging PearUI for Linux

PearUI is installed as one package, `pearui`, for Debian/Ubuntu (`.deb`), Fedora (`.rpm`) and Arch (`.pkg.tar.zst`).
The package depends on everything the desktop uses (GTK, the layer-shell library, VTE, `cage`, `wl-clipboard`,
`playerctl`, `brightnessctl`, `grim`/`slurp`, PipeWire, NetworkManager, BlueZ, fonts including CJK and emoji, icon
themes and so on), so installing it is all it takes to use PearUI. After installing, choose **PearUI** at the login screen
(or run `pearui-session` from a text console).

## Installing and updating

The release workflow publishes a package repository for each distribution on GitHub Pages, so updates come
with the rest of the system's updates (`apt upgrade`, `dnf upgrade`, `pacman -Syu`). The commands to add them are on
<https://guruswarupa.github.io/PearUI/linux/> and below. The packages are not signed yet.

```sh
# Debian, Ubuntu
echo "deb [trusted=yes] https://guruswarupa.github.io/PearUI/linux/apt ./" | sudo tee /etc/apt/sources.list.d/pearui.list
sudo apt update && sudo apt install pearui

# Fedora
sudo tee /etc/yum.repos.d/pearui.repo <<'REPO'
[pearui]
name=PearUI
baseurl=https://guruswarupa.github.io/PearUI/linux/rpm
enabled=1
gpgcheck=0
REPO
sudo dnf install pearui

# Arch
sudo tee -a /etc/pacman.conf <<'REPO'
[pearui]
SigLevel = Optional TrustAll
Server = https://guruswarupa.github.io/PearUI/linux/arch
REPO
sudo pacman -Syu pearui
```

The packages are also attached to each GitHub release, next to the Windows installer.

## What is installed

| Where | What |
| --- | --- |
| `/usr/bin/pear-*` | the programs: compositor, menu bar, Dock, Finder, Terminal, settings, ... |
| `/usr/bin/pearui-session` | starts the desktop (on top of `cage`) |
| `/usr/lib/pearui/session-inner` | the programs the session starts |
| `/usr/share/pearui/assets/` | fonts, icons and the 16 translation tables |
| `/usr/share/wayland-sessions/pearui.desktop` | the entry in the login screen's session list |

`PEARUI_SOFTWARE_RENDERING=1` in `~/.config/pear/session.env` runs the session with software rendering (virtual machines, or
machines without a GPU driver).

## Releasing

Push a tag such as `v1.8.0`: the same tag builds the Windows installer (`release.yml`) and the Linux packages, and both end up on one release
(a tag such as `linux-v1.8.1` builds just the Linux packages). `.github/workflows/linux-packages.yml` builds the three packages in clean Debian,
Fedora and Arch containers, puts the version from the tag into every crate (so "Check for Updates" agrees with the package),
attaches the packages to a release, and refreshes the repositories on the `gh-pages` branch (under `linux/`).
One-time setup: in the repository's Settings → Pages, serve the `gh-pages` branch.

`linux-ci.yml` builds and tests every change under `linux/` in the same Debian image.

## Building a package by hand

```sh
cd linux && cargo build --release --workspace
sh packaging/debian/build-deb.sh 0.2.0 out          # Debian, Ubuntu
cd packaging/arch && PEARUI_VERSION=0.2.0 makepkg -sf   # Arch
# Fedora: see the steps in the "rpm" job of the workflow (rpmbuild with fedora/pearui.spec)
```

Signing the packages and the repositories (a GPG key kept as a repository secret) is the next step; until then the
install commands skip signature checks.
