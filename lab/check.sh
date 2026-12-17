#!/usr/bin/env bash
# Negative startup tests use no network, published ports or persistent volumes.
set -euo pipefail
cd "$(dirname "$0")"

result=0
cache="${XDG_CACHE_HOME:-$HOME/.cache}/darkrunner/lab"
for app in wechat qq; do
  name="dr-lab-$app"
  if [[ ! -s "$cache/$app.id" ]] || ! podman container exists "$name"; then
    echo "BLOCKED $app build record or container missing" >&2
    if ((result == 0)); then result=2; fi
    continue
  fi
  image=$(<"$cache/$app.id")
  ok=true
  for missing in pass crt key; do
    args=()
    for item in pass crt key; do
      if [[ $item != "$missing" ]]; then
        args+=(--secret "$name-$item,target=desk.$item,uid=1000,gid=1000,mode=0400")
      fi
    done
    status=0
    timeout -k 5 15 podman run --rm --network none --pull never --env-file selkies.env \
      "${args[@]}" "$image" >/dev/null 2>&1 || status=$?
    if ((status != 78)); then
      echo "FAIL $app: expected startup refusal without $missing, got exit $status" >&2
      result=1
      ok=false
    fi
  done
  if "$ok"; then echo "PASS $app refuses incomplete credentials"; fi
done

code=0
python3 -I -B check.py </dev/null || code=$?
if ((code == 1 || result == 0)); then result=$code; fi
exit "$result"
