"""Exercise an active fictional WAL through the pinned base and a read-only mount."""

from contextlib import closing
import hashlib
import json
from pathlib import Path
import select
import sqlite3
import subprocess
import tempfile

BASE = json.loads(Path(__file__).with_name("clients.lock.json").read_text())["base"]
STORE = Path("xwechat_files/fictional/db_storage/message/message_0.db")

# The only input to this child is the synthetic directory and a synchronization signal.
READER = """
import os
import sqlite3
import sys

assert os.statvfs('/source').f_flag & os.ST_RDONLY
db = sqlite3.connect(sys.argv[1], uri=True, timeout=3, isolation_level=None)
db.executescript('PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; BEGIN')

def ids():
    query = '''SELECT id FROM sample WHERE account=? AND peer IN (?,?)
               AND ts>=? AND ts<? ORDER BY id'''
    return [row[0] for row in db.execute(query, ('A', 'direct', 'group', 100, 200))]

assert db.execute('PRAGMA journal_mode').fetchone() == ('wal',)
assert ids() == [1, 2]
print('snapshot ready', flush=True)
assert sys.stdin.readline().strip() == 'committed'
assert ids() == [1, 2]
db.execute('COMMIT')
db.execute('BEGIN')
assert ids() == [1, 2, 6]
db.execute('COMMIT')
try:
    db.execute("INSERT INTO sample VALUES(7,'A','direct',180)")
except sqlite3.OperationalError as error:
    assert error.sqlite_errorcode == sqlite3.SQLITE_READONLY
else:
    sys.exit('FAIL synthetic write succeeded')
db.close()
"""


def fingerprint(root):
    return {p.name: (hashlib.sha256(p.read_bytes()).digest(), p.stat().st_mtime_ns)
            for p in root.iterdir()}


def exercise(root, writer):
    writer.executescript("""
        PRAGMA journal_mode=WAL;
        PRAGMA wal_autocheckpoint=0;
        CREATE TABLE sample(id INTEGER PRIMARY KEY, account TEXT, peer TEXT, ts INTEGER);
        INSERT INTO sample VALUES (1,'A','direct',100), (2,'A','group',110),
          (3,'B','direct',110), (4,'A','other',120), (5,'A','direct',200);
    """)
    folder = (root / STORE).parent
    before = fingerprint(folder)
    if set(before) != {STORE.name + suffix for suffix in ("", "-wal", "-shm")}:
        raise RuntimeError("expected an active WAL")
    sandbox = [
        "podman", "run", "--rm", "--network=none", "--pull=never", "--read-only",
        "--read-only-tmpfs=false", "--userns=keep-id:uid=1000,gid=1000", "--user=1000:1000", "--cap-drop=all",
        "--security-opt=no-new-privileges", "--log-driver=none",
        "--volume", f"{root}:/source:ro,noexec,nodev,nosuid", "-i",
        "--entrypoint=/usr/bin/python3", BASE, "-I", "-B",
    ]
    # Exercise the same schema probe as the lab before any other reader
    # establishes a read mark in the shared memory file.
    with Path(__file__).with_name("storage.py").open() as script:
        result = subprocess.run([*sandbox, "-", "wechat", "--schema"], stdin=script,
                                stdout=subprocess.PIPE, text=True, timeout=25, check=True)
    if result.stdout.strip() != "PASS wechat SQLite schema readable, journal=wal":
        raise RuntimeError("schema in the active WAL was not visible")
    if before != fingerprint(folder):
        raise RuntimeError("schema check changed the fixture")
    print("PASS read-only schema check on an active WAL")
    command = [*sandbox, "-c", READER, f"file:/source/{STORE}?mode=ro"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as reader:
        if not select.select([reader.stdout], [], [], 25)[0] or reader.stdout.readline().strip() != "snapshot ready":
            raise RuntimeError("reader could not establish the snapshot")
        if before != fingerprint(folder):
            raise RuntimeError("first read changed the fixture")
        writer.execute("INSERT INTO sample VALUES(6,'A','direct',121)")
        before = fingerprint(folder)
        reader.communicate("committed\n", timeout=25)
        if reader.returncode or before != fingerprint(folder):
            raise RuntimeError("read-only WAL check failed")
    print("PASS synthetic WAL scope, snapshot, next round and unchanged database files")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixture"
        (root / STORE).parent.mkdir(parents=True)
        with closing(sqlite3.connect(root / STORE, isolation_level=None)) as db:
            exercise(root, db)
