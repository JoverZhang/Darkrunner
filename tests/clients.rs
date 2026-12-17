//! Offline acceptance. Both platforms get the same independent fictional ledger.
#![cfg(feature = "fault-injection")]
mod common;
use common::*;
use md5::{Digest, Md5};
use rusqlite::{Connection, params};
use serde_json::json;
use sha2::Sha256;
use std::fs;

const PLATFORMS: [&str; 2] = ["wechat", "qq"];
const DIRECT: &str = "direct";
const GROUP: &str = "group";
const BOTH: [&str; 2] = [DIRECT, GROUP];

// ID, chat, sender, body. Every message has the same timestamp. A missing text body denotes a picture.
type Item = (i64, &'static str, &'static str, Option<&'static str>);
const BASELINE: [Item; 12] = [
    (1, DIRECT, "B", Some("first")),
    (2, DIRECT, "B", Some("repeat")),
    (3, DIRECT, "B", Some("repeat")),
    (4, DIRECT, "A", Some("reply")),
    (5, DIRECT, "B", Some("line one\nline two \u{1f30f}")),
    (6, DIRECT, "B", Some("both chats")),
    (7, DIRECT, "B", None),
    (8, GROUP, "B", Some("both chats")),
    (9, GROUP, "A", Some("both chats")),
    (10, GROUP, "B", Some("group text")),
    (11, GROUP, "A", Some("group reply")),
    (12, GROUP, "B", None),
];

fn table(platform: &str, kind: &str) -> String {
    if platform == "wechat" {
        format!("Msg_{:x}", Md5::digest(kind))
    } else if kind == DIRECT {
        "c2c_msg_table".into()
    } else {
        "group_msg_table".into()
    }
}

fn append(db: &Connection, platform: &str, item: Item) {
    let (id, kind, sender, text) = item;
    let table = table(platform, kind);
    let raw = text.unwrap_or("[image]").as_bytes();
    let image = text
        .is_none()
        .then(|| json!({"fixture_media": kind}).to_string().into_bytes());
    if platform == "wechat" {
        let ty = if image.is_some() { 3 } else { 1 };
        db.execute(
            &format!("INSERT INTO {table} VALUES (?,100,(SELECT rowid FROM Name2Id WHERE user_name=?),?,?,?)"),
            params![ty, sender, raw, id.to_string(), image],
        ).unwrap();
    } else {
        db.execute(
            &format!("INSERT INTO {table} VALUES (?,100,'display',NULL,?,?,?,?)"),
            params![id, sender, raw, kind, image],
        )
        .unwrap();
    }
}

fn setup(platform: &str, rows: &[Item]) -> Lab {
    let lab = Lab::new();
    fs::create_dir_all(lab.source.join("media")).unwrap();
    let db = Connection::open(lab.source.join("source.db")).unwrap();
    let mut scopes = vec![];
    if platform == "wechat" {
        db.execute_batch(
            "CREATE TABLE Name2Id(user_name TEXT);
            INSERT INTO Name2Id VALUES ('A'), ('B'), ('C');",
        )
        .unwrap();
    }
    for kind in BOTH {
        // Use the pinned chatlog-keeper paging fixtures linked in PLAN.md.
        // Only the last QQ column is a Darkrunner image fixture extension.
        let columns = if platform == "wechat" {
            "local_type INTEGER NOT NULL, create_time INTEGER NOT NULL, real_sender_id INTEGER NOT NULL,
             message_content BLOB, server_id TEXT, packed_info_data BLOB"
                .to_owned()
        } else {
            let peer = if kind == DIRECT { "40030" } else { "40021" };
            format!(
                r#""40001" INTEGER, "40050" REAL NOT NULL, "40090" TEXT, "40033" INTEGER,
                        "40020" TEXT, "40800" BLOB NOT NULL, "{peer}" TEXT NOT NULL, fixture_image BLOB"#
            )
        };
        db.execute(
            &format!("CREATE TABLE {} ({columns})", table(platform, kind)),
            [],
        )
        .unwrap();
        scopes.push(json!({"source": platform, "account": "A", "kind":kind, "peer":kind,"file":"source.db"}));
    }
    lab.put_manifest(&json!({"fixture_version":1,"dataset":"offline","sources":scopes}));
    for &row in rows {
        append(&db, platform, row);
    }
    lab
}

fn pictures(lab: &Lab) {
    for kind in BOTH {
        fs::write(lab.source.join("media").join(kind), kind).unwrap();
    }
}

fn verify(lab: &Lab, platform: &str, expected: &[Item]) -> Result<(), &'static str> {
    let db = lab.db();
    let events = lab.events(0);
    if events.len() != expected.len() {
        return Err("missing or extra event");
    }
    assert_eq!(events, lab.sql_events());
    let count: i64 = db
        .query_row("SELECT count(*) FROM v_messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, expected.len() as i64);
    let namespace = if platform == "wechat" { "name" } else { "uid" };
    let mut images = 0;
    for &(id, kind, sender, text) in expected {
        let ty = if text.is_some() { "text" } else { "image" };
        let key: String = db
            .query_row(
                "SELECT message_key FROM v_messages JOIN v_events USING(message_key)
             WHERE source=? AND account='A' AND source_id=? AND kind=? AND peer=?
             AND sender=? AND text IS ? AND type=? AND timestamp_exact='100'",
                params![
                    platform,
                    id.to_string(),
                    kind,
                    kind,
                    json!([namespace, sender]).to_string(),
                    text,
                    ty
                ],
                |r| r.get(0),
            )
            .unwrap();
        if text.is_none() {
            images += 1;
            let hash = hex::encode(Sha256::digest(kind));
            let linked: String = db
                .query_row(
                    "SELECT sha256 FROM v_media WHERE message_key=? AND status='available'",
                    [key],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(linked, hash);
            assert_eq!(
                fs::read(lab.store.join("objects").join(hash)).unwrap(),
                kind.as_bytes()
            );
        }
    }
    assert_eq!(lab.media().len(), images);
    assert_eq!(
        fs::read_dir(lab.store.join("objects")).map_or(0, |d| d.count()),
        images
    );
    Ok(())
}

#[test]
fn upstream_text_fixtures_preserve_same_second_repeats_across_pages() {
    let rows = [BASELINE[1], BASELINE[2], BASELINE[8]];
    for platform in PLATFORMS {
        let lab = setup(platform, &rows);
        let db = lab.shard("source.db");
        for kind in BOTH {
            let name = table(platform, kind);
            let sql = if platform == "qq" {
                format!("ALTER TABLE {name} DROP COLUMN fixture_image")
            } else {
                // The upstream fixture binds strings to a BLOB-affinity column.
                format!("UPDATE {name} SET message_content=CAST(message_content AS TEXT)")
            };
            db.execute(&sql, []).unwrap();
        }
        drop(db);
        for _ in 0..2 {
            ok(&mut lab.sync(1));
            verify(&lab, platform, &rows).unwrap();
        }
    }
}

#[test]
fn direct_group_and_combined_keep_exact_messages_images_and_cursors() {
    for platform in PLATFORMS {
        for (scopes, expected) in [
            (&[0][..], &BASELINE[..7]),
            (&[1][..], &BASELINE[7..]),
            (&[0, 1][..], &BASELINE[..]),
        ] {
            let lab = setup(platform, &BASELINE);
            pictures(&lab);
            lab.select(scopes);
            let original = fingerprint(&lab.source);
            ok(&mut lab.sync(2));
            verify(&lab, platform, expected).unwrap();
            let before = (lab.events(0), lab.progress());
            for _ in 0..2 {
                ok(&mut lab.sync(2));
                assert_eq!(before, (lab.events(0), lab.progress()));
                verify(&lab, platform, expected).unwrap();
            }
            assert_eq!(original, fingerprint(&lab.source));
            if scopes.len() == 2 {
                let cursor = before.0.last().unwrap()["seq"].as_i64().unwrap();
                let new = (13, DIRECT, "B", Some("new"));
                append(&lab.shard("source.db"), platform, new);
                ok(&mut lab.sync(2));
                let tail = lab.events(cursor);
                assert_eq!(tail.len(), 1);
                ok(&mut lab.sync(2));
                assert_eq!(lab.events(cursor), tail);
                assert!(lab.events(tail[0]["seq"].as_i64().unwrap()).is_empty());
                let mut updated = BASELINE.to_vec();
                updated.push(new);
                verify(&lab, platform, &updated).unwrap();
            }
        }
    }
}

#[test]
fn omitted_input_fails_the_unchanged_ledger() {
    for platform in PLATFORMS {
        let lab = setup(platform, &BASELINE[1..]);
        pictures(&lab);
        ok(&mut lab.sync(2));
        assert_eq!(
            verify(&lab, platform, &BASELINE),
            Err("missing or extra event")
        );
    }
}

#[test]
fn late_images_repair_existing_messages_without_replaying_events() {
    for platform in PLATFORMS {
        let lab = setup(platform, &BASELINE);
        ok(&mut lab.sync(2));
        assert_eq!(lab.media().len(), 2);
        assert!(
            lab.media()
                .iter()
                .all(|(_, state, digest)| state == "missing" && digest.is_none())
        );
        let before = lab.events(0);
        pictures(&lab);
        ok(&mut lab.sync(2));
        verify(&lab, platform, &BASELINE).unwrap();
        assert_eq!(lab.events(0), before);
    }
}

#[test]
fn external_senders_survive_restart_and_retry_after_one_of_three_commits() {
    let items = [
        (21, GROUP, "B", Some("identical")),
        (22, GROUP, "C", Some("identical")),
        (23, GROUP, "B", Some("complete")),
    ];
    for platform in PLATFORMS {
        let lab = setup(platform, &items);
        interrupted(&mut lab.sync(1), "after_commit", 72);
        verify(&lab, platform, &items[..1]).unwrap();
        let cursor = lab.events(0)[0]["seq"].as_i64().unwrap();
        ok(&mut lab.sync(1));
        verify(&lab, platform, &items).unwrap();
        assert_eq!(lab.events(cursor).len(), 2);
    }
}

#[test]
fn lost_source_session_or_wrong_account_cannot_advance_the_checkpoint() {
    for platform in PLATFORMS {
        let lab = setup(platform, &BASELINE[..1]);
        ok(&mut lab.sync(1));
        let before = fingerprint(&lab.store);
        append(&lab.shard("source.db"), platform, BASELINE[1]);
        fails(&mut lab.with_peer("session", 1), "session");
        lab.assert_hit_and_reaped("session");
        assert_eq!(fingerprint(&lab.store), before);
        let source = lab.source.join("source.db");
        let offline = lab.root.join("offline.db");
        fs::rename(&source, &offline).unwrap();
        fails(&mut lab.sync(1), "missing");
        verify(&lab, platform, &BASELINE[..1]).unwrap();
        assert_eq!(fingerprint(&lab.store), before);
        fs::rename(&offline, &source).unwrap();
        let manifest = lab.manifest();
        let mut other = manifest.clone();
        other["sources"][0]["account"] = json!("other");
        lab.put_manifest(&other);
        fails(&mut lab.sync(1), "manifest_changed");
        assert_eq!(fingerprint(&lab.store), before);
        lab.put_manifest(&manifest);
        ok(&mut lab.sync(1));
        verify(&lab, platform, &BASELINE[..2]).unwrap();
    }
}

#[test]
fn writes_started_during_a_snapshot_appear_once_in_the_next_round() {
    let incoming = [
        (31, DIRECT, "B", Some("direct during sync")),
        (32, GROUP, "B", Some("group during sync")),
    ];
    for platform in PLATFORMS {
        let lab = setup(platform, &[]);
        let mut gate = controls::Gate::start(&mut lab.sync(1), "snapshot_gate");
        gate.observe("snapshot_ready");
        let mut source = lab.shard("source.db");
        let tx = source.transaction().unwrap();
        for item in incoming {
            append(&tx, platform, item);
        }
        gate.resume();
        gate.finish(true);
        verify(&lab, platform, &[]).unwrap();
        // The rollback journal lets the writer commit once the old reader releases its snapshot.
        tx.commit().unwrap();
        for _ in 0..2 {
            ok(&mut lab.sync(1));
            verify(&lab, platform, &incoming).unwrap();
        }
    }
}

#[test]
fn qq_rejects_an_invalid_image_column_or_an_out_of_scope_reference() {
    let lab = setup("qq", &BASELINE[..7]);
    let db = lab.shard("source.db");
    db.execute(
        "UPDATE c2c_msg_table SET fixture_image = ? WHERE rowid = 7",
        [br#"{"fixture_media":"../source.db"}"#.as_slice()],
    )
    .unwrap();
    ok(&mut lab.sync(2));
    assert_eq!(lab.media(), [("7".into(), "rejected".into(), None)]);
    assert!(
        fs::read_dir(lab.store.join("objects"))
            .unwrap()
            .next()
            .is_none()
    );

    let invalid = setup("qq", &BASELINE);
    invalid
        .shard("source.db")
        .execute_batch(
            "ALTER TABLE group_msg_table DROP COLUMN fixture_image;
         ALTER TABLE group_msg_table ADD COLUMN fixture_image TEXT;",
        )
        .unwrap();
    fails(&mut invalid.sync(2), "layout");
    assert!(!invalid.store.join("archive.db").exists());
}

fn received(
    lab: &Lab,
    request: &std::path::Path,
    frames: &[serde_json::Value],
) -> std::process::Command {
    let input = lab.root.join("reader-output");
    fs::write(
        &input,
        frames
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let mut cmd = lab.command(MSG, "receive");
    cmd.arg("--request-file")
        .arg(request)
        .args(["--since", "100", "--until", "101"])
        .stdin(fs::File::open(input).unwrap());
    cmd
}

#[test]
fn receive_checks_the_approved_chat_and_interval_before_any_write() {
    use std::os::unix::fs::PermissionsExt;
    for platform in PLATFORMS {
        for (kind, peer) in [
            (DIRECT, "contact"),
            (
                GROUP,
                if platform == "wechat" {
                    "room@chatroom"
                } else {
                    "room"
                },
            ),
        ] {
            let lab = Lab::new();
            let file = lab.root.join("request.json");
            let scope = json!({"source":platform,"account_id":"A","conversation_type":kind,"conversation_id":peer});
            let mut message = json!({"event":"message","source":platform,"event_id":"event1","record":{
                "account_id":"A","conversation_type":kind,"conversation_id":peer,"ts":100,
                "content":MARK,"source_offset":"first"}});
            if platform == "wechat" {
                message["record"]["msg_type"] = json!(1);
            }
            let end = json!({"event":"window_end","source":platform,"coverage":"local_only",
                "since":100,"until":101,"records":1,"emitted":1});
            let frames = [message.clone(), end.clone()];
            fails(&mut received(&lab, &file, &frames), "missing");
            fs::write(&file, scope.to_string()).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            fails(&mut received(&lab, &file, &frames), "private_request");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            for (field, value) in [
                ("source_offset", json!("")),
                ("account_id", json!("other")),
                ("conversation_id", json!("other")),
                (
                    "conversation_type",
                    json!(if kind == DIRECT { GROUP } else { DIRECT }),
                ),
                ("source", json!("wrong")),
                ("chat_uid", json!("other")),
                ("is_group_chat", json!(kind == DIRECT)),
                ("decode_status", json!("unreadable")),
            ] {
                let mut altered = message.clone();
                altered["record"][field] = value;
                fails(&mut received(&lab, &file, &[altered, end.clone()]), "scope");
            }
            let mut broad = end.clone();
            broad["since"] = json!(99);
            fails(
                &mut received(&lab, &file, &[message.clone(), broad]),
                "scope",
            );
            fails(&mut received(&lab, &file, &frames[..1]), "window");
            let mut with_image = message.clone();
            if platform == "wechat" {
                with_image["record"]["msg_type"] = json!(3);
            } else {
                with_image["record"]["attachment_meta"] = json!({"kind":"image"});
            }
            fails(
                &mut received(&lab, &file, &[with_image, end.clone()]),
                "unsupported_media",
            );
            if platform == "wechat" {
                let mut notice = message.clone();
                notice["record"]["msg_type"] = json!(10000);
                fails(
                    &mut received(&lab, &file, &[notice, end.clone()]),
                    "unsupported_type",
                );
            }
            assert!(!lab.store.exists());
            for _ in 0..2 {
                ok(&mut received(&lab, &file, &frames));
            }
            assert_eq!(lab.events(0).len(), 1);
            let before = fingerprint(&lab.store);
            let mut empty = end.clone();
            empty["records"] = json!(0);
            empty["emitted"] = json!(0);
            empty["source"] = json!(if platform == "qq" { "wechat" } else { "qq" });
            fails(&mut received(&lab, &file, &[empty]), "scope");
            assert_eq!(fingerprint(&lab.store), before);
        }
    }
}

#[test]
fn receive_keeps_distinct_qq_senders_when_the_uid_is_empty() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new();
    let file = lab.root.join("request.json");
    let scope = json!({"source":"qq","account_id":"A","conversation_type":"group","conversation_id":"room"});
    fs::write(&file, scope.to_string()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let message = |id: i64, sender: i64| {
        json!({
            "event":"message","source":"qq","event_id":id.to_string(),
            "record":{"account_id":"A","conversation_type":"group","conversation_id":"room",
                "ts":100,"msg_id":id,"sender_uid":"","sender_qq":sender,
                "source_offset":format!("qq:{id}"),"content":MARK}
        })
    };
    let end = json!({"event":"window_end","source":"qq","coverage":"local_only",
        "since":100,"until":101,"records":2,"emitted":2});
    let mut frames = [message(1, 20), message(2, 30), end];
    ok(&mut received(&lab, &file, &frames));
    let count: i64 = lab
        .db()
        .query_row(
            "SELECT count(DISTINCT json_extract(sender,'$.sender_qq')) FROM v_messages",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
    // Earlier releases retained sender_qq only in the original window frame.
    Connection::open(lab.store.join("archive.db"))
        .unwrap()
        .execute(
            "UPDATE messages SET sender=json_remove(sender,'$.sender_qq')",
            [],
        )
        .unwrap();
    ok(&mut received(&lab, &file, &frames));
    frames[1] = message(2, 20);
    fails(&mut received(&lab, &file, &frames), "conflict");
    assert_eq!(lab.events(0).len(), 2);
}
