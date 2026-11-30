#!/usr/bin/env bash
# Make the key that signs onepaint's self-update downloads. Run once.
#
#   scripts/update-key.sh
#
# Needs minisign (apt install minisign / brew install minisign) and gh.
# It writes the public key to packaging/update-key.pub (commit it: builds
# check downloads against it), stores the secret key as the Actions secret
# ONEPAINT_UPDATE_KEY (the release job signs with it), and keeps a backup of
# the secret key in ~/.config/onepaint-release/. Keep that backup safe: with a
# new key, apps already installed refuse every later update until they are
# downloaded again by hand.
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "update-key: $*" >&2; exit 1; }
command -v minisign >/dev/null || die "minisign is not installed"
command -v gh >/dev/null || die "gh is not installed"
grep -q '^RW' packaging/update-key.pub 2>/dev/null && die "packaging/update-key.pub already has a key; replacing it strands installed apps"

backup="$HOME/.config/onepaint-release"
mkdir -p "$backup" && chmod 700 "$backup"
[[ -e "$backup/update.key" ]] && die "$backup/update.key exists; move it away first"

# -W: no password. The secret lives only in the Actions secret and the backup.
minisign -G -W -p packaging/update-key.pub -s "$backup/update.key" -c "onepaint update key"
chmod 600 "$backup/update.key"
gh secret set ONEPAINT_UPDATE_KEY < "$backup/update.key"

echo "Public key: packaging/update-key.pub (commit it)"
echo "Secret key: Actions secret ONEPAINT_UPDATE_KEY, backup in $backup/update.key"
