#!/usr/bin/env bash
# Write app/fixtures/ again from the reference checker. Needs Docker and the container robolab-formats
# (Python with jsonschema and pyyaml, design/formats mounted at /work).
set -euo pipefail
export MSYS_NO_PATHCONV=1
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
app="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && { pwd -W 2>/dev/null || pwd; })"
box=robolab-formats

one() {   # name of the fixture, project file in the container, name to show
  docker exec -w /work -e PYTHONHASHSEED=0 $box python -B tools/reference/view_dump.py "$2" --shown-as "$3" > "$TEMP/$1.json"
  node "$app/scripts/split-fixture.mjs" "$TEMP/$1.json" "$app/fixtures/$1"
}

for p in ground-robot arm team draft4; do one $p examples/$p "examples/$p/project.yaml"; done
for b in 01-duplicate-key 09-baud-mismatch 10-same-node-id 11-wrong-port-kind 12-motion-source 14-ip-through-switch 15-event-path \
         55-shared-pins 118-nobody-moves-the-robot 141-variant-sets-a-wrong-speed 157-assembly-without-this-port; do
  one broken-$b examples/broken/$b.yaml "examples/broken/$b.yaml"
done
docker exec $box mkdir -p /tmp/a1
docker cp "$app/samples/." $box:/tmp/a1/
one remote-rover /tmp/a1/remote-rover "app/samples/remote-rover/project.yaml"
