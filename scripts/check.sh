#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work"

prepare() {
    python3 -I -B scripts/kit.py
    python3 -I -B acceptance/verify.py --self-check
    cargo fetch --locked
}

inventory() {
    timeout 30 python3 -I -B -m unittest discover -s lab -p test_storage.py </dev/null
}

stage() {
    timeout 300 cargo test --locked --all-features --test "$1" | tee "$work/results"
    python3 -I -B scripts/results.py "$work/results" "$1"
}

case ${1-} in
    clients)
        for run in 1 2; do
            inventory
            stage clients </dev/null
        done
        ;;
    t0) prepare ;;
    t1) stage t1_import ;;
    t2) stage t2_driver ;;
    t3) stage t3_sync ;;
    t4) stage t4_recovery ;;
    t5) stage t5_media ;;
    t6) stage t6_watch_security ;;
    all)
        prepare
        inventory
        cargo fmt --all -- --check
        cargo clippy --locked --all-targets --all-features -- -D warnings
        timeout 300 cargo test --locked --all-features | tee "$work/results"
        python3 -I -B scripts/results.py "$work/results" all
        python3 -I -B scripts/mutations.py
        host="$(rustc -vV | sed -n 's/^host: //p')"
        if [ -z "$host" ] && command -v rustup >/dev/null 2>&1; then
            compiler="$(rustup which rustc)"
            host="$("$compiler" -vV | sed -n 's/^host: //p')"
        fi
        test -n "$host"
        out="$(pwd -P)/target/acceptance"
        cargo build --locked --bins --features fault-injection --target "$host" --target-dir "$out"
        python3 -I -B acceptance/verify.py "$out/$host/debug/msg" | tee "$work/contract"
        python3 -I -B scripts/results.py "$work/contract" verifier
        cargo build --locked --release --bins --no-default-features --target "$host" --target-dir "$out"
        python3 -I -B scripts/release.py "$out/$host/release/msg"
        ;;
    *) echo "Run bash scripts/check.sh {t0|t1|t2|t3|t4|t5|t6|clients|all}" >&2; exit 2 ;;
esac
