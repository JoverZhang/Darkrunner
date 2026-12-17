# Linux client lab

The source under evaluation is each Linux client's **local database and media**. The [plan](../PLAN.md) defines the read-only boundary and acceptance steps. A public messaging API is unnecessary. The current archive driver accepts fictional fixtures. Never point it at a client profile.

## Inspect storage

Use the existing lab volumes. Run the same command before and after authorized setup. The desktop can be stopped for the signed-out inventory.

```bash
timeout 120 bash lab/storage.sh </dev/null
```

[The inventory](storage.py) runs in a temporary, networkless instance of the pinned base with a single read-only test volume. It checks only the known application roots. It skips links, special files and credential or cache directories, counts potential media directories without descending into them, and reports aggregate file and journal counts. The probe reads at most the first 16 bytes of regular files matching a narrow set of message database names. It never opens database tables or prints paths, headers, account IDs or message contents. A zero exit status covers the inventory operation only.

| Client | Before sign-in | After sign-in |
| --- | --- | --- |
| WeChat 4.1.13.29 | Two web component database names and two journal names | One candidate message database with WAL and shared memory files, plus attachment directories |
| QQ 3.2.34-53644 | One global database name with WAL and shared memory sidecars | One candidate message database with WAL and shared memory files, plus a picture directory |

Both candidate paths fit the [pinned locator rules](../PLAN.md#existing-readers). The QQ candidate also matched the first 16 bytes of the [Linux discovery fixture](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/tests/test_linux_platform.py#L84-L94). The inventory reports this as `qq_linux_marker`. The WeChat candidate still reports `unknown_header`. Neither result grants access to message rows.

File attributes changed on both clients between the observations before and after the operator sent the samples. Background activity can also change these files. The observations cannot confirm receipt or identify individual messages.

After sign-in, check whether the pinned SQLite build can read schema metadata. This separate command keeps the same read-only mount and disables networking.

```bash
timeout 120 bash lab/storage.sh --schema </dev/null
```

The check requires a single candidate in the observed account layout. It rejects unsafe files, incomplete WAL pairs, rollback journals and changes to the observed file attributes during the check. It opens a private read-only connection with `query_only` enabled and `trusted_schema` disabled. It checks the schema version, journal mode and presence of a table. It never queries message rows or prints schema names. A pass establishes only that SQLite can read the catalog.

SQLite 3.46.1 returned [`SQLITE_NOTADB`](https://www.sqlite.org/rescode.html#notadb) for both candidates before and after sample preparation. The command checked both clients and exited with code 2. The errors leave the format and cause unresolved. Keep the readers blocked until an authorized read-only method can establish the format, bind the test account and enforce the approved scope.

## Receive a text window

[The adapter](keeper.py) uses the [pinned chatlog-keeper implementation](../PLAN.md#existing-readers). It calls the upstream WeChat or QQ page reader for one account and one conversation. Both constructors set `allow_live_key_extract=False`. The reader may use database keys already provisioned for that account. The request, archive command, logs and repository must never contain a key.

The isolated reader expects a read-only test home at `/source` and its own read-only home at `/provider`. It takes the platform and two inclusive Unix seconds as arguments and a private request on stdin. Use a trusted build with no network, host home or client process access. The adapter checks the mounts. It cannot establish a current login or provision a reader. Both live accounts still need that verification.

To check the archive side with the release binary, run this example from the repository root. It reads only [fictional data](../examples/readback.ndjson).

```bash
umask 077
work="$(mktemp -d)"
host="$(rustc -vV | sed -n 's/^host: //p')"
msg="$PWD/target/acceptance/$host/release/msg"
printf '%s\n' '{"source":"wechat","account_id":"demo-owner","conversation_type":"direct","conversation_id":"demo-friend"}' > "$work/request.json"
"$msg" receive --request-file "$work/request.json" --since 100 --until 103 \
  --store "$work/archive" < examples/readback.ndjson
"$msg" events --store "$work/archive" --after 0
```

Expect one creation event. Repeating the receive command keeps the same event. The [window checks](../docs/format.md#scoped-receive) run before any archive write. Keep the request identical at both ends. A completed window only covers the rows the reader reported.

In a network-isolated test, the pinned upstream request parser, paging functions and formatter ran against synthetic pages. Both chat types on both platforms preserved two same-second sends and added zero events on retry. An unavailable reader produced no window. The test used no live client, database key or native decoder. The image samples remain mandatory. The current command rejects recognized attachments until it can link the bytes.

## Verify the live baseline

Use a separate archive for each platform and scope. Enforce the account, explicit chat IDs and approved time interval at the source before reading messages. The [baseline check](baseline.py) compares a stable Darkrunner archive with the independent private ledger. Only fictional archives have exercised this check so far.

| Scope | Required messages | Required linked images within that count |
| --- | ---: | ---: |
| Direct | 7 | 1 |
| Two-person group | 5 | 1 |
| Both | 12 | 2 |

Each sample needs a distinct source identity in its chat. Match the sender, message type and exact text or image digest. Two identical sends require two distinct IDs. Count additional authorized messages per chat. Reject any row outside the approved platform, account, chats, senders or time interval. Require exactly one creation event per archived message, including extras.

Independently compare IDs, timestamps and image bytes with the scoped source. Repeated runs must yield the same identities. Save each combined archive's observed counts and cursor. The final direct text must add exactly one message and one event, with no change to the group or images. A retry must add nothing.

## Verify read-only WAL behavior

After the base image is cached, run the [synthetic WAL test](test_wal.py) with no real profile mounted.

```bash
timeout 60 python3 -I -B lab/test_wal.py </dev/null
```

A host writer keeps a fictional SQLite database open. The same schema check must see a table committed to the active WAL. A second reader in the pinned base filters by account, conversation and time. A new commit stays outside the active snapshot and appears in the next transaction. The test rejects writes and compares the bytes and modification times of the database, WAL and shared memory files around each read. Real client compatibility still needs separate evidence.

Keep raw evidence, login materials and the operator guide on the authorized devices. Do not inspect client memory, change client protections or automate the chat UI. A lost session must end the check without prompting.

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

Both signed-in clients passed the main process and renderer checks before sample preparation and again after the operator disconnected. Both containers stayed running.

Stop the desktops without removing their volumes or secrets.

```bash
podman stop dr-lab-wechat dr-lab-qq
```

## Offline regression

Run [the fictional cases](../tests/clients.rs) from two fresh sets of stores with a prepared Cargo cache. The command has no dependency on Podman, either desktop or any account.

```bash
bash scripts/check.sh clients </dev/null
```

The fixed fixtures require exactly 7, 5 and 12 messages respectively, with one creation event per message and one image per chat. A final direct message yields exactly 13 events in the combined store. The tests also cover missing inputs, concurrent arrivals, repeated content, delayed images, recovery, cursor replay and source or driver session loss. A driver session mismatch simulates failure at the protocol boundary. It cannot verify a real account logout. [Separate tests](test_baseline.py) exercise extra sends and rejected mismatches in the live baseline check.
