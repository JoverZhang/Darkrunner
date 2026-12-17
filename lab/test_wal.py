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

# The only input to this child is the synthetic directory and a synchronization signal.
READER = """
import os
import sqlite3
import sys

assert os.statvfs('/sample').f_flag & os.ST_RDONLY
db = sqlite3.connect('file:/sample/source.db?mode=ro', uri=True, timeout=3, isolation_level=None)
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
    # The parent of this temporary mount stays private to the test runner.
    root.chmod(0o755)
    for entry in root.iterdir():
        entry.chmod(0o644)
    before = fingerprint(root)
    if set(before) != {"source.db", "source.db-wal", "source.db-shm"}:
        raise RuntimeError("expected an active WAL")
    command = [
        "podman", "run", "--rm", "--network=none", "--pull=never", "--read-only",
        "--read-only-tmpfs=false", "--user=1000:1000", "--cap-drop=all",
        "--security-opt=no-new-privileges", "--log-driver=none",
        "--volume", f"{root}:/sample:ro,noexec,nodev,nosuid", "-i",
        "--entrypoint=/usr/bin/python3", BASE, "-I", "-B", "-c", READER,
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as reader:
        if not select.select([reader.stdout], [], [], 25)[0] or reader.stdout.readline().strip() != "snapshot ready":
            raise RuntimeError("reader could not establish the snapshot")
        if before != fingerprint(root):
            raise RuntimeError("first read changed the fixture")
        writer.execute("INSERT INTO sample VALUES(6,'A','direct',121)")
        before = fingerprint(root)
        reader.communicate("committed\n", timeout=25)
        if reader.returncode or before != fingerprint(root):
            raise RuntimeError("read-only WAL check failed")
    print("PASS synthetic WAL scope, snapshot, next round and unchanged database files")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "fixture"
        root.mkdir()
        with closing(sqlite3.connect(root / "source.db", isolation_level=None)) as db:
            exercise(root, db)
