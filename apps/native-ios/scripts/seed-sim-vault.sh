#!/bin/bash
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
container=$(xcrun simctl get_app_container "${1:?Usage: seed-sim-vault.sh <udid>}" build.mycelium.datalith.native data)
vault="$container/Documents/Datalith Docs"
mkdir -p "$vault"
rsync -a --exclude='.datalith' "$app/../../docs/vault/" "$vault/"
chmod -R u+rwX "$vault"
printf '%s\n' "$vault"
