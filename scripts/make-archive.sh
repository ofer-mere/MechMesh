#!/usr/bin/env bash
# Make the archive for Linux: the mechmesh program, the app, the core library, the helper for Python parts, the examples.
#
# Use, on Linux, after `cargo build --release --locked -p mechmesh` and `npm ci`, `npm run setup`, `npm run build` in app/:
#   bash scripts/program-licences.sh > licences.txt
#   bash scripts/make-archive.sh <the mechmesh program> <licences.txt> <folder for the archive>
# Prints the path of the archive. It needs nothing that is not there already: the app is the folder of Electron itself with
# our files in it.
set -euo pipefail
program=$(realpath "$1"); licences=$(realpath "$2"); mkdir -p "$3"; out=$(realpath "$3")
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# The oldest system that we promise is Ubuntu 22.04, with version 2.35 of the C library.
NEWEST=2.35
needs() { grep -a -o 'GLIBC_2\.[0-9.]*[0-9]' "$1" | sed 's/GLIBC_//' | sort -uV | tail -n 1; }
electron=app/node_modules/electron/dist
for file in "$program" $electron/electron $electron/*.so*; do
  need=$(needs "$file")
  [ -n "$need" ] || { echo "make-archive.sh: $file is not for Linux" >&2; exit 1; }
  echo "make-archive.sh: $(basename "$file") needs version $need of the C library" >&2
  if [ "$(printf '%s\n' "$need" $NEWEST | sort -V | tail -n 1)" != $NEWEST ]; then
    echo "make-archive.sh: that is newer than $NEWEST. Build on Ubuntu 22.04 or on something as old." >&2; exit 1
  fi
done

version=$("$program" --version | cut -d ' ' -f 2)
name=mechmesh-$version-linux-x64
work=$(mktemp -d "$out/making.XXXXXX"); trap 'rm -rf "$work"' EXIT
to=$work/$name; mkdir "$to"

install -m 755 "$program" "$to/mechmesh"
cp -r library examples LICENSE NOTICE "$to/"
mkdir "$to/python" && cp -r python/mechmesh python/run_part.py python/README.md "$to/python/"
cp docs/release/README.md "$to/README.md"
mkdir "$to/licences" && cp "$licences" "$to/licences/mechmesh-program.txt" && cp app/THIRD-PARTY.md "$to/licences/app.md"
# The licence text of every package that the app uses when it runs.
(cd app && npm ls --omit=dev --all --parseable) | tail -n +2 | sort -u | while read -r package; do
  text=$(find "$package" -maxdepth 1 -type f -iname 'licen[cs]e*' | head -n 1)
  printf '\n==== %s\n' "${package##*/node_modules/}"
  if [ -n "$text" ]; then cat "$text"; else
    # Some packages bring no text. Then we give what they say about it, and stop if they say nothing.
    node -e 'const p = require(process.argv[1] + "/package.json"); if (!p.license) process.exit(1); console.log("This package brings no licence text. Its package.json says:", JSON.stringify({ license: p.license, author: p.author, repository: p.repository }))' "$package"
  fi
done > "$to/licences/app-packages.txt"

cp -r $electron "$to/app"
mv "$to/app/electron" "$to/app/mechmesh-app"
rm -f "$to/app/resources/default_app.asar"
ours=$to/app/resources/app; mkdir "$ours"
cp -r app/package.json app/dist app/fixtures app/prepared "$ours/"
# The checks of the answers use small helpers of one package at run time.
mkdir -p "$ours/node_modules/ajv/dist" && cp app/node_modules/ajv/{package.json,LICENSE} "$ours/node_modules/ajv/" && cp -r app/node_modules/ajv/dist/runtime "$ours/node_modules/ajv/dist/"
ln -s app/mechmesh-app "$to/mechmesh-app"
find "$to" \( -name __pycache__ -o -name '*.map' \) -prune -exec rm -rf {} +
chmod -R u+rwX,go+rX,go-w "$to"

tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"
