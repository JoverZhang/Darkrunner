#!/usr/bin/env python3
"""Offline contract tests. Only test binaries you trust. No client data or network needed."""
import base64
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
from contextlib import closing

FIX = Path(__file__).resolve().parent / "fixtures"
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
MARK = "SYNTHETIC-NEVER-LOG-b04c"
CHAT = "demo@chatroom"
TABLE = "Msg_" + hashlib.md5(CHAT.encode(), usedforsecurity=False).hexdigest()

def check(cond, reason):
    if not cond:
        raise AssertionError(reason)

def write_json(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")

def write_frames(path, objs):
    path.write_text("".join(json.dumps(obj, ensure_ascii=False) + "\n" for obj in objs), encoding="utf-8")

def fixture(root):
    # Synthetic data only. Layouts adapted from upstream paged-reader tests.
    root.mkdir()
    (root / "media").mkdir()
    (root / "media" / "a.png").write_bytes(PNG)
    manifest = {"fixture_version": 1, "dataset": "lab1", "sources": []}
    for i in [1, 2]:
        name = "wx%d.db" % i
        with closing(sqlite3.connect(root / name)) as db, db:
            db.execute("CREATE TABLE Name2Id(user_name TEXT)")
            db.execute("INSERT INTO Name2Id VALUES ('fictional')")
            schema = "(local_type INTEGER,create_time INTEGER,real_sender_id INTEGER,message_content BLOB,server_id TEXT,packed_info_data BLOB)"
            db.execute(f"CREATE TABLE {TABLE} " + schema)
            db.execute("CREATE TABLE Msg_unselected " + schema)
            db.execute("INSERT INTO Msg_unselected VALUES (1,100,1,'forbidden','DO_NOT_IMPORT',NULL)")
            db.execute(f"INSERT INTO {TABLE} VALUES(1,100,1,?,?,NULL)", (MARK.encode(), "w%d"%i))
            if i == 1:
                for sid, rel in [("im1","a.png"),("im2","a.png"),("im3","later.png")]:
                    meta = json.dumps({"fixture_media":rel}).encode()
                    db.execute(f"INSERT INTO {TABLE} VALUES(3,101,1,?,?,?)", (b"[image]",sid,meta))
                db.execute(f"INSERT INTO {TABLE} VALUES(987654,102,1,?,'odd',NULL)", (b"\x00\xff\xae",))
        manifest["sources"].append(dict(source="wechat",account="A",kind="group",peer=CHAT,file=name))
    with closing(sqlite3.connect(root / "qq.db")) as db, db:
        for kind,table,col in [("direct","c2c_msg_table","40030"),("group","group_msg_table","40021")]:
            fields = '"40001" INTEGER,"40050" REAL,"40090" TEXT,"40033" INTEGER,"40020" TEXT,"40800" BLOB'
            db.execute(f'CREATE TABLE {table} ({fields},"{col}" TEXT)')
            db.execute(f"INSERT INTO {table} VALUES(42,100.25,'demo',7,'peer',?,'123')", (b"hello",))
            manifest["sources"].append(dict(source="qq",account="A",kind=kind,peer="123",file="qq.db"))
    write_json(root / "manifest.json",manifest)

def fingerprint(path):
    return {str(p.relative_to(path)): hashlib.sha256(p.read_bytes()).digest()
            for p in path.rglob("*") if p.is_file()}

def selfcheck(root):
    check(len(json.loads((FIX/"inbox.json").read_text(encoding="utf-8")))==3,"inbox fixture")
    frames=[json.loads(x) for x in (FIX/"readback.ndjson").read_text(encoding="utf-8").splitlines()]
    check(len(frames)==2 and frames[1]["emitted"]==1 and frames[0]["record"]["ts"]==102,"window fixture")
    check(len(json.loads((root/"manifest.json").read_text())["sources"])==4,"scopes")
    for p in root.glob("*.db"):
        with closing(sqlite3.connect(p.as_uri()+"?mode=ro",uri=True)) as db:
            check(db.execute("PRAGMA integrity_check").fetchone()==("ok",),"source SQLite integrity")
    with closing(sqlite3.connect((root/"wx1.db").as_uri()+"?mode=ro",uri=True)) as db:
        check(db.execute(f"SELECT count(*) FROM {TABLE}").fetchone()[0]==5,"wx1 fixture")
    check(PNG.startswith(b"\x89PNG\r\n\x1a\n"),"png fixture")
    print("PASS fixtures only (no implementation tested)")

def acceptance(binary, work, root):
    env = dict(os.environ)
    for k in list(env):
        if k.startswith("MSG_TEST_"):
            del env[k]
    def call(*args, fail=False, fault=None):
        e=env.copy()
        if fault:
            e["MSG_TEST_FAULT"]=fault
        result=subprocess.run([str(binary),*map(str,args)],cwd=work,env=e,
                              stdin=subprocess.DEVNULL,capture_output=True,timeout=30)
        check(MARK.encode() not in result.stdout+result.stderr,"sensitive text in CLI output")
        check((result.returncode!=0)==fail, "unexpected status %d for %s"%(result.returncode,args[0]))
        return result.stdout
    def query(store, sql, params=()):
        with closing(sqlite3.connect((store/"archive.db").as_uri()+"?mode=ro",uri=True)) as db:
            return db.execute(sql,params).fetchall()
    def count(store,view="v_messages"):
        return query(store,"SELECT count(*) FROM "+view)[0][0]
    def sync(store,**kw):
        return call("sync","--source",root,"--store",store,"--page-size","1",**kw)
    def ingest(store,fmt,path,**kw):
        return call("import","--format",fmt,"--input",path,"--store",store,**kw)
    a=work/"archive"
    for _ in range(2):
        ingest(a,"inbox",FIX/"inbox.json")
    check(query(a,"SELECT source,count(*) FROM v_messages GROUP BY source ORDER BY source")==[("qq",1),("wechat",2)],"archive replay / source mapping")
    for _ in range(2):
        ingest(a,"window",FIX/"readback.ndjson")
    check(count(a)==4 and count(a,"v_events")==4,"window replay")
    print("PASS 01 upstream inbox + NDJSON replay")
    frames=[json.loads(x) for x in (FIX/"readback.ndjson").read_text(encoding="utf-8").splitlines()]
    frames[0]["event_id"]="a"*64
    frames[0]["record"].update(content=MARK,server_id="new-example",source_offset="wechat_server:new-example")
    bad=work/"bad.ndjson"
    write_frames(bad,frames[:1])
    ingest(a,"window",bad,fail=True)
    frames[1]["emitted"]=2
    write_frames(bad,frames)
    ingest(a,"window",bad,fail=True)
    check(count(a)==4 and count(a,"v_events")==4,"invalid window committed")
    print("PASS 02 incomplete and miscounted window rejected")
    store=work/"fixture-store"
    before=fingerprint(root)
    sync(store)
    check(fingerprint(root)==before,"source tree changed")
    check(count(store)==8 and count(store,"v_events")==8,"scope or page selection")
    check(query(store,"SELECT kind,source_id FROM v_messages WHERE source='qq' ORDER BY kind")==[("direct","42"),("group","42")],"QQ direct vs group")
    check(query(store,"SELECT source_id FROM v_messages WHERE text=? ORDER BY source_id",(MARK,))==[("w1",),("w2",)],"same text same second")
    check(query(store,"SELECT type,hex(raw) FROM v_messages WHERE source_id='odd'")==[("unknown","00FFAE")],"unknown BLOB lost")
    print("PASS 03 two shards, same-second multiplicity, QQ scopes, unknown bytes, read-only input")
    sha=hashlib.sha256(PNG).hexdigest()
    check(query(store,"SELECT status,sha256 FROM v_media ORDER BY source_id")==[("available",sha),("available",sha),("missing",None)],"media states")
    check((store/"objects"/sha).read_bytes()==PNG,"object bytes")
    (root/"media"/"later.png").write_bytes(PNG)
    sync(store)
    check(query(store,"SELECT count(*) FROM v_media WHERE status='available'")[0][0]==3,"media repair")
    check(count(store)==count(store,"v_events")==8,"media re-emitted messages")
    check(sum(p.is_file() for p in (store/"objects").rglob("*"))==1,"media content dedup")
    print("PASS 04 missing media repaired without duplicate messages or objects")
    with closing(sqlite3.connect(root/"wx2.db")) as db, db:
        db.execute(f"INSERT INTO {TABLE} VALUES(1,91,1,?,'late',NULL)",(b"out of order",))
    progress=query(store,"SELECT * FROM v_progress ORDER BY scope")
    check(len(progress)>0,"no persisted progress")
    sync(store,fail=True,fault="before_commit")
    check(count(store)==count(store,"v_events")==8 and query(store,"SELECT * FROM v_progress ORDER BY scope")==progress,"rollback")
    sync(store,fail=True,fault="after_commit")
    check(count(store)==count(store,"v_events")==9,"committed rows absent")
    sync(store)
    check(count(store)==count(store,"v_events")==9,"replay after commit")
    print("PASS 05 late insert, failure before commit and lost acknowledgement")
    ev=[json.loads(x) for x in call("events","--store",store,"--after","0").splitlines()]
    check(len(ev)==9 and len({v["message_key"] for v in ev})==9,"event identities")
    seq=[v["seq"] for v in ev]
    check(seq==sorted(set(seq)) and all(v["event"]=="message_created" for v in ev),"event ordering")
    tail=[json.loads(x) for x in call("events","--store",store,"--after",seq[-2]).splitlines()]
    check(tail==ev[-1:],"event cursor")
    print("PASS 06 event replay after reconnect")
    with closing(sqlite3.connect(root/"wx1.db")) as db, db:
        for sid,rel in [("escape","../outside.png"),("symlink","link.png")]:
            db.execute(f"INSERT INTO {TABLE} VALUES(3,109,1,?,?,?)",(b"[image]",sid,json.dumps({"fixture_media":rel}).encode()))
    (root/"outside.png").write_bytes(PNG+b"outside")
    (root/"media"/"link.png").symlink_to(root/"outside.png")
    sync(store)
    check(query(store,"SELECT status,sha256 FROM v_media WHERE source_id IN ('escape','symlink')")==[("rejected",None)]*2,"unsafe path accepted")
    check(sum(p.is_file() for p in (store/"objects").rglob("*"))==1,"escaped file copied")
    print("PASS 07 traversal and external symlink rejected")
    old=count(store)
    badmanifest=json.loads((root/"manifest.json").read_text())
    badmanifest["sources"][0]["file"]="../outside.png"
    write_json(root/"manifest.json",badmanifest)
    sync(store,fail=True)
    check(count(store)==count(store,"v_events")==old,"manifest failure leaked writes")
    print("PASS 08 invalid manifest rejected")

def main():
    if len(sys.argv)!=2:
        raise SystemExit("usage: python3 verify.py --self-check | /absolute/path/to/msg")
    with tempfile.TemporaryDirectory(prefix="msg-contract-") as tmp:
        work=Path(tmp).resolve()
        root=work/"input"
        fixture(root)
        selfcheck(root)
        if sys.argv[1]!="--self-check":
            acceptance(Path(sys.argv[1]).resolve(strict=True),work,root)

if __name__=="__main__":
    main()
