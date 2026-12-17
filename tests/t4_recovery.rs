#![cfg(feature = "fault-injection")]
mod common;
use common::*;
use rusqlite::Connection;
use serde_json::Value;

fn image_page() -> Lab {
    let lab = Lab::fixture();
    lab.select(&[1]);
    ok(&mut lab.sync(2));
    lab.shard("wx2.db")
        .execute(
            &format!("INSERT INTO {WX} VALUES(3,80,1,?,'pic',?)"),
            rusqlite::params![b"[image]", br#"{"fixture_media":"later.png"}"#],
        )
        .unwrap();
    lab
}
fn assert_page(lab: &Lab, committed: bool) {
    let db = lab.db();
    let messages: Vec<String> = db
        .prepare("SELECT source_id FROM v_messages ORDER BY source_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let expected = if committed {
        vec!["pic", "w2"]
    } else {
        vec!["w2"]
    };
    assert_eq!(messages, expected, "partial message commit");
    let jobs: Vec<_> = lab.media().into_iter().map(|job| job.0).collect();
    assert_eq!(jobs, if committed { vec!["pic"] } else { vec![] });
    assert_eq!(
        lab.ids(),
        if committed {
            vec!["w2", "pic"]
        } else {
            vec!["w2"]
        }
    );
    assert_eq!(
        lab.progress(),
        [(
            "wx2.db".into(),
            "group".into(),
            if committed { 2 } else { 1 }
        )]
    );
    assert_eq!(lab.sql_events(), lab.events(0));
}
#[test]
fn p3_exit_on_either_side_of_commit_then_restart() {
    for (name, code, committed) in [("before_commit", 71, false), ("after_commit", 72, true)] {
        let lab = image_page();
        let prefix = lab.sql_events();
        interrupted(&mut lab.sync(1), name, code);
        assert_page(&lab, committed);
        assert!(lab.sql_events().starts_with(&prefix));
        for _ in 0..2 {
            ok(&mut lab.sync(1));
            assert_page(&lab, true);
        }
        ok(lab.sync(1).env("MSG_TEST_FAULT", name));
    }
}

fn abort_write(table: &str, code: &str) {
    let lab = image_page();
    let prefix = lab.sql_events();
    let database = lab.store.join("archive.db");
    let trigger = format!(
        "CREATE TRIGGER test_abort BEFORE INSERT ON {table}
         BEGIN SELECT RAISE(ABORT,'injected'); END"
    );
    Connection::open(&database)
        .unwrap()
        .execute_batch(&trigger)
        .unwrap();
    fails(&mut lab.sync(1), code);
    assert_page(&lab, false);
    assert_eq!(lab.sql_events(), prefix);
    Connection::open(&database)
        .unwrap()
        .execute_batch("DROP TRIGGER test_abort")
        .unwrap();
    ok(&mut lab.sync(1));
    assert_page(&lab, true);
    ok(&mut lab.sync(1));
    assert_page(&lab, true);
}
#[test]
fn p3_event_insert_abort_rolls_back_before_restart() {
    abort_write("events", "event_write");
}
#[test]
fn p3_last_progress_write_abort_rolls_back_before_restart() {
    abort_write("progress", "progress_write");
}

fn snapshot(lab: &Lab, wx2: i64, extra: &[&str]) -> (Vec<Value>, Vec<Value>) {
    let events = lab.events(0);

    let mut expected = vec!["w1", "im1", "im2", "im3", "odd", "w2", "42", "42"];
    expected.extend_from_slice(extra);
    assert_eq!(lab.ids(), expected);
    assert_eq!(events.len(), expected.len());
    assert_eq!(
        lab.progress(),
        [
            ("qq.db".into(), "direct".into(), 1),
            ("qq.db".into(), "group".into(), 1),
            ("wx1.db".into(), "group".into(), 5),
            ("wx2.db".into(), "group".into(), wx2)
        ]
    );
    (events, lab.sql_events())
}
#[test]
fn p4_late_replay_preserves_every_committed_event_prefix() {
    let lab = Lab::fixture();
    ok(&mut lab.sync(1));
    let mut history = vec![snapshot(&lab, 1, &[])];
    let s = history[0].0.last().unwrap()["seq"].as_i64().unwrap();
    lab.append("wx2.db", "w1", 100, MARK.as_bytes());
    lab.append("wx2.db", "A", 91, b"first late");
    lab.append("wx2.db", "B", 90, b"second late");
    interrupted(&mut lab.sync(1), "before_commit", 71);
    history.push(snapshot(&lab, 2, &[]));
    interrupted(&mut lab.sync(1), "after_commit", 72);
    history.push(snapshot(&lab, 3, &["A"]));
    ok(&mut lab.sync(1));
    history.push(snapshot(&lab, 4, &["A", "B"]));
    ok(&mut lab.sync(1));
    history.push(snapshot(&lab, 4, &["A", "B"]));
    for pair in history.windows(2) {
        assert!(
            pair[1].0.starts_with(&pair[0].0),
            "committed prefix changed"
        );
    }
    for (stream, stored) in &history {
        assert_eq!(stream, stored, "archive and CLI disagree");
    }
    let all = &history.last().unwrap().0;
    assert_eq!(lab.events(s), all[8..]);
    assert!(
        lab.events(all.last().unwrap()["seq"].as_i64().unwrap())
            .is_empty()
    );
}
