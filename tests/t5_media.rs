mod common;
use common::*;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn objects(lab: &Lab) -> PathBuf {
    lab.store.join("objects")
}
fn available(id: &str, data: &[u8]) -> (String, String, Option<String>) {
    (id.into(), "available".into(), Some(sha(data)))
}
fn one() -> Lab {
    let lab = Lab::fixture();
    lab.select(&[0]);
    lab.shard("wx1.db")
        .execute_batch(&format!("DELETE FROM {WX} WHERE rowid!=2"))
        .unwrap();
    lab
}
#[test]
fn missing_retry_deduplicates_exact_bytes_and_preserves_message_keys() {
    let lab = Lab::fixture();
    let png = fs::read(lab.source.join("media/a.png")).unwrap();
    let other = b"a different image";
    ok(&mut lab.sync(3));
    let before = lab.events(0);
    assert_eq!(
        lab.media(),
        [
            available("im1", &png),
            available("im2", &png),
            ("im3".into(), "missing".into(), None)
        ]
    );
    fs::write(lab.source.join("media/later.png"), other).unwrap();
    ok(&mut lab.sync(3));
    ok(&mut lab.sync(3));
    assert_eq!(lab.events(0), before);
    assert_eq!(
        lab.media(),
        [
            available("im1", &png),
            available("im2", &png),
            available("im3", other)
        ]
    );
    for bytes in [png.as_slice(), other] {
        assert_eq!(fs::read(objects(&lab).join(sha(bytes))).unwrap(), bytes);
    }
    assert_eq!(fs::read_dir(objects(&lab)).unwrap().count(), 2);
    let keys: Vec<String> = lab
        .db()
        .prepare("SELECT message_key FROM v_media ORDER BY source_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (i, key) in keys.iter().enumerate() {
        assert_eq!(*key, before[i + 1]["message_key"]);
    }
}
use std::os::unix::fs::{PermissionsExt, symlink};
#[test]
fn changed_nonterminal_reference_or_unsafe_path_never_binds() {
    let lab = Lab::fixture();
    ok(&mut lab.sync(2));
    let before = lab.events(0);
    let db = lab.shard("wx1.db");
    db.execute(
        &format!("UPDATE {WX} SET packed_info_data=? WHERE server_id='im3'"),
        [br#"{"fixture_media":"a.png"}"#],
    )
    .unwrap();
    ok(&mut lab.sync(2));
    assert_eq!(lab.media()[2], ("im3".into(), "rejected".into(), None));
    assert_eq!(lab.events(0), before);
    let file = lab.root.join("outside");
    fs::write(&file, b"outside").unwrap();
    let media = lab.source.join("media");
    symlink(&file, media.join("link")).unwrap();
    symlink(&lab.root, media.join("folder")).unwrap();
    fs::hard_link(&file, media.join("alias")).unwrap();
    fs::create_dir(media.join("directory")).unwrap();
    for (id, name) in [
        ("absolute", file.to_str().unwrap()),
        ("parent", "../../outside"),
        ("middle", "folder/outside"),
        ("symlink", "link"),
        ("hardlink", "alias"),
        ("dir", "directory"),
    ] {
        let meta = serde_json::json!({"fixture_media":name}).to_string();
        db.execute(
            &format!("INSERT INTO {WX} VALUES(3,105,1,?,?,?)"),
            rusqlite::params![b"[image]", id, meta.as_bytes()],
        )
        .unwrap();
    }
    ok(&mut lab.sync(1));
    let jobs = lab.media();
    assert_eq!(jobs.len(), 9);
    for (id, status, digest) in jobs {
        if !matches!(id.as_str(), "im1" | "im2") {
            assert_eq!(status, "rejected");
            assert_eq!(digest, None);
        }
    }
    assert_eq!(fs::read_dir(objects(&lab)).unwrap().count(), 1);
    assert_eq!(fs::read(&file).unwrap(), b"outside");
}

#[cfg(feature = "fault-injection")]
#[test]
fn durable_intent_recovers_before_or_after_publication() {
    for (point, code, published) in [("before_publish", 73, false), ("after_publish", 74, true)] {
        for delete in [false, true] {
            let lab = one();
            let source = lab.source.join("media/a.png");
            let original = fs::read(&source).unwrap();
            let expected = sha(&original);
            let target = objects(&lab).join(&expected);
            assert!(!target.exists());
            interrupted(&mut lab.sync(1), point, code);
            let before = lab.events(0);
            assert_eq!(before.len(), 1);
            assert_eq!(lab.media(), [("im1".into(), "pending".into(), None)]);
            let intent: String = lab
                .db()
                .query_row("SELECT expected FROM media", [], |r| r.get(0))
                .unwrap();
            assert_eq!(intent, expected);
            assert_eq!(target.exists(), published);
            if published {
                assert_eq!(fs::read(&target).unwrap(), original);
            }
            if delete {
                fs::remove_file(&source).unwrap();
            } else {
                fs::write(&source, b"other").unwrap();
            }
            if !published {
                if delete {
                    ok(&mut lab.sync(1));
                    assert_eq!(lab.media()[0].1, "missing");
                } else {
                    fails(&mut lab.sync(1), "media_changed");
                }
                assert_eq!(lab.media()[0].2, None);
                assert!(!target.exists());
                assert!(!objects(&lab).join(sha(b"other")).exists());
                fs::write(&source, &original).unwrap();
            }
            ok(&mut lab.sync(1));
            ok(&mut lab.sync(1));
            assert_eq!(lab.media(), [available("im1", &original)]);
            assert_eq!(fs::read(&target).unwrap(), original);
            assert_eq!(fs::read_dir(objects(&lab)).unwrap().count(), 1);
            assert_eq!(lab.sql_events(), before);
        }
    }
}

#[test]
fn corrupt_or_aliased_object_is_never_overwritten() {
    for (mode, code) in [
        ("wrong", "object_corrupt"),
        ("link", "file_alias"),
        ("hardlink", "file_alias"),
    ] {
        let lab = one();
        let original = fs::read(lab.source.join("media/a.png")).unwrap();
        fs::create_dir_all(objects(&lab)).unwrap();
        for dir in [lab.store.clone(), objects(&lab)] {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let target = objects(&lab).join(sha(&original));
        let outside = lab.root.join("outside");
        fs::write(&outside, b"wrong").unwrap();
        match mode {
            "link" => symlink(&outside, &target).unwrap(),
            "hardlink" => fs::hard_link(&outside, &target).unwrap(),
            _ => fs::write(&target, b"wrong").unwrap(),
        }
        fails(&mut lab.sync(1), code);
        let before = lab.sql_events();
        assert_eq!(lab.ids(), ["im1"]);
        assert_eq!(lab.media()[0].2, None);
        assert_eq!(fs::read(&target).unwrap(), b"wrong");
        assert_eq!(fs::read(&outside).unwrap(), b"wrong");
        fs::remove_file(target).unwrap();
        ok(&mut lab.sync(1));
        assert_eq!(lab.media(), [available("im1", &original)]);
        assert_eq!(lab.events(0), before);
    }
}

#[test]
fn repeated_skipped_or_early_final_block_never_publishes_partial_bytes() {
    for (mode, code) in [
        ("media_repeat", "media_offset"),
        ("media_skip", "media_offset"),
        ("media_block", "field_limit"),
        ("media_total", "object_limit"),
        ("media_early", "media_length"),
    ] {
        assert_incomplete_media_recovers(mode, code);
    }
}

#[test]
fn a_status_or_an_exit_after_media_bytes_keeps_the_job_retryable() {
    for (mode, code) in [
        ("media_exit", "driver_exit"),
        ("media_rejected", "media_interrupted"),
        ("media_missing", "media_interrupted"),
    ] {
        assert_incomplete_media_recovers(mode, code);
    }
}

fn assert_incomplete_media_recovers(mode: &str, code: &str) {
    let lab = one();
    let mut data = vec![0x41; 65536];
    data.extend(vec![0x42; 65536]);
    data.extend(b"tail");
    fs::write(lab.source.join("media/a.png"), &data).unwrap();
    fails(&mut lab.with_peer(mode, 1), code);
    lab.assert_hit_and_reaped(mode);
    let before = lab.sql_events();
    assert_eq!(before.len(), 1);
    assert_eq!(lab.media(), [("im1".into(), "pending".into(), None)]);
    let expected: Option<String> = lab
        .db()
        .query_row("SELECT expected FROM media", [], |r| r.get(0))
        .unwrap();
    assert!(expected.is_none());
    assert_eq!(fs::read_dir(objects(&lab)).unwrap().count(), 0);
    ok(&mut lab.sync(1));
    ok(&mut lab.sync(1));
    assert_eq!(lab.events(0), before);
    assert_eq!(lab.media(), [available("im1", &data)]);
    assert_eq!(fs::read(objects(&lab).join(sha(&data))).unwrap(), data);
}

#[test]
fn object_limit_and_one_extra_byte_leave_committed_message_repairable() {
    let lab = one();
    let path = lab.source.join("media/a.png");
    let data = vec![42; 2 * 1024 * 1024];
    fs::write(&path, vec![42; data.len() + 1]).unwrap();
    fails(&mut lab.sync(1), "object_limit");
    let before = lab.events(0);
    assert_eq!(lab.ids(), ["im1"]);
    assert_eq!(lab.media()[0].2, None);
    assert_eq!(fs::read_dir(objects(&lab)).unwrap().count(), 0);
    fs::write(path, &data).unwrap();
    ok(&mut lab.sync(1));
    assert_eq!(lab.media(), [available("im1", &data)]);
    assert_eq!(fs::read(objects(&lab).join(sha(&data))).unwrap(), data);
    assert_eq!(lab.sql_events(), before);
}
#[cfg(feature = "fault-injection")]
#[test]
fn interrupted_reuse_of_existing_object_leaves_no_temporary_duplicate() {
    for (point, code) in [("before_publish", 73), ("after_publish", 74)] {
        let lab = one();
        ok(&mut lab.sync(1));
        let png = fs::read(lab.source.join("media/a.png")).unwrap();
        lab.shard("wx1.db")
            .execute(
                &format!("INSERT INTO {WX} VALUES(3,110,1,?,'same',?)"),
                rusqlite::params![b"[image]", br#"{"fixture_media":"a.png"}"#],
            )
            .unwrap();
        interrupted(&mut lab.sync(1), point, code);
        let before = lab.sql_events();
        assert_eq!(before.len(), 2);
        fs::remove_file(lab.source.join("media/a.png")).unwrap();
        ok(&mut lab.sync(1));
        assert_eq!(lab.events(0), before);
        assert_eq!(
            lab.media(),
            [available("im1", &png), available("same", &png)]
        );
        assert_eq!(
            fs::read_dir(objects(&lab)).unwrap().count(),
            1,
            "stale temporary duplicate"
        );
    }
}
