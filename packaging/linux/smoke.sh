#!/bin/sh
# Install the .deb or .rpm in a fresh container, check it and remove it.
#
#   packaging/linux/smoke.sh PACKAGE VERSION
#
# Run as root in a throwaway container: it installs and removes software.
set -eu
pkg=$1 version=$2
case "$pkg" in
  *.deb)
    kind=deb
    apt-get update -q >/dev/null
    apt-get install -y -q "$pkg" >/dev/null
    # What an update runs (apps/onepaint/src/update.rs).
    dpkg -i "$pkg" >/dev/null
    remove() { apt-get remove -y -q onepaint >/dev/null; } ;;
  *.rpm)
    kind=rpm
    if command -v dnf >/dev/null; then
      dnf install -y -q "$pkg"
    else
      zypper --non-interactive --no-gpg-checks install --allow-unsigned-rpm "$pkg" >/dev/null
    fi
    rpm -U --nosignature --replacepkgs "$pkg"
    remove() { rpm -e onepaint; } ;;
esac
[ "$(onepaint --version)" = "onepaint $version" ]
[ "$(cat /usr/share/onepaint/package)" = "$kind" ]
[ -f /usr/share/applications/onepaint.desktop ]
[ -f /usr/share/icons/hicolor/256x256/apps/onepaint.png ]
# Every library is found, the ones loaded at start too.
if ldd /usr/bin/onepaint | grep "not found"; then exit 1; fi
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libwayland-client.so.0 libX11.so.6 libXcursor.so.1 libXi.so.6 libvulkan.so.1; do
  ldconfig -p | grep -q "$lib" || { echo "missing $lib"; exit 1; }
done
remove
[ ! -e /usr/bin/onepaint ]
echo "smoke: $kind ok on $(. /etc/os-release; echo "$PRETTY_NAME")"
