#!/usr/bin/env bash
# Print the licence texts of all code of others that is built into the mechmesh program.
# Needs cargo, and the sources that a build has fetched already. Stops if one of them brings no licence text.
#
# Use: bash scripts/program-licences.sh > program-licences.txt
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
sources="${CARGO_HOME:-$HOME/.cargo}/registry/src"
echo "The mechmesh program holds code of these packages. Each stands under the licence that follows its name."
cargo tree --locked --package mechmesh --edges normal --prefix none --format '{p}|{l}' | grep -v "($PWD" | sed 's/ (\*)$//; s/ (proc-macro)//' | sort -u |
while IFS='|' read -r package licence; do
  read -r name version <<<"$package"
  folder=$(find "$sources" -mindepth 2 -maxdepth 2 -type d -name "$name-${version#v}" | head -n 1)
  texts=$(find "${folder:?no source of $package}" -maxdepth 1 -type f \( -iname 'licen[cs]e*' -o -iname 'copying*' -o -iname 'notice*' -o -iname 'unlicense*' \) | sort)
  [ -n "$texts" ] || { echo "$package has no licence text" >&2; exit 1; }
  printf '\n==== %s %s (%s)\n' "$name" "${version#v}" "$licence"
  while read -r text; do printf -- '---- %s\n' "$(basename "$text")"; cat "$text"; echo; done <<<"$texts"
done
