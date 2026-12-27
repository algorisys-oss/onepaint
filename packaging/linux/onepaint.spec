# Built by packaging/linux/package.sh, which passes `ver` and `tree` (the
# files as they are installed). Nothing is compiled here.
Name:           onepaint
Version:        %{ver}
Release:        1
Summary:        Native painting app
License:        AGPL-3.0-only
URL:            https://github.com/algorisys-oss/onepaint
# Loaded when the app starts, so rpmbuild cannot see them.
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libvulkan.so.1()(64bit)

%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

%description
A painting app with natural-media brushes, vector layers, comic panels,
animation and PSD support.

%install
cp -a %{tree}/. %{buildroot}/

%files
/usr/bin/onepaint
/usr/share/applications/onepaint.desktop
/usr/share/mime/packages/onepaint.xml
/usr/share/icons/hicolor/*/apps/onepaint.png
/usr/share/onepaint
/usr/share/doc/onepaint
