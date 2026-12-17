import hashlib
import json
import os
import sys
import tempfile
from pathlib import Path

import requests

ROOT = Path(__file__).resolve().parent
LOCK = json.loads((ROOT / "clients.lock.json").read_text())
SIGN = "https://im.qq.com/http2rpc/gotrpc/noauth/trpc.qqntv2.urlsign.UrlSign/GetSign"
OIDB = '{"uint32_command":"0x9b8e","uint32_service_type":1}'


def download_url(app, url):
    if app != "qq":
        return url
    r = requests.post(SIGN, headers={"x-oidb": OIDB}, json={"url": url},
                      timeout=20, allow_redirects=False)
    if r.status_code != 200 or r.json()["retcode"] != 0:
        raise ValueError("QQ signing failed")
    signed = r.json()["data"]["url"]
    if not signed.startswith(url + "?"):
        raise ValueError("unexpected download target")
    return signed


def fetch(app, package):
    directory = Path(sys.argv[1]) / app
    directory.mkdir(parents=True, exist_ok=True, mode=0o700)
    dest = directory / "client.deb"
    if dest.is_symlink() or any(child != dest for child in directory.iterdir()):
        raise ValueError("unexpected build context")
    if dest.exists():
        if not dest.is_file():
            raise ValueError("unexpected cached input")
        with dest.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() == package["sha256"]:
                return
        raise ValueError("cached file mismatch")
    url = download_url(app, package["url"])
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        part = Path(tmp) / "client.deb"
        digest = hashlib.sha256()
        with requests.get(url, stream=True, allow_redirects=False, timeout=(15, 90)) as r:
            if r.status_code != 200:
                raise ValueError("unexpected download status")
            with part.open("xb") as f:
                for block in r.iter_content(1024 * 1024):
                    digest.update(block)
                    f.write(block)
        if digest.hexdigest() != package["sha256"]:
            raise ValueError("download digest mismatch")
        os.chmod(part, 0o644)
        os.replace(part, dest)


for app in ("wechat", "qq"):
    try:
        fetch(app, LOCK[app])
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise SystemExit(f"{app}: input verification failed ({type(error).__name__})") from None
    print(app, LOCK[app]["version"], "verified")
