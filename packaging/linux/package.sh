#!/usr/bin/env bash
# Package a built onepaint for Linux: AppImage, .deb and .rpm.
#
#   packaging/linux/package.sh BINARY VERSION OUT
#
# Needs dpkg-dev, rpm (rpmbuild), squashfs-tools and curl. Build on the oldest
# system to support: the packages ask for the libraries found here.
#
# /usr/share/onepaint/package says which package a copy came from, so that it
# updates with the same kind (apps/onepaint/src/update.rs).
set -euo pipefail

[[ $# == 3 ]] || { sed -n '2,6p' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
binary=$(realpath "$1") version=$2
mkdir -p "$3"; out=$(realpath "$3")
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
name="onepaint-$version-linux-x86_64"
# 1.0.0-rc.1 sorts before 1.0.0 only as 1.0.0~rc.1.
pkgver=${version/-/\~}

# The AppImage runtime: small, static, needs no libfuse2.
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

# The files every package installs.
tree() { # DIR KIND
  local d=$1 size
  install -Dm755 "$binary" "$d/usr/bin/onepaint"
  install -Dm644 "$here/onepaint.desktop" "$d/usr/share/applications/onepaint.desktop"
  install -Dm644 "$here/onepaint-mime.xml" "$d/usr/share/mime/packages/onepaint.xml"
  for size in 32 48 64 128 256 512; do
    install -Dm644 "$root/packaging/icons/onepaint-$size.png" "$d/usr/share/icons/hicolor/${size}x$size/apps/onepaint.png"
  done
  install -Dm644 "$root/LICENSE" "$d/usr/share/doc/onepaint/copyright"
  install -Dm644 "$root/THIRD_PARTY_NOTICES.md" "$d/usr/share/doc/onepaint/THIRD_PARTY_NOTICES.md"
  install -d "$d/usr/share/onepaint"
  printf '%s\n' "$2" > "$d/usr/share/onepaint/package"
  chmod 644 "$d/usr/share/onepaint/package"
}

deb() {
  local d="$work/deb" libs
  tree "$d" deb
  mkdir -p "$work/shlibs/debian"; : > "$work/shlibs/debian/control"
  libs=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$binary" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
  [[ -n "$libs" ]] || { echo "package: no library dependencies found" >&2; exit 1; }
  mkdir -p "$d/DEBIAN"
  # After $libs: loaded when the app starts, so dpkg-shlibdeps cannot see them.
  cat > "$d/DEBIAN/control" <<EOF
Package: onepaint
Version: $pkgver
Architecture: amd64
Maintainer: Algorisys <algorisys-oss@users.noreply.github.com>
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: $libs, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libx11-6, libxcursor1, libxi6, libvulkan1
Section: graphics
Priority: optional
Homepage: https://github.com/algorisys-oss/onepaint
Description: Native painting app
 A painting app with natural-media brushes, vector layers, comic panels,
 animation and PSD support.
EOF
  # xz: every dpkg can read it.
  dpkg-deb --root-owner-group -Zxz --build "$d" "$out/$name.deb" >/dev/null
}

rpm_() {
  tree "$work/rpm" rpm
  rpmbuild -bb --quiet --target x86_64 --define "_topdir $work/rpmbuild" --define "ver $pkgver" --define "tree $work/rpm" "$here/onepaint.spec"
  cp "$work"/rpmbuild/RPMS/x86_64/onepaint-*.rpm "$out/$name.rpm"
}

appimage() {
  local d="$work/onepaint.AppDir"
  tree "$d" appimage
  ln -s usr/bin/onepaint "$d/AppRun"
  cp "$here/onepaint.desktop" "$d/onepaint.desktop"
  cp "$root/packaging/icons/onepaint-256.png" "$d/onepaint.png"
  ln -s onepaint.png "$d/.DirIcon"
  curl -fsSL --retry 3 -o "$work/runtime" "$RUNTIME_URL"
  echo "$RUNTIME_SHA  $work/runtime" | sha256sum -c --quiet
  # An AppImage is the runtime with a squashfs image after it.
  mksquashfs "$d" "$work/fs" -root-owned -noappend -comp zstd -quiet -no-progress
  cat "$work/runtime" "$work/fs" > "$out/$name.AppImage"
  chmod 755 "$out/$name.AppImage"
}

deb; rpm_; appimage
ls -l "$out/$name".{deb,rpm,AppImage}
