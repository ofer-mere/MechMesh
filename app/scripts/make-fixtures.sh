#!/usr/bin/env bash
# Write every folder of app/fixtures/ again, with the mechmesh program:
#   bash app/scripts/make-fixtures.sh path/to/mechmesh
# Afterwards `git diff app/fixtures` shows what the program says differently now.
set -euo pipefail
[ $# = 1 ] || { echo "make-fixtures.sh: name the mechmesh program, for example target/debug/mechmesh" >&2; exit 2; }
program="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
[ -x "$program" ] || { echo "make-fixtures.sh: $1 is no program" >&2; exit 2; }
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$here/env.sh"
unset MECHMESH_CORE MECHMESH_SOURCES
# The answers name their files from the folder of the repository on.
cd "$here/../.."
answer="$TEMP/fixture-$$.json"
trap 'rm -f "$answer"' EXIT
made=" "

one() {   # name of the fixture, project
  "$program" view --core library "$2" > "$answer"
  node app/scripts/split-fixture.mjs "$answer" "app/fixtures/$1"
  made="$made$1 "
}

for p in ground-robot arm team draft4; do one $p examples/$p; done
for b in 01-duplicate-key 09-baud-mismatch 10-same-node-id 11-wrong-port-kind 12-motion-source 14-ip-through-switch 15-event-path \
         55-shared-pins 118-nobody-moves-the-robot 141-variant-sets-a-wrong-speed 157-assembly-without-this-port; do
  one broken-$b examples/broken/$b.yaml
done
one remote-rover app/samples/remote-rover

# A fixture that nobody writes would grow old without a word.
for folder in app/fixtures/*/; do
  name="$(basename "$folder")"
  case "$made" in *" $name "*) ;; *) echo "make-fixtures.sh: app/fixtures/$name is not in this script" >&2; exit 1 ;; esac
done
