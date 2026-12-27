#!/bin/bash
# How long do the questions of the app take? Starts the program 20 times for each question, writes the middle and the
# largest time, and ends with 1 if a middle is above its limit.
#
#   scripts/measure-edit.sh <program> <work folder>
#
# <program> is mechmesh, built for release. A project with 300 parts and 240 cables is written into the work folder.
# Run it from the root of the repository, and with nothing else at work on the PC. A time is that of a whole start:
# the shell starts the program, and the program reads all files and writes its answer.
set -u
if [ $# != 2 ]; then
  sed -n '2,9p' "$0" >&2
  exit 2
fi
program=$1
work=$2
starts=20
unset MECHMESH_CORE MECHMESH_SOURCES
mkdir -p "$work/parts-300" || exit 2

# 60 switches, and 4 sensors with a network cable on each of them.
big="$work/parts-300/project.yaml"
{
  printf 'format: 1\nkind: project\nname: parts-300\nlibraries: { lib: core }\nworld: { start: "2026-06-01T10:00:00Z", seed: 1 }\n'
  printf 'bodies: { base: { motion: fixed } }\ncomponents:\n'
  for ((g = 1; g <= 60; g++)); do
    printf '  switch%d: { type: lib/ethernet-switch, body: base }\n' "$g"
    for n in 1 2 3 4; do
      printf '  lidar%d_%d: { type: lib/ethernet-lidar, body: base, ports: { eth: { address: 10.0.%d.%d/24 } } }\n' "$g" "$n" "$g" "$n"
    done
  done
  printf 'links:\n'
  for ((g = 1; g <= 60; g++)); do
    for n in 1 2 3 4; do
      printf '  cable%d_%d: { cable: lib/ethernet-cable, ports: [switch%d.p%d, lidar%d_%d.eth] }\n' "$g" "$n" "$g" "$n" "$g" "$n"
    done
  done
} > "$big"

is_slow=0

# Runs before each start and is not counted: an edit must find the file as it was, or it has nothing to write.
prepare() { :; }

# measure <what> <limit in ms> <arguments of the program>
measure() {
  local what=$1 limit=$2 times=() sorted before after code i middle largest word
  shift 2
  for ((i = 0; i < starts; i++)); do
    prepare
    before=$EPOCHREALTIME
    "$program" "$@" > "$work/answer.json" 2> "$work/errors.txt"
    code=$?
    after=$EPOCHREALTIME
    if [ $code != 0 ]; then
      echo "$what: the program ended with $code: $(cat "$work/errors.txt") $(head -c 300 "$work/answer.json")" >&2
      exit 2
    fi
    times+=($((${after/./} - ${before/./})))
  done
  mapfile -t sorted < <(printf '%s\n' "${times[@]}" | sort -n)
  # The upper one of the two in the middle.
  middle=$((sorted[starts / 2] / 1000))
  largest=$((sorted[starts - 1] / 1000))
  word="holds"
  if [ $middle -gt "$limit" ]; then
    word="TOO SLOW"
    is_slow=1
  fi
  printf '%-32s middle %5d ms   largest %5d ms   limit %5d ms   %s\n' "$what" $middle $largest "$limit" "$word"
}

echo "$("$program" --version), $starts starts each"
measure "fits, ground robot" 250 fits examples/ground-robot computer.uart1
measure "fits, 300 parts" 600 fits "$work/parts-300" switch1.p5
measure "view with values, ground robot" 250 view examples/ground-robot
# The edits work on copies. They are measured as the app sends them, with an answer in JSON.
mkdir -p "$work/ground-robot" "$work/edit-300"
prepare() { cp examples/ground-robot/project.yaml "$work/ground-robot/project.yaml"; rm -f "$work/ground-robot/project.layout.yaml"; cp "$big" "$work/edit-300/project.yaml"; }
measure "edit, one set, ground robot" 350 edit "$work/ground-robot" --json set gps.uart baud 9600
measure "edit, one set, 300 parts" 900 edit "$work/edit-300" --json set lidar7_2 label Left
measure "edit, one place, ground robot" 100 edit "$work/ground-robot" --json place gps 360 120
exit $is_slow
