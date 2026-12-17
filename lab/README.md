# Linux client lab

**Live reads are blocked. Keep both clients signed out.** The lab verifies the pre-login desktops. Darkrunner reads fictional fixtures only. Never use a client profile as a fixture source.

## Evidence required for live access

A supported, authorized source must limit reads to the approved account, conversation IDs and time window before ingestion. It must supply stable message IDs, exact bodies, senders, timestamps and image content for both history and increments. It must work without UI control, credential extraction, repeated manual exports or changes to read state.

| Platform | Interfaces checked | Result |
| --- | --- | --- |
| WeChat | [PC OpenSDK](https://developers.weixin.qq.com/doc/oplatform/Website_App/WeChat_PC_APIs/guideline.html), [website login](https://developers.weixin.qq.com/doc/oplatform/Website_App/WeChat_Login/Authorized_Interface_Calling_UnionID.html) | The documented capabilities include launching and sharing mini programs and reading authorized profile information. No qualifying personal chat history interface was identified. |
| QQ | [QQ Connect](https://wiki.connect.qq.com/get_user_info), [direct bot events](https://bot.q.qq.com/wiki/develop/api-v2/autogen/event/c2c_message_create.html), [group bot events](https://bot.q.qq.com/wiki/develop/api-v2/autogen/event/group_message_create.html) | Profile access and events involving a bot do not provide the two personal accounts' existing direct and group history. |

Review any new source against these requirements before requesting a login. Keep the operator guide, identities, samples and evidence on the authorized devices. A session can expire. An unattended check must stop safely if identity, scope or session validity cannot be established.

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

## Isolation and verification

| Container | HTTPS on the host | Private home volume |
| --- | --- | --- |
| `dr-lab-wechat` | `127.0.0.1:18081` | `dr-lab-wechat-home` |
| `dr-lab-qq` | `127.0.0.1:18082` | `dr-lab-qq-home` |

The clients have outbound network access. Each runs as UID 1000 with default seccomp, no new privileges, no added capabilities and no host desktop, home, devices or engine socket. Podman mounts separate desktop passwords, certificates and keys. Protect the local copies under `${XDG_STATE_HOME:-$HOME/.local/state}/darkrunner/lab`. Keep credentials out of command lines, logs and Git. Remote access requires SSH forwarding and an independent check of each certificate fingerprint.

[The check](check.sh) tests each missing secret in isolation. It checks login challenges on HTTPS and WebSocket upgrades, authenticated server policy and denial of uploads, downloads and token management. The [process check](client.sh) connects a visible window to the executable in the built image without inspecting chat contents. It looks for a renderer or compositor in a nested PID namespace with an additional seccomp filter and no effective capabilities.

Exit code 1 signals a mismatch. Code 2 means a prerequisite or observation is missing. Success covers the desktop checks only. Do not relax the sandbox to make a check pass.

On the pre-login run, both clients displayed windows and passed the access checks. Recreating the containers with the same image IDs and separate volumes retained only the corresponding test marker in each home. QQ showed a confined compositor. WeChat had no observable renderer at this stage, so its sandbox check remained `BLOCKED`. No signed-in behavior was tested.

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
