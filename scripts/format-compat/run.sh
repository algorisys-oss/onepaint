#!/usr/bin/env bash
# Open and re-save happypaint's files with onepaint, then let happypaint's own
# reader compare them (check.ts). Needs bun and ../happypaint.
set -euo pipefail
cd "$(dirname "$0")/../.."
hp=../happypaint
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir "$work/in" "$work/out"
cp "$hp"/samples/examples/*.happypaint "$hp"/docs/testing/format-corpus-*/corpus/*.happypaint "$work/in/"
bun scripts/format-compat/check.ts make "$work/in"
cargo run -q -p onepaint-formats --example resave -j 2 -- "$work/in" "$work/out"
bun scripts/format-compat/check.ts compare "$work/in" "$work/out"
