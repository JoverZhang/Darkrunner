"""Inventory the dedicated test home. Never output file names, IDs or raw bytes."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import stat
import sys

ROOTS = {"wechat": ((".xwechat",), ("xwechat_files",)), "qq": ((".config", "QQ"),)}
SKIP = {"cache", "code cache", "gpucache", "logs", "log", "cookies", "credentials",
        "keyring", "keyrings", "keys", "certificates", "sessions", "auth", "tokens"}
MEDIA = {"media", "images", "image", "attachment", "attachments", "video", "audio"}
DATABASE = re.compile(r"(.+)\.(?:db|db3|sqlite|sqlite3)(?:-(wal|shm|journal))?$", re.I)
MESSAGE = re.compile(r"(?:nt_)?(?:msg|message|messages)(?:_?[0-9]+)?", re.I)


def require_read_only(home):
    if not os.statvfs(home).f_flag & os.ST_RDONLY:
        raise PermissionError("read-only mount required")


def header_hint(fd, name, info):
    # Only allowlisted message file names reach this point. Never open the database here.
    file = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
    try:
        current = os.fstat(file)
        if not os.path.samestat(info, current) or current.st_nlink != 1:
            raise OSError("file changed")
        prefix = os.read(file, 16)
    finally:
        os.close(file)
    if len(prefix) < 16:
        return "short_header"
    return "sqlite_header" if prefix == b"SQLite format 3\0" else "unknown_header"


def fail(error):
    raise error


def inspect_home(home, app):
    roots = ROOTS[app]
    counts = Counter()
    for path, dirs, files, fd in os.fwalk(home, topdown=True, onerror=fail, follow_symlinks=False):
        parts = Path(path).relative_to(home).parts
        if not any(parts[:len(root)] == root for root in roots):
            dirs[:] = [d for d in dirs if any(root[:len(parts)+1] == parts + (d,) for root in roots)]
            continue
        nested = []
        for directory in dirs:
            name = directory.lower()
            if name in SKIP:
                continue
            if name in MEDIA:
                if stat.S_ISDIR(os.stat(directory, dir_fd=fd, follow_symlinks=False).st_mode):
                    counts["media_dirs"] += 1
                continue
            nested.append(directory)
        dirs[:] = nested
        folders = {p.lower() for p in parts}
        for filename in files:
            match = DATABASE.fullmatch(filename)
            if not match or match[1].lower() in SKIP:
                continue
            info = os.stat(filename, dir_fd=fd, follow_symlinks=False)
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                continue
            if match[2]:
                key = match[2].lower()
            elif "web" in folders:
                key = "web"
            elif folders & {"global", "all_users"}:
                key = "global"
            elif MESSAGE.fullmatch(match[1]):
                key = header_hint(fd, filename, info)
            else:
                key = "unclassified"
            counts[key] += 1
    return dict(counts)


if __name__ == "__main__":
    app = sys.argv[1]
    home = Path("/source")
    try:
        require_read_only(home)
        result = inspect_home(home, app)
    except (OSError, RecursionError):
        sys.exit("BLOCKED incomplete storage inventory")
    print(app, json.dumps(result, sort_keys=True))
