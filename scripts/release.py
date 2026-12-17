"""Run the non-test binaries against fresh synthetic data."""
from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "acceptance"))
from verify import MARK, PNG, TABLE, check, fixture

MSG = Path(sys.argv[1]).resolve(strict=True)


def run(work, store, verb, *args, fault="", data=b""):
    env = {"MSG_TEST_FAULT": fault} if fault else {}
    result = subprocess.run(
        [MSG, verb, "--store", store, *args], cwd=work, env=env, capture_output=True,
        input=data, timeout=30
    )
    check(result.returncode == 0 and not result.stderr, f"release {verb} failed")
    check(MARK.encode() not in result.stdout, "unredacted release output")
    if verb != "events":
        check(not result.stdout, "unexpected release output")
    return [json.loads(line) for line in result.stdout.splitlines()]


def query(store, sql):
    with closing(sqlite3.connect((store / "archive.db").as_uri() + "?mode=ro", uri=True)) as db:
        return db.execute(sql).fetchall()


def events(work, store, after=0):
    result = run(work, store, "events", "--after", str(after))
    rows = query(store, "SELECT seq,message_key FROM v_events ORDER BY seq")
    expected = [dict(seq=n, message_key=k, event="message_created") for n, k in rows if n > after]
    check(result == expected, "release event stream differs from archive")
    return result


def main():
    check(MSG.with_name("msg-driver").is_file(), "missing release sibling")
    with TemporaryDirectory(prefix="archive-release-") as tmp:
        work = Path(tmp).resolve()
        store = work / "imports"
        for fmt, filename in [("inbox", "inbox.json"), ("window", "readback.ndjson")]:
            for _ in range(2):
                run(work, store, "import", "--format", fmt, "--input", ROOT / "examples" / filename)
        imported = events(work, store)
        check(len(imported) == 4 and events(work, store, imported[1]["seq"]) == imported[2:], "imports")
        request = work / "request.json"
        request.write_text(json.dumps(dict(source="wechat", account_id="demo-owner",
                                           conversation_type="direct", conversation_id="demo-friend")))
        request.chmod(0o600)
        run(work, store, "receive", "--request-file", request, "--since", "100", "--until", "103",
            data=(ROOT / "examples/readback.ndjson").read_bytes())
        check(events(work, store) == imported, "receive replay added an event")
        print("PASS release receive replays the matching imported window")
        source = work / "source"
        fixture(source)
        store = work / "archive"
        run(work, store, "sync", "--source", source, "--page-size", "1")
        initial = events(work, store)
        check(len(initial) == 8, "initial sync")
        check(query(store, "SELECT source_id FROM v_media WHERE status='missing'") == [("im3",)], "missing job")
        (source / "media" / "later.png").write_bytes(PNG)
        with closing(sqlite3.connect(source / "wx2.db")) as db, db:
            db.execute(f"INSERT INTO {TABLE} VALUES(1,91,1,?,'late',NULL)", (b"late",))
        run(work, store, "watch", "--source", source, "--interval-ms", "1", "--max-polls", "2")
        final = events(work, store)
        check(final[:8] == initial and len(final) == 9, "watch prefix")
        check(events(work, store, initial[-1]["seq"]) == final[8:], "watch replay")
        digest = hashlib.sha256(PNG).hexdigest()
        check((store / "objects" / digest).read_bytes() == PNG, "object bytes")
        media = query(store, "SELECT source_id,status,sha256 FROM v_media ORDER BY source_id")
        check(media == [(i, "available", digest) for i in ("im1", "im2", "im3")], "media repair")
        print("PASS release import, sync, events, watch and image repair")
        for mode in ("before_commit", "after_commit", "before_publish", "after_publish",
                     "poll_gate", "writer_gate", "snapshot_gate"):
            source = work / f"input-{mode}"
            fixture(source)
            store = work / f"store-{mode}"
            run(work, store, "watch", "--source", source, "--interval-ms", "1", "--max-polls", "1", fault=mode)
            check(len(events(work, store)) == 8, "release skipped new rows")
            check(query(store, "SELECT count(*) FROM v_messages") == [(8,)], "release missing message")
            check((store / "objects" / digest).read_bytes() == PNG, "release missing object")
            print(f"PASS release ignores {mode}")


if __name__ == "__main__":
    main()
