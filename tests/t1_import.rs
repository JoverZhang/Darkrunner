mod common;
use common::*;
use serde_json::Value;
use std::{fs, path::Path};

#[test]
fn replay_originals_and_translations_then_read_without_inputs_or_driver() {
    for dir in ["acceptance/fixtures", "examples"] {
        let lab = Lab::new();
        let mut expected = Vec::new();
        for (fmt, name) in [("inbox", "inbox.json"), ("window", "readback.ndjson")] {
            let file = lab.root.join("input");
            fs::copy(Path::new(dir).join(name), &file).unwrap();
            for _ in 0..2 {
                ok(&mut lab.import(fmt, &file));
            }
            let bytes = fs::read_to_string(&file).unwrap();
            if fmt == "inbox" {
                expected.extend(serde_json::from_str::<Vec<Value>>(&bytes).unwrap());
            } else {
                let first: Value = serde_json::from_str(bytes.lines().next().unwrap()).unwrap();
                expected.push(first["record"].clone());
            }
            fs::remove_file(file).unwrap();
        }
        install_msg(&lab.root.join("msg"));
        let events = lab.events(0);
        assert_eq!(events, lab.sql_events());
        assert_eq!(events.len(), 4);
        let db = lab.db();
        let mut read=db.prepare("SELECT source,account,kind,peer,source_id,text,raw FROM v_messages WHERE message_key=?").unwrap();
        for (i, row) in expected.iter().enumerate() {
            let key = events[i]["message_key"].as_str().unwrap();
            assert_eq!(hex::decode(key).unwrap().len(), 32);
            let actual = read
                .query_row([key], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Vec<u8>>(6)?,
                    ))
                })
                .unwrap();
            assert_eq!(actual.0, if i == 2 { "qq" } else { "wechat" });
            assert_eq!(actual.1, "demo-owner");
            assert_eq!(actual.2, row["conversation_type"]);
            assert_eq!(actual.3, row["conversation_id"]);
            assert_eq!(actual.4.as_deref(), (i == 3).then_some("synthetic-example"));
            assert_eq!(actual.5, row["content"]);
            assert_eq!(actual.6, row["content"].as_str().unwrap().as_bytes());
        }
        assert_eq!(lab.events(events[1]["seq"].as_i64().unwrap()), events[2..]);
    }
}
use serde_json::json;

fn row() -> Value {
    json!({"account_id":"a","conversation_type":"direct","conversation_id":"c","chat_room":"display","ts":10,"content":"one\ntwo\n","is_self":true,"sender_wxid":"alice","extra":{"flag":4}})
}
fn ingest(lab: &Lab, rows: &[Value], error: Option<&str>) {
    let path = lab.root.join("input");
    fs::write(&path, serde_json::to_vec(rows).unwrap()).unwrap();
    let mut cmd = lab.import("inbox", &path);
    if let Some(e) = error {
        fails(&mut cmd, e);
    } else {
        ok(&mut cmd);
    }
}
fn window(lab: &Lab, rows: &[Value], error: Option<&str>) {
    let path = lab.root.join("window");
    fs::write(
        &path,
        rows.iter().map(|v| format!("{v}\n")).collect::<String>(),
    )
    .unwrap();
    let mut cmd = lab.import("window", &path);
    if let Some(e) = error {
        fails(&mut cmd, e);
    } else {
        ok(&mut cmd);
    }
}
fn frame(id: &str) -> Value {
    json!({"event":"message","source":"wechat","event_id":id,"record":row(),"observed_at":8})
}
fn end(records: u64, emitted: u64) -> Value {
    json!({"event":"window_end","source":"wechat","coverage":"local_only","records":records,"emitted":emitted,"since":10,"until":11})
}

#[test]
fn whole_file_rejection_and_inclusive_window_boundaries() {
    let lab = Lab::new();
    ingest(&lab, &[], None);
    let mut bad = row();
    bad["chat_uid"] = json!("ambiguous");
    ingest(&lab, &[row(), bad], Some("channel"));
    let a = frame("start");
    let mut b = frame("end");
    b["record"]["ts"] = json!(11);
    let mut cases = vec![
        vec![a.clone(), end(2, 2)],
        vec![a.clone(), b.clone(), end(1, 2)],
        vec![a.clone()],
        vec![a.clone(), end(1, 1), b.clone()],
        vec![end(0, 0), end(0, 0)],
    ];
    for (key, val) in [
        ("ts", json!(9)),
        ("ts", json!(12)),
        ("account_id", json!("b")),
        ("conversation_id", json!("d")),
        ("conversation_type", json!("group")),
    ] {
        let mut altered = b.clone();
        altered["record"][key] = val;
        cases.push(vec![a.clone(), altered, end(2, 2)]);
    }
    for (key, val) in [
        ("records", json!(-1)),
        ("emitted", json!(-1)),
        ("source", json!("qq")),
        ("coverage", json!("complete")),
        ("since", json!(12)),
        ("event", json!("other")),
    ] {
        let mut tail = end(1, 1);
        tail[key] = val;
        cases.push(vec![a.clone(), tail]);
    }
    for invalid in cases {
        window(&lab, &invalid, Some("window"));
        assert!(lab.sql_events().is_empty());
        assert_eq!(
            lab.db()
                .query_row("SELECT count(*) FROM v_messages", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    window(&lab, &[end(0, 0)], None);
    window(&lab, &[a.clone(), end(2, 1)], None);
    window(&lab, &[a, b, end(2, 2)], None);
    assert_eq!(lab.events(0).len(), 2);
    let record: String = lab
        .db()
        .query_row(
            "SELECT record FROM v_messages WHERE text=? AND event_id='end'",
            ["one\ntwo\n"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&record).unwrap()["record"]["extra"]["flag"],
        4
    );
}
#[test]
fn archive_namespaces_exact_ids_and_atomic_conflicts() {
    let lab = Lab::new();
    let mut rows = vec![row(), row()];
    for id in [
        json!(null),
        json!(0),
        json!("0"),
        json!(""),
        json!("0042"),
        json!(42),
        json!("42"),
        json!(9007199254740992u64),
        json!(9007199254740993u64),
    ] {
        let mut x = row();
        x["server_id"] = id;
        rows.push(x)
    }
    let mut qq = row();
    qq.as_object_mut().unwrap().remove("chat_room");
    qq["chat_uid"] = json!("c");
    qq["msg_id"] = json!(42);
    rows.push(qq);
    for _ in 0..2 {
        ingest(&lab, &rows, None);
    }
    let ids: Vec<_> = lab
        .db()
        .prepare("SELECT coalesce(source_id,'-') FROM v_messages ORDER BY 1")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        ids,
        [
            "-",
            "-",
            "-",
            "-",
            "-",
            "-",
            "0042",
            "42",
            "42",
            "9007199254740992",
            "9007199254740993"
        ]
    );
    for id in [json!(false), json!(true), json!(42.0), json!(42.5)] {
        let mut x = row();
        x["server_id"] = id;
        ingest(&lab, &[row(), x], Some("invalid_id"));
    }
    let mut message = frame("w");
    message["record"]["server_id"] = json!(42);
    let weak = frame("42");
    window(&lab, &[weak.clone(), message.clone(), end(2, 2)], None);
    message["observed_at"] = json!(12);
    window(&lab, &[weak, message.clone(), end(2, 2)], None);
    let before = lab.sql_events();
    assert_eq!(before.len(), 13);
    for (key, val) in [
        ("content", json!("changed")),
        ("ts", json!(11)),
        ("is_self", json!(false)),
        ("sender_wxid", json!("bob")),
        ("msg_type", json!(3)),
        ("packed_info_data", json!({"fixture_media":"file"})),
    ] {
        let mut conflict = message.clone();
        conflict["record"][key] = val;
        window(&lab, &[frame("new"), conflict, end(2, 2)], Some("conflict"));
        assert_eq!(lab.sql_events(), before);
    }
    let mut absent = message;
    absent["record"].as_object_mut().unwrap().remove("is_self");
    window(&lab, &[absent, end(1, 1)], Some("conflict"));
    assert_eq!(lab.events(0), before);
}

#[test]
fn events_span_multiple_pages_and_resume_at_a_midpoint_or_end() {
    let lab = Lab::new();
    ingest(&lab, &vec![row(); 389], None);
    let all = lab.sql_events();
    assert_eq!(all.len(), 389);
    assert_eq!(lab.events(0), all);
    assert_eq!(lab.events(all[150]["seq"].as_i64().unwrap()), all[151..]);
    assert!(
        lab.events(all.last().unwrap()["seq"].as_i64().unwrap())
            .is_empty()
    );
}
#[test]
fn fractional_timestamp_on_the_far_side_of_a_boundary_is_not_rounded_away() {
    let lab = Lab::new();
    let mut message = frame("high-resolution");
    message["record"]["ts"] = serde_json::from_str("1700000000.0000001").unwrap();
    let mut tail = end(1, 1);
    tail["until"] = json!(1700000000);
    window(&lab, &[message.clone(), tail.clone()], Some("window"));
    tail["until"] = json!(1700000001);
    window(&lab, &[message.clone(), tail.clone()], None);
    message["record"]["ts"] = serde_json::from_str("1700000000.00000010").unwrap();
    window(&lab, &[message.clone(), tail.clone()], None);
    message["record"]["ts"] = json!(1700000000);
    window(&lab, &[message, tail], Some("conflict"));
    assert_eq!(lab.events(0).len(), 1);
}

#[test]
fn import_inside_store_preserves_inputs_and_never_opens_sqlite() {
    use std::os::unix::fs::DirBuilderExt;
    let original = fs::read("examples/inbox.json").unwrap();
    for name in [
        "archive.db-journal",
        "archive.db-wal",
        "archive.db-shm",
        "nested/input.json",
    ] {
        let lab = Lab::new();
        let file = lab.store.join(name);
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(file.parent().unwrap())
            .unwrap();
        fs::write(&file, &original).unwrap();
        let relative = Path::new("./store/.").join(name);
        let out = lab.import("inbox", &relative).output().unwrap();
        assert!(
            file.is_file(),
            "input was removed with status {}",
            out.status
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(out.stderr, b"overlap\n");
        assert!(!out.status.success());
        assert!(!lab.store.join("archive.db").exists());
        let disjoint = lab.root.join("store-input.json");
        fs::rename(&file, &disjoint).unwrap();
        ok(&mut lab.import("inbox", &disjoint));
        assert_eq!(lab.sql_events().len(), 3);
        assert_eq!(fs::read(disjoint).unwrap(), original);
    }
    let lab = Lab::new();
    fs::write(&lab.store, &original).unwrap();
    fails(&mut lab.import("inbox", &lab.store), "overlap");
    assert_eq!(fs::read(&lab.store).unwrap(), original);
}
