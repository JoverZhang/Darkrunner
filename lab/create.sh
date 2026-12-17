#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
umask 077
podman info --format json | jq -e '.host.security | .rootless and .seccompEnabled' >/dev/null
state="${XDG_STATE_HOME:-$HOME/.local/state}/darkrunner/lab"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/darkrunner/lab"
mkdir -p "$state"
for app in wechat qq; do
  name="dr-lab-$app"
  port=18081
  if [[ $app == qq ]]; then port=18082; fi
  version=$(jq -er --arg a "$app" '.[$a].version' clients.lock.json)
  image=$(podman image inspect --format '{{.Id}}' "localhost/dr-$app:$version")
  built=$(<"$cache/$app.id")
  if [[ ${built#sha256:} != "${image#sha256:}" ]]; then
    echo "FAIL $app image has changed since the last build" >&2
    exit 1
  fi
  if podman container exists "$name"; then
    current=$(podman container inspect --format '{{.Image}}' "$name")
    if [[ ${current#sha256:} != "${image#sha256:}" ]]; then
      echo "BLOCKED $app existing container uses a different image" >&2
      exit 2
    fi
    continue
  fi
  dir="$state/$app"
  if [[ ! -d $dir ]]; then
    mkdir "$dir"
    openssl rand -hex 32 > "$dir/pass"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
      -days 365 -subj "/CN=$name" -addext 'subjectAltName=IP:127.0.0.1' \
      -out "$dir/crt" -keyout "$dir/key"
  fi
  mounts=()
  for item in pass crt key; do
    test -s "$dir/$item"
    podman secret create --ignore "$name-$item" "$dir/$item" >/dev/null
    mounts+=(--secret "$name-$item,target=desk.$item,uid=1000,gid=1000,mode=0400")
  done
  podman volume create --ignore --uid 1000 --gid 1000 "$name-home" >/dev/null
  podman create --pull=never --name "$name" --init --user 1000:1000 \
    --security-opt=no-new-privileges --log-driver=none \
    --network=pasta --publish "127.0.0.1:$port:8080/tcp" --shm-size=1g \
    --volume "$name-home:/home/ubuntu" --env-file selkies.env \
    "${mounts[@]}" "$image"
done
