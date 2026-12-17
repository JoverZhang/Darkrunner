#!/bin/sh
# Run inside the container. Inspect window metadata only, never pixels or input.
set -eu
export LC_ALL=C
app=$1
package=$2
version=$3
digest=$4

test "$(dpkg-query -W -f='${Version}' "$package")" = "$version"
test "$(id -u)" = 1000
test "$(awk '/^Seccomp:/ {print $2}' /proc/1/status)" = 2
base=$(awk '/^Seccomp_filters:/ {print $2}' /proc/1/status)
check_restrictions() {
  awk -v role="$2" -v base="$base" '
    /^NSpid:/ {nested = NF > 2}
    /^CapEff:/ {empty = $2 ~ /^0+$/}
    /^NoNewPrivs:/ {nnp = $2 == 1}
    /^Seccomp:/ {active = $2 == 2}
    /^Seccomp_filters:/ {extra = $2 > base}
    END {exit !(empty && nnp && active && (role == "main" || (nested && extra)))}
  ' "$1/status"
}

set -- /tmp/.X11-unix/X*
export DISPLAY=:${1##*/X}
visible=false
for id in $(xprop -root _NET_CLIENT_LIST | grep -o '0x[0-9a-f]*'); do
  xprop -id "$id" WM_CLASS | grep -q "= \"$app\"," || continue
  xwininfo -id "$id" | grep -q 'Map State: IsViewable' || continue
  # Both login windows publish identical minimum and maximum sizes.
  # A maximized frame can leave their controls out of place.
  hints=$(xprop -id "$id" WM_NORMAL_HINTS _NET_WM_STATE)
  if printf '%s\n' "$hints" | awk '
    /minimum size:/ {min = $5 "x" $7}
    /maximum size:/ {max = $5 "x" $7}
    /_NET_WM_STATE_MAXIMIZED_/ {maximized = 1}
    END {exit !(maximized && min != "" && min == max)}
  '; then
    echo "FAIL $app fixed-size window is maximized"
    exit 1
  fi
  pid=$(xprop -id "$id" _NET_WM_PID | awk '{print $3}')
  test "$(readlink /proc/"$pid"/exe)" = "$(readlink -f "/usr/bin/$app")"
  test "$(sha256sum /proc/"$pid"/exe | cut -d' ' -f1)" = "$digest"
  check_restrictions "/proc/$pid" main
  visible=true
done
test "$visible" = true
echo "PASS $app $version visible window, running executable and main process restrictions"

# A zygote alone cannot establish that a renderer is confined.
renderer=false
for p in /proc/[0-9]*; do
  exe=$(readlink "$p/exe") || continue
  case "$exe" in /opt/wechat/wechat|/opt/wechat/RadiumWMPF/runtime/WeChatAppEx|/opt/QQ/qq) ;; *) continue ;; esac
  if tr '\000' '\n' < "$p/cmdline" | grep -Eq '^--(no-sandbox|single-process|disable-seccomp-filter-sandbox|disable-namespace-sandbox)(=|$)'; then
    exit 1
  fi
  # A forked renderer can retain its zygote argv. Check for a compositor
  # thread, a nested PID namespace, no capabilities and an extra filter.
  if ! grep -Eqsx 'Compositor|CrRendererMain' "$p"/task/*/comm &&
     ! tr '\000' '\n' < "$p/cmdline" | grep -qx -- '--type=renderer'; then
    continue
  fi
  check_restrictions "$p" renderer
  renderer=true
done
if ! "$renderer"; then
  echo "BLOCKED $app renderer sandbox not observable"
  exit 78
fi
echo "PASS $app sandbox evidence for a running compositor"
