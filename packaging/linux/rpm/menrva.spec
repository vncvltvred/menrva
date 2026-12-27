# Native RPM from a verified, architecture-specific upstream Menrva release payload.
# artifact_version/arch and package_version are checked by build.py before rpmbuild.
%global debug_package %{nil}
%global __provides_exclude_from ^%{_libdir}/menrva/libprocraft_web_view[.]so$
Name: menrva
Version: %{package_version}
Release: 1%{?dist}
Summary: Painting, drawing and sketching studio
License: MIT OR Apache-2.0
URL: https://github.com/vncvltvred/procraft-munsell
Source0: menrva-%{artifact_version}-linux-%{artifact_arch}.tar.gz
ExclusiveArch: x86_64 aarch64

# Window/GPU interfaces loaded by name, not visible to ELF Requires generators.
# Use native RPM SONAME capabilities on Fedora and openSUSE rather than guessing
# interchangeable distro package names. Normal ELF dependency generation remains on.
Requires: libwayland-client.so.0()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libxcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libvulkan.so.1()(64bit)
Requires: libdbus-1.so.3()(64bit)
Requires: /usr/bin/zenity
Requires: /usr/bin/xdg-open
Recommends: libEGL.so.1()(64bit)
Recommends: /usr/bin/ffmpeg
Recommends: /usr/bin/pdftoppm
Recommends: menrva-webview%{?_isa} = %{version}-%{release}

%description
Menrva is a drawing and painting studio with layers, animation and scientific
color and material studies. Includes the legacy artwork MIME format without
taking over another application's executable or desktop file.

%package webview
Summary: Optional WebKitGTK web-panel adapter for Menrva
Requires: menrva%{?_isa} = %{version}-%{release}
%description webview
Optional web panel adapter, loaded from Menrva's private native library path.
A restart is needed after installing it into an already running application.

%prep
%setup -q -n menrva-%{artifact_version}-linux-%{artifact_arch}

%build
# The compiled payload is built and version-verified by the release build.
# Do not run an untrusted payload during rpmbuild.

%install
install -Dm755 bin/menrva %{buildroot}%{_bindir}/menrva
install -Dm755 lib/procraft/libprocraft_web_view.so %{buildroot}%{_libdir}/menrva/libprocraft_web_view.so
install -Dm644 share/applications/procraft.desktop %{buildroot}%{_datadir}/applications/hex.vncvltvred.menrva.desktop
sed -i 's/^Exec=menrva /Exec=env MENRVA_WINDOW_FLAVOUR=modern menrva /;s/^StartupWMClass=.*/StartupWMClass=hex.vncvltvred.menrva/' %{buildroot}%{_datadir}/applications/hex.vncvltvred.menrva.desktop
if [ -f share/doc/procraft/hex.vncvltvred.menrva.metainfo.xml ]; then
    install -Dm644 share/doc/procraft/hex.vncvltvred.menrva.metainfo.xml %{buildroot}%{_datadir}/metainfo/hex.vncvltvred.menrva.metainfo.xml
    printf "%s\n" "%{_datadir}/metainfo/hex.vncvltvred.menrva.metainfo.xml" > appstream-files
else
    : > appstream-files
fi
install -Dm644 share/mime/packages/procraft.xml %{buildroot}%{_datadir}/mime/packages/hex.vncvltvred.menrva.xml
for edge in 16 24 32 48 64 128 256 512; do
    install -Dm644 share/icons/hicolor/${edge}x${edge}/apps/menrva.png %{buildroot}%{_datadir}/icons/hicolor/${edge}x${edge}/apps/menrva.png
done
for file in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do
    install -Dm644 share/doc/procraft/$file %{buildroot}%{_licensedir}/menrva/$file
done
mkdir -p %{buildroot}%{_docdir}/menrva
cp -a share/doc/procraft/papirus %{buildroot}%{_docdir}/menrva/

%files -f appstream-files
%{_bindir}/menrva
%{_datadir}/applications/hex.vncvltvred.menrva.desktop
%{_datadir}/mime/packages/hex.vncvltvred.menrva.xml
%{_datadir}/icons/hicolor/*/apps/menrva.png
%license %{_licensedir}/menrva/
%doc %{_docdir}/menrva/

%files webview
%dir %{_libdir}/menrva
%{_libdir}/menrva/libprocraft_web_view.so
