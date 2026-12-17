#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
umask 077
test "$(podman info --format '{{.Host.Security.Rootless}}')" = true
cache="${XDG_CACHE_HOME:-$HOME/.cache}/darkrunner/lab"
python3 -I -B fetch.py "$cache"
base=$(jq -er '.base' clients.lock.json)
snapshot=$(jq -er '.ubuntu_snapshot' clients.lock.json)
platform=$(jq -er '.platform' clients.lock.json)
for app in wechat qq; do
  read -r package version checksum < <(
    jq -er --arg a "$app" '.[$a] | [.package,.version,.sha256] | @tsv' clients.lock.json
  )
  podman build --format docker --platform "$platform" --pull=missing --iidfile "$cache/$app.id" \
    --build-arg SNAPSHOT="$snapshot" --build-arg BASE="$base" --build-arg APP="$app" \
    --build-arg PACKAGE="$package" --build-arg VERSION="$version" \
    --build-arg SHA256="$checksum" -t "localhost/dr-$app:$version" \
    -f "$PWD/Dockerfile" "$cache/$app"
  podman run --rm --pull=never --network=none --entrypoint=/usr/bin/dpkg-query \
    "$(<"$cache/$app.id")" -W -f='${binary:Package}\t${Version}\n' > "$cache/$app.packages"
done
