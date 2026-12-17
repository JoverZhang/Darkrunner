# Linux client lab

The source under evaluation is each Linux client's **local database and media**. The [plan](../PLAN.md) defines the read-only boundary and acceptance steps. A public messaging API is unnecessary. The current archive driver accepts fictional fixtures. Never point it at a client profile.

## Inspect storage

Use the existing lab volumes. Run the same command before and after authorized setup. The desktop can be stopped for the signed-out inventory.

```bash
timeout 120 bash lab/storage.sh </dev/null
```

[The inventory](storage.py) runs in a temporary, networkless instance of the pinned base with a single read-only test volume. It checks only the known application roots. It skips links, special files and credential or cache directories, counts potential media directories without descending into them, and reports aggregate file and journal counts. The probe reads at most the first 16 bytes of regular files matching a narrow set of message database names. It never opens database tables or prints paths, headers, account IDs or message contents. A zero exit status covers the inventory operation only.

| Signed-out test home | Observed metadata | Still unknown |
| --- | --- | --- |
| WeChat | Two web component database names and two journal names | Account message store and media layout |
| QQ | One global database name with WAL and shared memory sidecars | Account message store and media layout |

Two runs returned the same counts. File names are hints. An unrecognized layout, a missing account store or an unknown header does not prove encryption. Keep application-wide state out of the archive. Establish the test account binding and actual database format before implementing any content query.

## Verify read-only WAL behavior

After the base image is cached, run the [synthetic WAL test](test_wal.py) with no real profile mounted.

```bash
timeout 60 python3 -I -B lab/test_wal.py </dev/null
```

A host writer keeps a fictional SQLite database open. A reader in the pinned base sees only the test directory on a read-only mount. It filters by account, conversation and time. A new commit stays outside the active snapshot and appears in the next transaction. The test rejects writes and compares the database, WAL and shared memory files around each read. This verifies a possible SQLite access pattern. Real client compatibility still needs separate evidence.

Keep raw evidence, login materials and the operator guide on the authorized devices. Never extract keys, change client protections or automate the chat UI. A lost session must end the check without prompting.

## Build and start

Use one non-root account on Linux amd64 with Podman 6.1.3, pasta, Bash, GNU coreutils, jq, OpenSSL, Python 3.11+, requests and websockets. The checks were run with requests 2.34.2 and websockets 15.0.1. Run the commands from the repository root. Use a private Python environment if the modules are missing.

```bash
venv="${XDG_CACHE_HOME:-$HOME/.cache}/darkrunner/lab/venv"
python3 -m venv "$venv"
"$venv/bin/python" -m pip install requests==2.34.2 websockets==15.0.1
export PATH="$venv/bin:$PATH"
```

[The lock file](clients.lock.json) pins the [upstream Selkies base](https://github.com/selkies-project/selkies/tree/2.3.0), [Ubuntu snapshot](https://snapshot.ubuntu.com/), [WeChat](https://linux.weixin.qq.com/) and [QQ](https://im.qq.com/linuxqq/index.shtml). The observed download hashes do not prove vendor authenticity. Review source and metadata changes before updating a pin. QQ's temporary download URL stays in memory.

```bash
set -euo pipefail
timeout 1200 bash lab/build.sh </dev/null
timeout 90 bash lab/create.sh </dev/null
podman start dr-lab-wechat dr-lab-qq
timeout 180 bash lab/check.sh </dev/null
```

Each build context contains one verified package. The cache under `${XDG_CACHE_HOME:-$HOME/.cache}/darkrunner/lab` also records local image IDs and installed package inventories outside the contexts. The [Dockerfile](Dockerfile) follows the [upstream package installation procedure](https://github.com/selkies-project/selkies/blob/2.3.0/docs/components/base-image.md). Use `podman start` to resume existing containers. A changed image requires a deliberate review before recreation.

Both sign-in windows request a fixed size. [The desktop settings](selkies.env) disable automatic maximization so each client can position its controls at that size. The pre-login check rejects a maximized fixed-size window. To apply this setting to existing containers on their next start, run the following command. It leaves running clients and their home volumes in place.

```bash
for app in wechat qq; do
  podman update --env SELKIES_WM_MAXIMIZE=false "dr-lab-$app"
done
```

## Isolation and verification

| Container | HTTPS on the host | Private home volume |
| --- | --- | --- |
| `dr-lab-wechat` | `127.0.0.1:18081` | `dr-lab-wechat-home` |
| `dr-lab-qq` | `127.0.0.1:18082` | `dr-lab-qq-home` |

The clients have outbound network access. Each runs as UID 1000 with default seccomp, no new privileges, no added capabilities and no host desktop, home, devices or engine socket. Podman mounts separate desktop passwords, certificates and keys. Protect the local copies under `${XDG_STATE_HOME:-$HOME/.local/state}/darkrunner/lab`. Keep credentials out of command lines, logs and Git. Remote access requires SSH forwarding and an independent check of each certificate fingerprint.

[The full check](check.sh) opens a controller connection. Run it before the operator connects. It tests each missing secret in isolation, checks HTTPS and WebSocket authentication and verifies that the server denies sharing, uploads, downloads and token management. Both clients passed these checks. Recreating each container with the same image and volume retained only its own test marker.

While the operator is connected, check the pinned images, containers and processes without opening a desktop connection or reading desktop passwords.

```bash
timeout 60 python3 -I -B lab/check.py --processes </dev/null
```

The [process check](client.sh) ties a visible window to the executable in the built image without inspecting chat contents. It verifies seccomp, no new privileges and zero effective capabilities for the main process and each identified renderer. Each renderer also needs a nested PID namespace and an additional seccomp filter.

Exit code 1 signals a mismatch. Code 2 means a prerequisite or observation is missing. Success covers the desktop checks only. Do not relax the sandbox to make a check pass.

QQ showed a confined compositor before sign-in. The WeChat sign-in window exposed no identifiable renderer during a 65-second observation. If `BLOCKED wechat renderer sandbox not observable` is the only outstanding check, the operator can sign in to the dedicated test account. Repeat the process check during setup. Keep the renderer result open until it passes. Stop on a mismatch. Wait for both platforms to pass before sending the baseline or reading messages.

Stop the desktops without removing their volumes or secrets.

```bash
podman stop dr-lab-wechat dr-lab-qq
```

## Offline regression

Run [the fictional cases](../tests/clients.rs) from two fresh sets of stores with a prepared Cargo cache. The command has no dependency on Podman, either desktop or any account.

```bash
bash scripts/check.sh clients </dev/null
```

The direct, group and combined scopes expect 7, 5 and 12 messages respectively, with one creation event per message and one image per chat. A final direct message yields 13 events in the combined store. The tests also cover missing inputs, concurrent arrivals, repeated content, delayed images, recovery, cursor replay and source or driver session loss. A driver session mismatch simulates failure at the protocol boundary. It cannot verify a real account logout.
