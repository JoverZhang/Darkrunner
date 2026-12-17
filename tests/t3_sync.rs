mod common;
use common::*;

#[test]
fn fixture_replay_keeps_raw_rows_media_and_independent_progress() {
    let lab = Lab::fixture();
    let before = fingerprint(&lab.source);
    ok(&mut lab.sync(1));
    let events = lab.events(0);
    let mut m = lab.manifest();
    m["sources"].as_array_mut().unwrap().reverse();
    lab.put_manifest(&m);
    ok(&mut lab.sync(3));
    m["sources"].as_array_mut().unwrap().reverse();
    lab.put_manifest(&m);
    assert_eq!(
        lab.ids(),
        ["w1", "im1", "im2", "im3", "odd", "w2", "42", "42"]
    );
    assert_eq!(lab.sql_events(), events);
    assert_eq!(events.len(), 8);
    assert_eq!(
        lab.progress(),
        [
            ("qq.db".into(), "direct".into(), 1),
            ("qq.db".into(), "group".into(), 1),
            ("wx1.db".into(), "group".into(), 5),
            ("wx2.db".into(), "group".into(), 1)
        ]
    );
    assert_eq!(
        lab.media().iter().map(|x| x.0.as_str()).collect::<Vec<_>>(),
        ["im1", "im2", "im3"]
    );
    assert_eq!(
        lab.db()
            .query_row(
                "SELECT type,raw_type,hex(raw) FROM v_messages WHERE source_id='odd'",
                [],
                |r| Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?
                ))
            )
            .unwrap(),
        ("unknown".into(), 987654, "00FFAE".into())
    );
    assert_eq!(
        lab.db()
            .query_row(
                "SELECT timestamp FROM v_messages WHERE kind='direct'",
                [],
                |r| r.get::<_, f64>(0)
            )
            .unwrap(),
        100.25
    );
    for (path, bytes) in before {
        if !path.ends_with("manifest.json") {
            assert_eq!(std::fs::read(path).unwrap(), bytes);
        }
    }
}
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn p1_missing_or_empty_mapping_keeps_the_middle_row() {
    for size in [1, 3] {
        for empty in [false, true] {
            let lab = Lab::fixture();
            lab.select(&[1]);
            lab.append("wx2.db", "middle", 101, b"M");
            lab.append("wx2.db", "last", 102, b"L");
            let db = lab.shard("wx2.db");
            db.execute_batch(&format!("UPDATE {WX} SET real_sender_id=9 WHERE rowid=2"))
                .unwrap();
            if empty {
                db.execute("INSERT INTO Name2Id(rowid,user_name) VALUES(9,'')", [])
                    .unwrap();
            }
            for _ in 0..2 {
                let run = lab.sync(size).output().unwrap();
                assert_eq!(lab.ids(), ["w2", "middle", "last"], "missing middle row");
                assert!(run.status.success());
                assert_eq!(lab.progress(), [("wx2.db".into(), "group".into(), 3)]);
                assert_eq!(lab.events(0), lab.sql_events());
                let (record, sender): (String, String) = lab
                    .db()
                    .query_row(
                        "SELECT record,sender FROM v_messages WHERE source_id='middle'",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap();
                let row: Value = serde_json::from_str(&record).unwrap();
                assert_eq!(row["fields"]["wechat"]["real_sender_id"], 9);
                assert!(row["fields"]["wechat"]["user_name"].is_null());
                assert_eq!(sender, r#"["local","wx2.db",9]"#);
            }
        }
    }
}

#[test]
fn p1_mapped_sender_replays_across_shards_but_local_weak_keys_do_not() {
    let lab = Lab::fixture();
    lab.select(&[0, 1]);
    lab.shard("wx1.db")
        .execute_batch(&format!("DELETE FROM {WX} WHERE rowid>1"))
        .unwrap();
    lab.shard("wx2.db")
        .execute_batch(&format!(
            "UPDATE Name2Id SET rowid=7; UPDATE {WX} SET real_sender_id=7,server_id='w1'"
        ))
        .unwrap();
    for file in ["wx1.db", "wx2.db"] {
        lab.append(file, "0", 77, b"weak");
    }
    ok(&mut lab.sync(1));
    ok(&mut lab.sync(3));
    assert_eq!(lab.ids(), ["w1", "-", "-"]);
    assert_eq!(
        lab.progress(),
        [
            ("wx1.db".into(), "group".into(), 2),
            ("wx2.db".into(), "group".into(), 2)
        ]
    );
    let accounts = Lab::fixture();
    accounts.select(&[0, 1]);
    let mut m = accounts.manifest();
    m["sources"][1]["account"] = json!("B");
    accounts.put_manifest(&m);
    accounts
        .shard("wx2.db")
        .execute_batch(&format!("UPDATE {WX} SET server_id='w1'"))
        .unwrap();
    ok(&mut accounts.sync(3));
    let owners: Vec<String> = accounts
        .db()
        .prepare("SELECT account FROM v_messages WHERE source_id='w1' ORDER BY account")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(owners, ["A", "B"]);
}

#[test]
fn p2_sparse_peer_selection_and_same_number_group_preserve_all_bytes() {
    for size in [1, 3] {
        let lab = Lab::fixture();
        lab.select(&[2, 3]);
        let db = lab.shard("qq.db");
        db.execute_batch("UPDATE group_msg_table SET \"40800\"=x'67726f7570'")
            .unwrap();
        for (position, id, peer, body) in [
            (2, 11, "other", "foreign"),
            (5, 43, "123", "first"),
            (7, 44, "123", "second"),
            (9, 45, "123", "third"),
            (12, 12, "other", "foreign"),
        ] {
            db.execute(
                "INSERT INTO c2c_msg_table VALUES(?,100.25,'demo',7,'peer',?,?)",
                rusqlite::params![id, body.as_bytes(), peer],
            )
            .unwrap();
            db.execute(
                "UPDATE c2c_msg_table SET rowid=? WHERE \"40001\"=?",
                [position, id],
            )
            .unwrap();
        }
        ok(&mut lab.sync(size));
        ok(&mut lab.sync(size));
        let rows: Vec<_> = lab
            .db()
            .prepare("SELECT kind,peer,source_id,text,raw FROM v_messages ORDER BY kind,source_id")
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Vec<u8>>(4)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let expected = [
            ("direct", "42", "hello"),
            ("direct", "43", "first"),
            ("direct", "44", "second"),
            ("direct", "45", "third"),
            ("group", "42", "group"),
        ];
        assert_eq!(rows.len(), expected.len());
        for (row, (kind, id, text)) in rows.iter().zip(expected) {
            assert_eq!(
                row,
                &(
                    kind.to_string(),
                    "123".into(),
                    id.to_string(),
                    text.to_string(),
                    text.as_bytes().to_vec()
                )
            );
        }
        assert_eq!(
            lab.progress(),
            [
                ("qq.db".into(), "direct".into(), 9),
                ("qq.db".into(), "group".into(), 1)
            ]
        );
        assert_eq!(lab.events(0), lab.sql_events());
    }
}

#[test]
fn qq_uid_fallback_and_adjacent_exact_integer_ids() {
    let lab = Lab::fixture();
    lab.select(&[2]);
    let db = lab.shard("qq.db");
    db.execute_batch(
        r#"
        UPDATE c2c_msg_table SET "40020"='7';
        INSERT INTO c2c_msg_table VALUES(42,100.25,'demo',99,'7',x'68656c6c6f','123');
        INSERT INTO c2c_msg_table VALUES(9007199254740992,100.25,'demo',7,'',x'61','123');
        INSERT INTO c2c_msg_table VALUES(9007199254740993,100.25,'demo',0,'7',x'62','123');"#,
    )
    .unwrap();
    ok(&mut lab.sync(2));
    assert_eq!(lab.ids(), ["42", "9007199254740992", "9007199254740993"]);
    let prior = lab.events(0);
    for (id, uid, uin, error) in [
        ("42", "other", 7, "conflict"),
        ("42", "", 7, "conflict"),
        ("43", "", 0, "sender"),
        ("42.5", "7", 7, "invalid_id"),
    ] {
        db.execute(
            "INSERT INTO c2c_msg_table VALUES(?,100.25,'demo',?,?,x'68656c6c6f','123')",
            rusqlite::params![id, uin, uid],
        )
        .unwrap();
        fails(&mut lab.sync(3), error);
        assert_eq!(lab.events(0), prior);
        assert_eq!(lab.progress()[0].2, 4);
        db.execute("DELETE FROM c2c_msg_table WHERE rowid=5", [])
            .unwrap();
    }
    db.execute_batch("INSERT INTO c2c_msg_table VALUES(43,100.25,'demo',7,NULL,x'63','123')")
        .unwrap();
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids().last().unwrap(), "43");
    let record: String = lab
        .db()
        .query_row(
            "SELECT record FROM v_messages WHERE source_id='42'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let raw: Value = serde_json::from_str(&record).unwrap();
    assert_eq!(raw["fields"]["qq"]["40020"]["text"], "7");
    assert_eq!(raw["fields"]["qq"]["40033"]["integer"], 7);
}

#[test]
fn conflict_on_page_three_retains_only_the_first_two_pages() {
    let lab = Lab::fixture();
    lab.select(&[1]);
    for id in ["a", "b", "c", "d"] {
        lab.append("wx2.db", id, 100, b"message");
    }
    lab.append("wx2.db", "a", 100, b"conflict");
    fails(&mut lab.sync(2), "conflict");
    assert_eq!(lab.ids(), ["w2", "a", "b", "c"]);
    assert_eq!(lab.progress()[0].2, 4);
    lab.shard("wx2.db")
        .execute_batch(&format!("UPDATE {WX} SET server_id='e' WHERE rowid=6"))
        .unwrap();
    ok(&mut lab.sync(2));
    assert_eq!(lab.ids(), ["w2", "a", "b", "c", "d", "e"]);
}

#[test]
fn empty_round_binds_dataset_and_manifest_before_later_append() {
    let lab = Lab::fixture();
    lab.select(&[0, 1]);
    for file in ["wx1.db", "wx2.db"] {
        lab.shard(file)
            .execute_batch(&format!("DELETE FROM {WX}"))
            .unwrap();
    }
    ok(&mut lab.sync(3));
    assert!(lab.progress().is_empty() && lab.events(0).is_empty());
    let original = lab.manifest();
    let mut other = original.clone();
    other["dataset"] = json!("different");
    lab.put_manifest(&other);
    fails(&mut lab.sync(1), "manifest_changed");
    lab.put_manifest(&original);
    lab.select(&[1]);
    fails(&mut lab.sync(1), "manifest_changed");
    lab.put_manifest(&original);
    lab.append("wx2.db", "arrival", 10, b"late");
    ok(&mut lab.sync(1));
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["arrival"]);
    assert_eq!(lab.progress(), [("wx2.db".into(), "group".into(), 1)]);
}

#[test]
fn late_shard_failure_blocks_earlier_appends_and_retries_cleanly() {
    let lab = Lab::fixture();
    ok(&mut lab.sync(3));
    let baseline = lab.events(0);
    let progress = lab.progress();
    let media = lab.media();
    lab.append("wx1.db", "new", 99, b"fresh");
    let file = lab.source.join("qq.db");
    let bytes = fs::read(&file).unwrap();
    for (sql, code) in [
        ("DELETE FROM group_msg_table", "watermark"),
        ("UPDATE group_msg_table SET \"40800\"=x'ff'", "anchor"),
        (
            "ALTER TABLE group_msg_table DROP COLUMN \"40001\"",
            "layout",
        ),
        ("PRAGMA journal_mode=WAL", "sqlite_header"),
    ] {
        lab.shard("qq.db").execute_batch(sql).unwrap();
        let before = fingerprint(&lab.source);
        fails(&mut lab.sync(1), code);
        assert_eq!(fingerprint(&lab.source), before);
        assert_eq!(lab.sql_events(), baseline);
        assert_eq!(lab.progress(), progress);
        assert_eq!(lab.media(), media);
        fs::write(&file, &bytes).unwrap();
    }
    fs::write(lab.source.join("qq.db-journal"), b"leftover").unwrap();
    let before = fingerprint(&lab.source);
    fails(&mut lab.sync(1), "sqlite_companion");
    assert_eq!(fingerprint(&lab.source), before);
    assert_eq!(lab.sql_events(), baseline);
    fs::remove_file(lab.source.join("qq.db-journal")).unwrap();
    fs::set_permissions(&lab.source, fs::Permissions::from_mode(0o500)).unwrap();
    ok(&mut lab.sync(1));
    fs::set_permissions(&lab.source, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(lab.ids().last().unwrap(), "new");
}

fn assert_no_store_outputs(lab: &Lab) {
    if lab.store.exists() {
        let entries: Vec<_> = fs::read_dir(&lab.store)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(
            entries.is_empty(),
            "output before preflight completed {entries:?}"
        );
    }
}

#[test]
fn fresh_round_rejects_external_database_or_duplicate_owner_before_binding() {
    let lab = Lab::fixture();
    lab.select(&[0, 1]);
    let original = lab.manifest();
    let other = lab.root.join("outside.db");
    fs::rename(lab.source.join("wx2.db"), &other).unwrap();
    let bytes = fs::read(&other).unwrap();
    for (file, code) in [("../outside.db", "path"), ("wx1.db", "binding")] {
        let mut m = original.clone();
        m["sources"][1]["file"] = json!(file);
        m["sources"][1]["account"] = json!("B");
        lab.put_manifest(&m);
        fails(&mut lab.sync(1), code);
        assert_no_store_outputs(&lab);
        assert_eq!(fs::read(&other).unwrap(), bytes);
    }
    fs::copy(&other, lab.source.join("wx2.db")).unwrap();
    lab.put_manifest(&original);
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["w1", "im1", "im2", "im3", "odd", "w2"]);
}
fn seeded() -> Lab {
    let lab = Lab::fixture();
    lab.select(&[1]);
    ok(&mut lab.sync(1));
    for id in ["two", "three", "four"] {
        lab.append("wx2.db", id, 50, b"next");
    }
    lab
}

#[test]
fn p2_bad_next_cannot_skip_the_unconsumed_row() {
    let lab = seeded();
    let result = lab.with_peer("bad_next", 1).output().unwrap();
    lab.assert_hit_and_reaped("bad_next");
    assert_eq!(lab.progress()[0].2, 1, "accepted prefetch cursor");
    assert_eq!(lab.ids(), ["w2"]);
    assert!(!result.status.success());
    assert_eq!(result.stderr, b"next\n");
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["w2", "two", "three", "four"]);
}

#[test]
fn malformed_pages_and_envelopes_fail_closed_reap_and_resume() {
    let lab = seeded();
    let before = lab.events(0);
    for (mode, size, code) in [
        ("window", 1, "watermark"),
        ("anchor", 1, "anchor"),
        ("stale", 1, "next"),
        ("more", 1, "has_more"),
        ("empty", 1, "empty_page"),
        ("wrong_scope", 1, "page"),
        ("high", 1, "row_order"),
        ("order", 2, "row_order"),
        ("short", 2, "has_more"),
        ("too_many", 1, "page"),
        ("page_limit", 1, "page_limit"),
        ("version", 1, "protocol"),
        ("id", 1, "protocol"),
        ("session", 1, "session"),
        ("truncated", 1, "truncated"),
        ("oversize_frame", 1, "frame_limit"),
        ("oversize_field", 1, "field_limit"),
        ("timeout", 1, "driver_timeout"),
    ] {
        fails(&mut lab.with_peer(mode, size), code);
        lab.assert_hit_and_reaped(mode);
        assert_eq!(lab.sql_events(), before);
        assert_eq!(lab.progress()[0].2, 1);
    }
    ok(&mut lab.with_peer("exact_frame", 1));
    lab.assert_hit_and_reaped("exact_frame");
    assert_eq!(lab.ids(), ["w2", "two", "three", "four"]);
}

#[test]
fn no_driver_fallback_and_second_request_exit_preserve_committed_page() {
    let lab = Lab::fixture();
    lab.select(&[0]);
    let msg = lab.root.join("msg");
    install_msg(&msg);
    fails(&mut lab.sync_with(msg, 1), "driver_start");
    assert_no_store_outputs(&lab);
    fails(&mut lab.with_peer("second_exit", 1), "driver_exit");
    lab.assert_hit_and_reaped("second_exit");
    assert_eq!(lab.ids(), ["w1"]);
    assert_eq!(lab.progress()[0].2, 1);
    assert!(lab.media().is_empty());
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["w1", "im1", "im2", "im3", "odd"]);
}
#[test]
fn generated_rowid_alias_cannot_hide_late_rows_in_the_last_shard() {
    let lab = Lab::fixture();
    lab.select(&[0, 1]);
    lab.append("wx2.db", "second", 88, b"late");
    let db = lab.shard("wx2.db");
    db.execute_batch(&format!(
        "ALTER TABLE {WX} ADD COLUMN rowid INTEGER GENERATED ALWAYS AS (1) VIRTUAL"
    ))
    .unwrap();
    fails(&mut lab.sync(1), "layout");
    assert_no_store_outputs(&lab);
    db.execute_batch(&format!("ALTER TABLE {WX} DROP COLUMN rowid"))
        .unwrap();
    ok(&mut lab.sync(1));
    assert_eq!(
        lab.ids(),
        ["w1", "im1", "im2", "im3", "odd", "w2", "second"]
    );
}
#[test]
fn fractional_qq_anchor_round_trips_through_the_driver() {
    let lab = Lab::fixture();
    lab.select(&[2]);
    let instant = 1_700_000_000.000_002_1_f64;
    lab.shard("qq.db")
        .execute("UPDATE c2c_msg_table SET \"40050\"=?", [instant])
        .unwrap();
    ok(&mut lab.sync(1));
    let exact: String = lab
        .db()
        .query_row("SELECT timestamp_exact FROM v_messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(exact, "1700000000.0000021");
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["42"]);
}

fn assert_fixture_retry(lab: &Lab) {
    ok(&mut lab.sync(1));
    assert_eq!(
        lab.ids(),
        ["w1", "im1", "im2", "im3", "odd", "w2", "42", "42"]
    );
    assert_eq!(lab.events(0), lab.sql_events());
    assert_eq!(lab.media().len(), 3);
    assert_eq!(lab.progress().len(), 4);
}

#[test]
fn incompatible_final_peer_affinity_blocks_every_scope_before_paging() {
    let lab = Lab::fixture();
    let empty = lab.root.join("empty.json");
    fs::write(&empty, b"[]").unwrap();
    ok(&mut lab.import("inbox", &empty));
    let replace_peer = |declared: &str| {
        lab.shard("qq.db")
            .execute_batch(&format!(
                r#"
            ALTER TABLE group_msg_table DROP COLUMN "40021";
            ALTER TABLE group_msg_table ADD COLUMN "40021" {declared};
            UPDATE group_msg_table SET "40021"='123';
        "#
            ))
            .unwrap();
    };
    replace_peer("INTEGER");
    let before = fingerprint(&lab.source);
    let out = lab.sync(1).output().unwrap();
    assert_eq!(
        (
            lab.ids().len(),
            lab.sql_events().len(),
            lab.progress().len(),
            lab.media().len()
        ),
        (0, 0, 0, 0),
        "partial commits before final layout failure"
    );
    assert!(!out.status.success());
    assert_eq!(out.stderr, b"layout\n");
    assert_eq!(fingerprint(&lab.source), before);
    assert!(!lab.store.join("objects").exists());
    assert_eq!(
        lab.db()
            .query_row("SELECT count(*) FROM binding", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    replace_peer("VARCHAR(32)");
    assert_fixture_retry(&lab);
}

#[test]
fn parent_rejects_bad_open_response_before_initializing_the_store() {
    let lab = Lab::fixture();
    fails(&mut lab.with_peer("anchor", 1), "anchor");
    lab.assert_hit_and_reaped("anchor");
    assert_no_store_outputs(&lab);
    assert_fixture_retry(&lab);
}

#[test]
fn an_empty_existing_archive_waits_for_successful_preflight() {
    use std::os::unix::fs::DirBuilderExt;
    let lab = Lab::fixture();
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&lab.store)
        .unwrap();
    let path = lab.store.join("archive.db");
    fs::write(&path, []).unwrap();
    let before = fingerprint(&lab.store);
    let original = lab.manifest();
    let mut invalid = original.clone();
    invalid["sources"][3]["file"] = json!("missing.db");
    lab.put_manifest(&invalid);
    fails(&mut lab.sync(1), "missing");
    assert_eq!(fingerprint(&lab.store), before);
    assert!(!lab.store.join("objects").exists());
    lab.put_manifest(&original);
    assert_fixture_retry(&lab);
}

#[test]
fn schema_failure_rolls_back_all_initial_ddl_and_allows_a_sync_retry() {
    use std::os::unix::fs::DirBuilderExt;
    let lab = Lab::fixture();
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&lab.store)
        .unwrap();
    let db = rusqlite::Connection::open(lab.store.join("archive.db")).unwrap();
    // An index occupies the name of a table created late in initialization.
    db.execute_batch(
        "CREATE TABLE obstruction(id INTEGER); CREATE INDEX progress ON obstruction(id)",
    )
    .unwrap();
    let schema = || {
        db.prepare("SELECT name FROM sqlite_schema ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let before = schema();
    let input = std::path::Path::new("examples/inbox.json")
        .canonicalize()
        .unwrap();
    fails(&mut lab.import("inbox", &input), "database");
    assert_eq!(schema(), before, "partial schema survived a failed setup");
    db.execute_batch("DROP TABLE obstruction").unwrap();
    assert_fixture_retry(&lab);
}
