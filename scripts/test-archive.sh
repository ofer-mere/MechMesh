#!/usr/bin/env bash
# Test the archive like a person would: unpack it into a folder with a space in its name, open the app, run the examples.
# Use, on Linux, after `npm ci` in app/:  xvfb-run -a bash scripts/test-archive.sh <the archive>
set -euo pipefail
archive=$(realpath "$1")
cd "$(dirname "${BASH_SOURCE[0]}")/.."
place=$PWD/.cache/tmp/archive; rm -rf "$place"; mkdir -p "$place/my programs"
trap 'rm -rf "$place"' EXIT
tar -C "$place/my programs" -xzf "$archive"
export MECHMESH_ARCHIVE; MECHMESH_ARCHIVE=$(echo "$place/my programs"/mechmesh-*)
unset MECHMESH_BIN MECHMESH_CORE
cd app && npx playwright test tests/window/archive.spec.ts
