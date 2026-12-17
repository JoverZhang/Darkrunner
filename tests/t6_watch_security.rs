mod common;
use common::*;
#[cfg(feature = "fault-injection")]
mod controls {
    use super::{Lab, MSG};
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, ChildStderr, Command, Stdio},
    };

    pub fn watch(lab: &Lab, rounds: u32) -> Command {
        let mut c = lab.command(MSG, "watch");
        c.arg("--source")
            .arg(&lab.source)
            .args(["--interval-ms", "1", "--max-polls"])
            .arg(rounds.to_string());
        c
    }
    pub struct Gate {
        child: Child,
        err: BufReader<ChildStderr>,
    }
    impl Gate {
        pub fn start(cmd: &mut Command, mode: &str) -> Self {
            let mut child = cmd
                .env("MSG_TEST_FAULT", mode)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let err = BufReader::new(child.stderr.take().unwrap());
            Self { child, err }
        }
        pub fn observe(&mut self, expected: &str) {
            let mut line = String::new();
            self.err.read_line(&mut line).unwrap();
            assert_eq!(line, format!("{expected}\n"));
        }
        pub fn resume(&mut self) {
            writeln!(self.child.stdin.as_mut().unwrap(), "next").unwrap();
        }
        pub fn finish(mut self, success: bool) {
            self.child.stdin.take();
            assert_eq!(self.child.wait().unwrap().success(), success);
            assert!(self.err.fill_buf().unwrap().is_empty());
            assert!(
                BufReader::new(self.child.stdout.take().unwrap())
                    .fill_buf()
                    .unwrap()
                    .is_empty()
            );
        }
    }
    impl Drop for Gate {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[cfg(feature = "fault-injection")]
use controls::{Gate, watch};

#[test]
#[cfg(feature = "fault-injection")]
fn watch_initial_empty_append_and_reconnect_at_exact_poll_boundaries() {
    let lab = Lab::fixture();
    lab.select(&[1]);
    let mut gate = Gate::start(&mut watch(&lab, 3), "poll_gate");
    gate.observe("poll_complete");
    assert_eq!(lab.ids(), ["w2"]);
    let first = lab.events(0);
    assert_eq!(first, lab.sql_events());
    let seq = first[0]["seq"].as_i64().unwrap();
    gate.resume();
    gate.observe("poll_complete");
    assert_eq!(lab.events(0), first);
    lab.append("wx2.db", "late", 25, b"late");
    gate.resume();
    gate.observe("poll_complete");
    gate.finish(true);
    assert_eq!(lab.ids(), ["w2", "late"]);
    let before = lab.sql_events();
    assert!(before.starts_with(&first));
    assert_eq!(lab.events(seq), before[1..]);
    let mut interrupted = Gate::start(&mut watch(&lab, 2), "poll_gate");
    interrupted.observe("poll_complete");
    let m = lab.manifest();
    lab.put_manifest(&serde_json::json!({}));
    interrupted.resume();
    interrupted.observe("json");
    interrupted.finish(false);
    assert_eq!(lab.sql_events(), before);
    lab.put_manifest(&m);
    lab.append("wx2.db", "again", 10, b"again");
    ok(&mut watch(&lab, 1));
    let after = lab.sql_events();
    assert!(after.starts_with(&before));
    assert_eq!(lab.events(seq), after[1..]);
    assert_eq!(lab.ids(), ["w2", "late", "again"]);
    assert_eq!(lab.progress()[0].2, 3);
}
#[test]
#[cfg(feature = "fault-injection")]
fn a_second_writer_cannot_race_a_round_or_import() {
    let lab = Lab::fixture();
    lab.select(&[1]);
    ok(&mut lab.sync(1));
    let prefix = lab.sql_events();
    lab.append("wx2.db", "new", 1, b"new");
    let mut gate = Gate::start(&mut lab.sync(1), "writer_gate");
    gate.observe("writer_ready");
    fails(&mut lab.sync(1), "writer_busy");
    fails(
        &mut lab.import(
            "inbox",
            &std::path::Path::new("examples/inbox.json")
                .canonicalize()
                .unwrap(),
        ),
        "writer_busy",
    );
    assert_eq!(lab.events(0), prefix);
    assert_eq!(lab.progress()[0].2, 1);
    gate.resume();
    gate.finish(true);
    ok(&mut lab.sync(1));
    assert_eq!(lab.ids(), ["w2", "new"]);
    assert_eq!(lab.progress()[0].2, 2);
    let events = lab.events(0);
    assert!(events.starts_with(&prefix));
    assert_eq!(events, lab.sql_events());
}
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};
fn private(lab: &Lab) {
    fs::create_dir(&lab.store).unwrap();
    fs::set_permissions(&lab.store, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn overlap_traversal_and_intermediate_links_fail_before_source_changes() {
    let mut lab = Lab::fixture();
    let before = fingerprint(&lab.source);
    let original = lab.source.clone();
    for (path, code) in [
        (lab.root.clone(), "overlap"),
        (original.clone(), "overlap"),
        (original.join("out"), "overlap"),
        (original.join("../out"), "path"),
    ] {
        lab.store = path;
        fails(&mut lab.sync(1), code);
        assert_eq!(fingerprint(&original), before);
        assert!(!original.join("out").exists());
    }
    symlink(&lab.root, lab.root.join("alias")).unwrap();
    lab.store = lab.root.join("alias/out");
    fails(&mut lab.sync(1), "path");
    assert!(!lab.root.join("out").exists());
    lab.source = lab.root.join("alias/source");
    lab.store = lab.root.join("out");
    fails(&mut lab.sync(1), "path");
    assert_eq!(fingerprint(&original), before);
    assert!(!lab.store.exists());
}

#[test]
fn preexisting_db_links_companions_and_object_tree_do_not_reach_external_files() {
    let good = Lab::fixture();
    ok(&mut good.sync(1));
    let outside = good.root.join("external");
    fs::create_dir(&outside).unwrap();
    let copy = outside.join("copy.db");
    fs::copy(good.store.join("archive.db"), &copy).unwrap();
    let initial = fingerprint(&outside);
    for (entry, code) in [
        ("archive.db", "file_alias"),
        ("archive.db-journal", "file_alias"),
        ("archive.db-wal", "file_alias"),
        ("archive.db-shm", "file_alias"),
        ("objects", "path"),
        ("hardlink", "file_alias"),
    ] {
        let lab = Lab::fixture();
        private(&lab);
        if entry == "objects" {
            symlink(&outside, lab.store.join(entry)).unwrap();
        } else if entry == "hardlink" {
            fs::hard_link(&copy, lab.store.join("archive.db")).unwrap();
        } else {
            symlink(&copy, lab.store.join(entry)).unwrap();
        }
        lab.append("wx2.db", "write", 88, b"changed");
        let source = fingerprint(&lab.source);
        fails(&mut lab.sync(1), code);
        assert_eq!(
            fs::read_dir(&lab.store).unwrap().count(),
            1,
            "unexpected preflight output"
        );
        assert_eq!(fingerprint(&outside), initial);
        assert_eq!(fingerprint(&lab.source), source);
        if matches!(entry, "hardlink" | "archive.db") {
            fails(lab.command(MSG, "events").args(["--after", "0"]), code);
            fs::remove_file(lab.store.join("archive.db")).unwrap();
        } else {
            fs::remove_file(lab.store.join(entry)).unwrap();
        }
        ok(&mut lab.sync(2));
        assert!(lab.ids().contains(&"write".to_string()));
    }
}

#[test]
fn private_store_and_descriptive_codes_keep_content_out_of_logs_and_events() {
    let lab = Lab::fixture();
    lab.select(&[1]);
    let mut manifest = lab.manifest();
    manifest["sources"][0]["account"] = serde_json::json!("RAW-ACCOUNT-MARKER");
    lab.put_manifest(&manifest);
    lab.append("wx2.db", "RAW-ID-MARKER", 100, b"RAW-CONTENT-MARKER");
    let mut normal = lab.sync(1);
    normal.env("TOKEN", "CREDENTIAL-MARKER");
    let result = ok(&mut normal);
    assert!(result.stdout.is_empty());
    for path in [&lab.store, &lab.store.join("archive.db")] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
    let events = lab.events(0);
    assert_eq!(events, lab.sql_events());
    for event in &events {
        assert_eq!(event.as_object().unwrap().len(), 3);
        assert!(event["seq"].as_u64().unwrap() > 0);
        assert_eq!(
            hex::decode(event["message_key"].as_str().unwrap())
                .unwrap()
                .len(),
            32
        );
    }
    let raw = serde_json::to_string(&events).unwrap();
    for marker in [
        MARK,
        "RAW-ACCOUNT-MARKER",
        "RAW-ID-MARKER",
        "RAW-CONTENT-MARKER",
        "CREDENTIAL-MARKER",
    ] {
        assert!(!raw.contains(marker));
    }
    lab.append("wx2.db", "RAW-ID-MARKER", 100, b"ERROR-CONTENT-MARKER");
    fails(lab.sync(1).env("TOKEN", "CREDENTIAL-MARKER"), "conflict");
    assert_eq!(lab.sql_events(), events);
    fails(
        lab.command(MSG, "events")
            .args(["--after", "CREDENTIAL-MARKER"]),
        "usage",
    );
    fs::set_permissions(&lab.store, fs::Permissions::from_mode(0o755)).unwrap();
    fails(&mut lab.sync(1), "private_directory");
}

#[test]
fn full_page_field_and_encoding_limits_never_silently_truncate() {
    let lab = Lab::fixture();
    lab.select(&[1]);
    lab.append("wx2.db", "maximum", 1, &vec![17; 65536]);
    for n in 3..=32 {
        lab.append("wx2.db", &n.to_string(), 1, b"x");
    }
    fails(&mut lab.sync(33), "page_limit");
    assert!(!lab.store.exists());
    ok(&mut lab.sync(32));
    assert_eq!(lab.progress()[0].2, 32);
    let original = lab.sql_events();
    assert_eq!(original.len(), 32);
    let raw: Vec<u8> = lab
        .db()
        .query_row(
            "SELECT raw FROM v_messages WHERE source_id='maximum'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(raw, vec![17; 65536]);
    lab.append("wx2.db", "oversize", 2, &vec![17; 65537]);
    fails(&mut lab.sync(32), "field_limit");
    assert_eq!(lab.events(0), original);
    lab.shard("wx2.db")
        .execute_batch(&format!("DELETE FROM {WX} WHERE rowid=33"))
        .unwrap();
    for n in 33..=45 {
        lab.append("wx2.db", &n.to_string(), 1, &vec![88; 65536]);
    }
    fails(&mut lab.sync(32), "frame_limit");
    assert_eq!(lab.sql_events(), original);
    ok(&mut lab.sync(3));
    assert_eq!(lab.progress()[0].2, 45);
    assert_eq!(lab.events(0).len(), 45);
}

#[test]
fn bounded_options_fail_without_starting_a_round() {
    let lab = Lab::fixture();
    for (ms, n) in [(0, 1), (60001, 1), (1, 0), (1, 10001)] {
        fails(
            lab.command(MSG, "watch")
                .arg("--source")
                .arg(&lab.source)
                .arg("--interval-ms")
                .arg(ms.to_string())
                .arg("--max-polls")
                .arg(n.to_string()),
            "poll_limit",
        );
        assert!(!lab.store.exists());
    }
    fails(&mut lab.sync(0), "page_limit");
    fails(lab.command(MSG, "events").args(["--after", "-1"]), "usage");
    assert!(!lab.store.exists());
    ok(lab
        .command(MSG, "watch")
        .arg("--source")
        .arg(&lab.source)
        .args(["--interval-ms", "60000", "--max-polls", "1"]));
    assert_eq!(lab.ids().len(), 8);
}
