#!/usr/bin/env bash
# Inspect fixed lab volumes in a short-lived, offline copy of the pinned base.
set -euo pipefail
cd "$(dirname "$0")"
if [[ $# -gt 1 || ( $# -eq 1 && ${1-} != --schema ) ]]; then
  echo "Usage: bash lab/storage.sh [--schema]" >&2
  exit 1
fi
test "$(podman info --format '{{.Host.Security.Rootless}}')" = true
base=$(jq -er '.base' clients.lock.json)
result=0
for app in wechat qq; do
  name="dr-lab-$app"
  volume="$name-home"
  if ! podman container inspect "$name" | jq -e --arg volume "$volume" '
    .[0].Mounts | any(.Type == "volume" and .Name == $volume and .Destination == "/home/ubuntu")
  ' >/dev/null || ! podman volume exists "$volume"; then
    echo "BLOCKED $app lab volume unavailable" >&2
    result=2
    continue
  fi
  code=0
  timeout -k 5 45 podman run --rm --pull=never --user 1000:1000 --network=none \
    --read-only --read-only-tmpfs=false --security-opt=no-new-privileges --cap-drop=all \
    --log-driver=none --volume "$volume:/source:ro,nosuid,nodev,noexec,nocopy" \
    --entrypoint /usr/bin/python3 -i "$base" -I -B - "$app" "$@" <storage.py || code=$?
  if (( code != 0 )); then
    if (( code != 2 )); then echo "BLOCKED $app storage inspection incomplete" >&2; fi
    result=2
  fi
done
exit "$result"
