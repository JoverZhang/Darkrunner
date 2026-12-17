mod common;
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

struct Peer {
    driver: Child,
    input: BufReader<ChildStdout>,
    id: u64,
    session: Value,
}
impl Peer {
    fn start(lab: &Lab) -> Self {
        let mut driver = Command::new(DRIVER)
            .arg("--source")
            .arg(&lab.source)
            .current_dir(&lab.root)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = BufReader::new(driver.stdout.take().unwrap());
        Self {
            driver,
            input,
            id: 0,
            session: Value::Null,
        }
    }
    fn send(&mut self, body: Value) -> Value {
        self.id += 1;
        let frame = json!({"version":1,"request_id":self.id,"session":self.session,"body":body});
        writeln!(self.driver.stdin.as_mut().unwrap(), "{frame}").unwrap();
        let mut line = String::new();
        self.input.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "no driver response");
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["request_id"], self.id);
        assert_eq!(response["version"], 1);
        if self.id == 1 {
            self.session = response["session"].clone();
        }
        assert_eq!(response["session"], self.session);
        response["body"].clone()
    }
    fn open(&mut self) -> Value {
        self.send(json!({"Open":{"resume":[]}}))["Opened"].clone()
    }
    fn close(&mut self) {
        assert_eq!(self.send(json!("Close")), "Closed");
        assert!(self.driver.wait().unwrap().success());
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.driver.kill();
        let _ = self.driver.wait();
    }
}
fn read(scope: &Value, limit: u32) -> Value {
    json!({"ReadPage":{"scope":scope,"after":{"fixture_v1":0},"limit":limit}})
}

#[test]
fn open_read_both_platforms_and_close_from_unrelated_directory() {
    let lab = Lab::fixture();
    let mut p = Peer::start(&lab);
    let windows = p.open();
    assert!(p.session.as_u64().unwrap() > 0);
    assert_eq!(windows.as_array().unwrap().len(), 4);
    for (i, high) in [5, 1, 1, 1].into_iter().enumerate() {
        assert_eq!(windows[i]["high"]["fixture_v1"], high);
        assert_eq!(windows[i]["previous_anchor"], Value::Null);
    }
    let wx = json!({"dataset":"lab1","file":"wx1.db","chat":{"source":"wechat","account":"A","kind":"group","peer":CHAT}});
    let qq = json!({"dataset":"lab1","file":"qq.db","chat":{"source":"qq","account":"A","kind":"direct","peer":"123"}});
    for (scope, fields, more) in [
        (
            wx,
            json!({"wechat":{"local_type":1,"create_time":100,"real_sender_id":1,"user_name":"fictional","message_content":{"blob":STANDARD.encode(MARK)},"server_id":{"text":"w1"},"packed_info_data":"null"}}),
            true,
        ),
        (
            qq,
            json!({"qq":{"40001":{"integer":42},"40050":{"real":100.25},"40090":{"text":"demo"},"40033":{"integer":7},"40020":{"text":"peer"},"40800":{"blob":"aGVsbG8="},"peer":{"text":"123"}}}),
            false,
        ),
    ] {
        let page = p.send(read(&scope, 1));
        assert_eq!(
            page,
            json!({"Page":{"scope":scope,"rows":[{"position":{"fixture_v1":1},"fields":fields}],"next":{"fixture_v1":1},"has_more":more}})
        );
    }
    p.close();
}
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::unix::fs::{PermissionsExt, symlink},
};

fn refused(lab: &Lab, reason: &str) {
    let before = fingerprint(&lab.source);
    assert_eq!(
        Peer::start(lab).send(json!({"Open":{"resume":[]}})),
        json!({"Failed":reason})
    );
    assert_eq!(fingerprint(&lab.source), before);
}
#[test]
fn preflight_enforces_physical_selections_paths_layout_and_readonly_sqlite() {
    let lab = Lab::fixture();
    let original = lab.manifest();
    for (edit, code) in [
        ("duplicate", "duplicate_scope"),
        ("account", "binding"),
        ("kind", "selection"),
        ("file", "path"),
        ("absolute", "path"),
        ("symlink", "path"),
    ] {
        let mut m = original.clone();
        let mut entry = m["sources"][0].clone();
        match edit {
            "account" => entry["account"] = json!("other"),
            "kind" => entry["kind"] = json!("direct"),
            "file" => entry["file"] = json!("../outside.db"),
            "absolute" => entry["file"] = json!(lab.source.join("wx1.db")),
            "symlink" => {
                symlink(&lab.source, lab.source.join("link")).unwrap();
                entry["file"] = json!("link/wx1.db");
            }
            _ => {}
        }
        m["sources"].as_array_mut().unwrap().push(entry);
        lab.put_manifest(&m);
        refused(&lab, code);
    }
    lab.put_manifest(&original);
    let db = lab.source.join("qq.db");
    let bytes = fs::read(&db).unwrap();
    for off in [18, 19] {
        let mut bad = bytes.clone();
        bad[off] = 2;
        fs::write(&db, bad).unwrap();
        refused(&lab, "sqlite_header");
    }
    fs::write(&db, &bytes).unwrap();
    for suffix in ["wal", "shm", "journal"] {
        let path = lab.source.join(format!("qq.db-{suffix}"));
        fs::write(&path, b"leftover").unwrap();
        refused(&lab, "sqlite_companion");
        fs::remove_file(path).unwrap();
    }
    lab.shard("qq.db")
        .execute_batch("ALTER TABLE group_msg_table DROP COLUMN \"40001\"")
        .unwrap();
    refused(&lab, "layout");
    fs::write(&db, &bytes).unwrap();
    fs::set_permissions(&lab.source, fs::Permissions::from_mode(0o500)).unwrap();
    let before = fingerprint(&lab.source);
    let mut p = Peer::start(&lab);
    let windows = p.open();
    assert_eq!(windows[3]["high"]["fixture_v1"], 1);
    p.close();
    assert_eq!(fingerprint(&lab.source), before);
    fs::set_permissions(&lab.source, fs::Permissions::from_mode(0o700)).unwrap();
}
#[test]
fn last_row_must_still_exist_and_match_the_seeded_checkpoint() {
    let lab = Lab::fixture();
    let mut p = Peer::start(&lab);
    let w = p.open();
    let scope = &w[0]["scope"];
    let row = p.send(read(scope, 1))["Page"]["rows"][0].clone();
    p.close();
    let anchor = hex::encode(Sha256::digest(serde_json::to_vec(&row).unwrap()));
    let open =
        json!({"Open":{"resume":[{"scope":scope,"position":{"fixture_v1":1},"anchor":anchor}]}});
    let mut resume = Peer::start(&lab);
    assert_eq!(
        resume.send(open.clone())["Opened"][0]["previous_anchor"],
        anchor
    );
    resume.close();
    for sql in [
        format!("UPDATE {WX} SET create_time=1 WHERE rowid=1"),
        format!("DELETE FROM {WX} WHERE rowid=1"),
    ] {
        lab.shard("wx1.db").execute_batch(&sql).unwrap();
        assert_eq!(
            Peer::start(&lab).send(open.clone()),
            json!({"Failed":"anchor"})
        );
    }
}

#[test]
fn exact_and_oversize_page_field_and_encoded_frame_limits() {
    let lab = Lab::fixture();
    let mut p = Peer::start(&lab);
    let w = p.open();
    let scope = &w[0]["scope"];
    let page = p.send(read(scope, 32));
    assert_eq!(page["Page"]["rows"].as_array().unwrap().len(), 5);
    assert_eq!(p.send(read(scope, 33)), json!({"Failed":"page_limit"}));
    for size in [65536, 65537] {
        lab.shard("wx1.db")
            .execute(
                &format!("UPDATE {WX} SET message_content=zeroblob(?) WHERE rowid=1"),
                [size],
            )
            .unwrap();
        let mut p = Peer::start(&lab);
        p.open();
        let reply = p.send(read(scope, 1));
        if size == 65536 {
            let blob = reply["Page"]["rows"][0]["fields"]["wechat"]["message_content"]["blob"]
                .as_str()
                .unwrap();
            assert_eq!(STANDARD.decode(blob).unwrap(), vec![0; 65536]);
            p.close();
        } else {
            assert_eq!(reply, json!({"Failed":"field_limit"}));
        }
    }
    for size in [1048576, 1048577] {
        let mut p = Peer::start(&lab);
        let mut line =
            json!({"version":1,"request_id":1,"session":null,"body":{"Open":{"resume":[]}}})
                .to_string()
                .into_bytes();
        line.resize(size, b' ');
        line.push(b'\n');
        p.driver.stdin.as_mut().unwrap().write_all(&line).unwrap();
        if size == 1048576 {
            let mut reply = String::new();
            p.input.read_line(&mut reply).unwrap();
            assert!(reply.contains("Opened"));
        } else {
            assert!(!p.driver.wait().unwrap().success());
            let mut stderr = String::new();
            p.driver
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            assert_eq!(stderr, "frame_limit\n");
        }
    }
}
#[test]
fn only_registered_scopes_and_matching_envelopes_are_accepted() {
    let lab = Lab::fixture();
    for (k, v) in [
        ("version", json!(2)),
        ("request_id", json!(1)),
        ("session", json!(0)),
    ] {
        let mut peer = Peer::start(&lab);
        peer.open();
        let mut frame = json!({"version":1,"request_id":2,"session":peer.session,"body":"Close"});
        frame[k] = v;
        writeln!(peer.driver.stdin.as_mut().unwrap(), "{frame}").unwrap();
        assert!(!peer.driver.wait().unwrap().success());
        let mut err = String::new();
        peer.driver
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert_eq!(err, "protocol\n");
    }
    let mut p = Peer::start(&lab);
    let mut w = p.open();
    w[0]["scope"]["chat"]["account"] = json!("other");
    assert_eq!(p.send(read(&w[0]["scope"], 1)), json!({"Failed":"scope"}));
}
#[test]
fn media_requires_a_registered_row_and_bounded_request() {
    let lab = Lab::fixture();
    let data = vec![65; 65_537];
    fs::write(lab.source.join("media/a.png"), &data).unwrap();
    let mut peer = Peer::start(&lab);
    let w = peer.open();
    let scope = &w[0]["scope"];
    let page = peer.send(read(scope, 2));
    let row = &page["Page"]["rows"][1];
    let hash = hex::encode(Sha256::digest(serde_json::to_vec(row).unwrap()));
    let item = json!({"scope":scope,"row_hash":hash,"position":row["position"]});
    let mut bad = item.clone();
    bad["row_hash"] = json!("0".repeat(64));
    assert_eq!(
        peer.send(json!({"ReadMedia":{"item":bad,"offset":0,"limit":1}})),
        json!({"Media":"Rejected"})
    );
    let first = peer.send(json!({"ReadMedia":{"item":item,"offset":0,"limit":65536}}));
    assert_eq!(
        first,
        json!({"Media":{"Chunk":{"total":65537,"offset":0,"eof":false,"bytes":STANDARD.encode(&data[..65536])}}})
    );
    let last = peer.send(json!({"ReadMedia":{"item":item,"offset":65536,"limit":1}}));
    assert_eq!(
        last,
        json!({"Media":{"Chunk":{"total":65537,"offset":65536,"eof":true,"bytes":"QQ=="}}})
    );
    assert_eq!(
        peer.send(json!({"ReadMedia":{"item":item,"offset":0,"limit":65537}})),
        json!({"Failed":"block_limit"})
    );
}

#[test]
fn open_checks_the_declared_affinity_of_each_selected_table() {
    let wrong_type = format!(
        "ALTER TABLE {WX} DROP COLUMN local_type;
         ALTER TABLE {WX} ADD COLUMN local_type NUMERIC"
    );
    for (file, sql) in [
        (
            "wx1.db",
            "DROP TABLE Name2Id; CREATE TABLE Name2Id(user_name BLOB)",
        ),
        ("wx2.db", wrong_type.as_str()),
        (
            "qq.db",
            r#"ALTER TABLE c2c_msg_table DROP COLUMN "40050";
               ALTER TABLE c2c_msg_table ADD COLUMN "40050" TEXT"#,
        ),
        (
            "qq.db",
            r#"ALTER TABLE group_msg_table DROP COLUMN "40800";
               ALTER TABLE group_msg_table ADD COLUMN "40800" INTEGER"#,
        ),
    ] {
        let lab = Lab::fixture();
        lab.shard(file).execute_batch(sql).unwrap();
        refused(&lab, "layout");
    }
    let lab = Lab::fixture();
    lab.shard("qq.db")
        .execute_batch(
            r#"
        ALTER TABLE c2c_msg_table RENAME TO original;
        CREATE TABLE c2c_msg_table (
            "40001" BIGINT, "40050" DOUBLE PRECISION, "40090" CLOB,
            "40033" INT, "40020" VARCHAR, "40800", "40030" CHAR(3)
        );
        INSERT INTO c2c_msg_table SELECT * FROM original;
    "#,
        )
        .unwrap();
    let mut peer = Peer::start(&lab);
    let windows = peer.open();
    let page = peer.send(read(&windows[2]["scope"], 1));
    assert_eq!(
        page["Page"]["rows"][0]["fields"]["qq"]["40050"]["real"],
        100.25
    );
    assert_eq!(
        page["Page"]["rows"][0]["fields"]["qq"]["40800"]["blob"],
        "aGVsbG8="
    );
    peer.close();
}
