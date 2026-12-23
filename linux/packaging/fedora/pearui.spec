%global debug_package %{nil}
%global _build_id_links none

Name:           pearui
Version:        %{?pearui_version}%{!?pearui_version:0.0.0}
Release:        1%{?dist}
Summary:        PearUI, a macOS-style desktop
License:        MIT
URL:            https://github.com/guruswarupa/PearUI
Source0:        pearui-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  gtk4-layer-shell-devel
BuildRequires:  vte291-gtk4-devel
BuildRequires:  wayland-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  mesa-libEGL-devel
BuildRequires:  mesa-libGLES-devel
BuildRequires:  mesa-libgbm-devel
BuildRequires:  libinput-devel
BuildRequires:  libseat-devel
BuildRequires:  libdrm-devel
BuildRequires:  systemd-devel

# Everything the desktop uses is a requirement, so installing PearUI is enough to use it.
Requires:       gtk4
Requires:       gtk4-layer-shell
Requires:       vte291-gtk4
Requires:       cage
Requires:       dbus-daemon
Requires:       libxkbcommon
Requires:       mesa-libEGL
Requires:       mesa-libGLES
Requires:       librsvg2
Requires:       pciutils
Requires:       wl-clipboard
Requires:       playerctl
Requires:       brightnessctl
Requires:       grim
Requires:       slurp
Requires:       pipewire-pulseaudio
Requires:       wireplumber
Requires:       NetworkManager
Requires:       bluez
Requires:       curl
Requires:       zip
Requires:       unzip
Requires:       bsdtar
Requires:       polkit
Requires:       xdg-desktop-portal-gtk
Requires:       udisks2
Requires:       rsms-inter-fonts
Requires:       google-noto-sans-fonts
Requires:       google-noto-sans-cjk-fonts
Requires:       google-noto-color-emoji-fonts
Requires:       google-noto-sans-devanagari-fonts
Requires:       google-noto-sans-hebrew-fonts
Requires:       papirus-icon-theme
Requires:       adwaita-icon-theme
Requires:       adwaita-cursor-theme

%description
A Wayland desktop with its own compositor, a menu bar, a Dock with window
previews, All Apps, Finder, Terminal, Control Center, notifications, Stage
Manager and system settings. Choose "PearUI" at the login screen.

%prep
%autosetup -n pearui-%{version}

%build
cd linux
cargo build --release --workspace

%install
sh linux/packaging/stage.sh %{buildroot}

%files
%license LICENSE
%{_bindir}/pear-*
%{_bindir}/pearui-session
%{_bindir}/pearui-boot-setup
%{_datadir}/plymouth/themes/pearui/
%{_prefix}/lib/pearui/
%{_datadir}/pearui/
%{_datadir}/fonts/pearui/
%{_datadir}/wayland-sessions/pearui.desktop
%{_datadir}/doc/pearui/

%changelog
* Mon Dec 22 2025 PearUI <https://github.com/guruswarupa/PearUI> - 0.0.0-1
- Packaged by the release workflow.
