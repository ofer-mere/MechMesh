#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Rule tests for the library beside the board's kernel. No kernel and no special right is needed.
#
#   bash board/beside/tests/run.sh <built library>   every case; ends with 1 if one failed
#   bash board/beside/tests/run.sh --controls        do the cases catch the faults of controls.txt? Ends with 1 if not
#
# To build the library alone:
#   gcc -std=gnu11 -O2 -shared -fPIC -o /tmp/noise.so board/beside/noise.c -ldl
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
[ $# = 1 ] || { echo "use: run.sh <built library>, or run.sh --controls" >&2; exit 3; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/home"
flags=(-std=gnu11 -O2 -Wall -Wextra -Werror)
gcc "${flags[@]}" -o "$work/cases" "$here/cases.c"

if [ "$1" != --controls ]; then
  # The loader takes no path with a space or a colon in it, so the library is copied.
  cp -- "$1" "$work/noise.so"
  "$work/cases" "$work/noise.so" "$work/home"
  exit
fi

bad=0
wrong() { # <number>: the output of all cases with that library
  gcc "${flags[@]}" -shared -fPIC -DWRONG="$1" -o "$work/wrong$1.so" "$here/wrong.c"
  "$work/cases" "$work/wrong$1.so" "$work/home" > "$work/$1.txt" || [ $? = 1 ]
}
wrong 0
if grep -q '^FAILED' "$work/0.txt"; then echo "FAILED 0: the library without a fault must pass every case"; grep -A2 '^FAILED' "$work/0.txt"; bad=1
else echo "ok     0: the library without a fault passes: $(tail -1 "$work/0.txt")"; fi
while IFS='|' read -r number what case; do
  [[ $number == \#* ]] && continue
  [ -f "$work/$number.txt" ] || wrong "$number"
  if grep -qF "FAILED $case" "$work/$number.txt"; then echo "ok     $number: $what: caught by: $case"
  else echo "FAILED $number: $what: not caught by: $case"; bad=1; fi
done < "$here/controls.txt"
# A case that no fault can make fail checks nothing.
while read -r case; do
  grep -qxF "FAILED $case" "$work"/[1-9]*.txt || { echo "FAILED no control makes this case fail: $case"; bad=1; }
done < <(sed -n 's/^ok     //p' "$work/0.txt")
[ $bad = 0 ] && echo "every control was caught, and every case was seen to fail"
exit $bad
