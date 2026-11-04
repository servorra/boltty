Name:           boltty
Version:        0.3.3
Release:        1%{?dist}
Summary:        GPU-rendered terminal for coding agents
License:        MIT OR Apache-2.0
URL:            https://git.servorra.com/servorra/boltty
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  cargo
BuildRequires:  rust
Provides:       bundled(crate(boltty-vt)) = 0.26.0
Provides:       bundled(crate(boltty-vte)) = 0.15.0

%description
Boltty is a GPU-rendered terminal with tabs, split panes, and a local socket
API for coding agents.

%prep
%setup -q

%build
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=8
cargo build --release --locked --offline -p boltty -j 8

%install
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/boltty" %{buildroot}%{_bindir}/boltty
install -Dm644 packaging/linux/boltty.desktop %{buildroot}%{_datadir}/applications/boltty.desktop
install -Dm644 packaging/linux/com.servorra.Boltty.metainfo.xml %{buildroot}%{_metainfodir}/com.servorra.Boltty.metainfo.xml
install -Dm644 packaging/linux/com.servorra.Boltty.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/com.servorra.Boltty.svg
install -Dm644 packaging/linux/boltty.1 %{buildroot}%{_mandir}/man1/boltty.1

%files
%license LICENSE-MIT LICENSE-APACHE
%{_bindir}/boltty
%{_datadir}/applications/boltty.desktop
%{_metainfodir}/com.servorra.Boltty.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/com.servorra.Boltty.svg
%{_mandir}/man1/boltty.1*
