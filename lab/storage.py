"""Inspect the dedicated test home. Never output file names, IDs or raw bytes."""

from collections import Counter
from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import sys

ROOTS = {"wechat": ((".xwechat",), ("xwechat_files",)), "qq": ((".config", "QQ"),)}
SKIP = {"cache", "code cache", "gpucache", "logs", "log", "cookies", "credentials",
        "keyring", "keyrings", "keys", "certificates", "sessions", "auth", "tokens"}
MEDIA = {"media", "images", "image", "pic", "file", "attach", "attachment", "attachments", "video", "audio"}
NON_ACCOUNTS = SKIP | MEDIA | {"global", "all_users", "web"}
DATABASE = re.compile(r"(.+)\.(?:db|db3|sqlite|sqlite3)(?:-(wal|shm|journal))?$", re.I)
# Only the layouts observed in the pinned clients qualify for a header or schema probe.
# None stands for a single account directory, never an account identity.
STORES = {
    "wechat": (("xwechat_files", None, "db_storage", "message"), re.compile(r"message_[0-9]+\.db")),
    "qq": ((".config", "QQ", None, "nt_db"), re.compile(r"nt_msg\.db")),
}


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
    # Match the Linux discovery fixture linked in the lab notes. This says
    # nothing about the payload, account binding or schema readability.
    if name == "nt_msg.db" and prefix == b"SQLite header 3\0":
        return "qq_linux_marker"
    return "sqlite_header" if prefix == b"SQLite format 3\0" else "unknown_header"


def fail(error):
    raise error


def account_path(parts, layout):
    return len(parts) <= len(layout) and all(
        part == expected if expected is not None else part.lower() not in NON_ACCOUNTS
        for part, expected in zip(parts, layout)
    )


def inspect_home(home, app):
    roots = ROOTS[app]
    layout, pattern = STORES[app]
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
        store = len(parts) == len(layout) and account_path(parts, layout)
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
            elif store and pattern.fullmatch(filename):
                key = header_hint(fd, filename, info)
            else:
                key = "unclassified"
            counts[key] += 1
    return dict(counts)


def message_databases(home, app):
    layout, pattern = STORES[app]
    for path, dirs, files, _ in os.fwalk(home, onerror=fail, follow_symlinks=False):
        parts = Path(path).relative_to(home).parts
        dirs[:] = [d for d in dirs if account_path(parts + (d,), layout)]
        if len(parts) == len(layout):
            yield from (Path(path) / name for name in files if pattern.fullmatch(name))


def snapshot(db):
    files = {}
    for suffix in ("", "-wal", "-shm", "-journal"):
        path = db.with_name(db.name + suffix)
        try:
            info = path.lstat()
        except FileNotFoundError:
            if not suffix:
                raise
            continue
        if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_uid != os.getuid()
                or path.resolve(strict=True) != path):
            raise OSError("unsafe database file")
        files[suffix] = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
    return files


def read_metadata(db):
    uri = db.as_uri() + "?mode=ro&cache=private"
    with closing(sqlite3.connect(uri, uri=True, timeout=1, isolation_level=None)) as conn:
        conn.executescript("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; BEGIN")
        conn.execute("PRAGMA schema_version").fetchone()
        mode = conn.execute("PRAGMA journal_mode").fetchone()[0]
        # An empty file can pass schema_version. Check only the schema catalog.
        if conn.execute("SELECT 1 FROM sqlite_schema WHERE type='table' LIMIT 1").fetchone() is None:
            return "BLOCKED", "no tables in SQLite schema"
        return "PASS", f"SQLite schema readable, journal={mode}"


def check_schema(home, app):
    try:
        stores = list(message_databases(home, app))
        if not stores:
            return "BLOCKED", "no message database"
        if len(stores) != 1:
            return "BLOCKED", "multiple message databases"
        db = stores[0]
        before = snapshot(db)
        if "-journal" in before:
            return "BLOCKED", "rollback journal present"
        if ("-wal" in before) != ("-shm" in before):
            return "BLOCKED", "incomplete WAL companions"
        try:
            result = read_metadata(db)
        except sqlite3.Error as exc:
            code = getattr(exc, "sqlite_errorname", "SQLITE_ERROR")
            result = "BLOCKED", f"SQLite metadata unavailable ({code})"
        if snapshot(db) != before:
            return "BLOCKED", "database files changed during check"
        return result
    except (OSError, RuntimeError):
        return "BLOCKED", "unsafe or unavailable database file"


if __name__ == "__main__":
    app = sys.argv[1]
    home = Path("/source")
    try:
        require_read_only(home)
        if sys.argv[2:] == ["--schema"]:
            status, detail = check_schema(home, app)
            print(status, app, detail)
            sys.exit(0 if status == "PASS" else 2)
        result = inspect_home(home, app)
    except (OSError, RecursionError):
        sys.exit("BLOCKED incomplete storage inventory")
    print(app, json.dumps(result, sort_keys=True))
