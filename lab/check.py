"""Check the lab desktops or inspect running clients without connecting to them."""

import argparse
import base64
import json
import os
import ssl
import subprocess
import sys
from pathlib import Path

import requests
from websockets.exceptions import WebSocketException
from websockets.sync.client import connect

ROOT = Path(__file__).resolve().parent
LOCK = json.loads((ROOT / "clients.lock.json").read_text())
CACHE = Path(os.getenv("XDG_CACHE_HOME") or Path.home() / ".cache") / "darkrunner/lab"
STATE = Path(os.getenv("XDG_STATE_HOME") or Path.home() / ".local/state") / "darkrunner/lab"


class Failure(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise Failure(reason)


def podman(*args):
    return subprocess.check_output(
        ["podman", *args], text=True, timeout=15, stderr=subprocess.DEVNULL
    ).strip()


def container(name, port, image):
    info = json.loads(podman("container", "inspect", name))[0]
    host = info["HostConfig"]
    require(info["Image"] == image and info["State"]["Running"], "stopped or stale image")
    require(host["IpcMode"] != "host" and host["PidMode"] != "host", "host namespaces")
    require(info["Config"]["User"] == "1000:1000" and not host["Privileged"]
            and not host["CapAdd"] and not host["Devices"] and host["LogConfig"]["Type"] == "none"
            and host["SecurityOpt"] == ["no-new-privileges"], "container privileges")
    require(host["NetworkMode"] == "pasta" and host["PortBindings"] == {
        "8080/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(port)}]
    }, "loopback binding")
    require([(m["Type"], m.get("Name"), m["Destination"]) for m in info["Mounts"]]
            == [("volume", name + "-home", "/home/ubuntu")], "unexpected mounts")


def settings(url, cert, password):
    token = base64.b64encode(f"operator:{password}".encode()).decode()
    endpoint = url.replace("https:", "wss:") + "/api/websockets"
    tls = ssl.create_default_context(cafile=str(cert))

    def session(query=""):
        return connect(endpoint + query, ssl=tls, origin=url, proxy=None,
                       additional_headers={"Authorization": "Basic " + token},
                       open_timeout=9, close_timeout=2)

    # The server rejects sharing after the WebSocket upgrade, even with valid credentials.
    with session("?role=viewer") as viewer:
        require(viewer.recv(timeout=3) == "KILL Strict shared clients are not enabled.",
                "viewer admission")
    with session() as ws:
        for _ in range(16):
            frame = ws.recv(timeout=3)
            if isinstance(frame, str) and frame.startswith("{"):
                message = json.loads(frame)
                if message.get("type") == "server_settings":
                    return message["settings"]
    raise Failure("missing WebSocket policy")


def desktop(app, port):
    directory = STATE / app
    cert = directory / "crt"
    password = (directory / "pass").read_text().strip()
    url = f"https://127.0.0.1:{port}"
    upgrade = {"Connection": "Upgrade", "Upgrade": "websocket", "Sec-WebSocket-Version": "13",
               "Sec-WebSocket-Key": base64.b64encode(os.urandom(16)).decode()}
    policy = settings(url, cert, password)
    with requests.Session() as http:
        http.trust_env = False
        http.verify = str(cert)
        http.headers["Origin"] = url

        def check(route, expected, method="GET", headers=None):
            with http.request(method, url + route, headers=headers, stream=True,
                              timeout=5, allow_redirects=False) as response:
                require(response.status_code == expected,
                        f"{route} expected {expected}, got {response.status_code}")

        for auth in (None, ("operator", "invalid"), ("operator", "mypasswd")):
            http.auth = auth
            check("/", 401)
            check("/api/websockets", 401, headers=upgrade)
        http.auth = ("operator", password)
        check("/", 200)
        check("/api/upload", 403, "POST")
        check("/api/files/", 403)
        check("/api/file-manager/browse", 403)
        check("/api/switch", 403, "POST")
        check("/api/tokens", 404, "POST")

    require(policy["file_transfers"]["allowed"] == []
            and policy["enable_clipboard"]["value"] == "false", "file or clipboard policy")
    for option in ("enable_sharing", "enable_shared", "enable_collab", "enable_player2",
                   "enable_player3", "enable_player4", "command_enabled", "audio_enabled",
                   "microphone_enabled", "webcam_enabled", "gamepad_enabled", "printing_enabled",
                   "enable_binary_clipboard", "clipboard_seamless"):
        require(policy[option]["value"] is False and policy[option]["locked"] is True, option)


def check_app(app, port, *, processes_only):
    name = f"dr-lab-{app}"
    version = LOCK[app]["version"]
    image = podman("image", "inspect", "--format", "{{.Id}}", f"localhost/dr-{app}:{version}")
    built = (CACHE / f"{app}.id").read_text().strip().removeprefix("sha256:")
    require(image.removeprefix("sha256:") == built, "image changed since build")
    container(name, port, image)
    if not processes_only:
        desktop(app, port)
        print(f"PASS {app} isolation, TLS, HTTP and WebSocket authentication, sharing and transfers",
              flush=True)
    digest = podman("run", "--rm", "--network=none", "--pull=never",
                    "--entrypoint=/usr/bin/sha256sum", image, "/usr/bin/" + app).split()[0]
    with (ROOT / "client.sh").open() as script:
        result = subprocess.run(
            ["podman", "exec", "-i", name, "sh", "-s", "--", app,
             LOCK[app]["package"], version, digest],
            stdin=script, stderr=subprocess.DEVNULL, timeout=15,
        )
    require(result.returncode in (0, 78), "client version, visible window or sandbox")
    return 2 if result.returncode == 78 else 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--processes", action="store_true",
                        help="check containers and processes without taking the desktop connection")
    args = parser.parse_args()
    status = 0
    for app, port in (("wechat", 18081), ("qq", 18082)):
        try:
            outcome = check_app(app, port, processes_only=args.processes)
        except Failure as error:
            print(f"FAIL {app} {error}", file=sys.stderr)
            outcome = 1
        except (OSError, subprocess.SubprocessError, ValueError, KeyError, WebSocketException) as error:
            print(f"BLOCKED {app} {type(error).__name__}", file=sys.stderr)
            outcome = 2
        if outcome and status != 1:
            status = outcome
    sys.exit(status)
