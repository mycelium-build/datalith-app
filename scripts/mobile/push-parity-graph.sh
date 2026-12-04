#!/usr/bin/env bash
# Pushes the 120-node parity graph (fixtures/parity/vault-extra/parity/graph) to the Android
# device adb sees, for GraphPacingTest: /data/local/tmp/parity-graph, with spaces in names as `_`
# (UiAutomation's shell commands split on spaces).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
source="$root/fixtures/parity/vault-extra/parity/graph"
adb shell rm -rf /data/local/tmp/parity-graph
adb shell mkdir -p /data/local/tmp/parity-graph/nodes
adb push "$source/Graph.base" /data/local/tmp/parity-graph/Graph.base >/dev/null
for note in "$source"/nodes/*.md; do
  name="$(basename "$note")"
  adb push "$note" "/data/local/tmp/parity-graph/nodes/${name// /_}" >/dev/null
done
echo "pushed $(adb shell ls /data/local/tmp/parity-graph/nodes | wc -l | tr -d ' ') notes"
