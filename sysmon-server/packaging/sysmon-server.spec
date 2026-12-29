Name:           sysmon-server
Version:        1.0.0
Release:        1%{?dist}
Summary:        SysMon Server by KUMO - Nintendo 3DS Hardware Companion
License:        MIT
BuildRequires:  gtk3-devel
Requires:       libayatana-appindicator3.so.1()(64bit)

%description
Background telemetry server, gamepad driver, and macro executor for SysMon by KUMO (Nintendo 3DS).

%build
# Pre-compiled outside of rpmbuild

%install
install -D -m 0755 %{_topdir}/../target/release/sysmon-server %{buildroot}/%{_bindir}/sysmon-server
install -D -m 0644 %{_topdir}/../packaging/sysmon-server.desktop %{buildroot}/%{_datadir}/applications/sysmon-server.desktop
install -D -m 0644 %{_topdir}/../packaging/99-sysmon-uinput.rules %{buildroot}/%{_prefix}/lib/udev/rules.d/99-sysmon-uinput.rules
install -D -m 0644 %{_topdir}/../packaging/sysmon-uinput.conf %{buildroot}/%{_prefix}/lib/modules-load.d/sysmon-uinput.conf
install -D -m 0644 %{_topdir}/../../sysmon-3ds/icon.png %{buildroot}/%{_datadir}/icons/hicolor/48x48/apps/sysmon-server.png

%files
%{_bindir}/sysmon-server
%{_datadir}/applications/sysmon-server.desktop
%{_prefix}/lib/udev/rules.d/99-sysmon-uinput.rules
%{_prefix}/lib/modules-load.d/sysmon-uinput.conf
%{_datadir}/icons/hicolor/48x48/apps/sysmon-server.png
