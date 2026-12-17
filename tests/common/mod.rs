#![allow(dead_code)]

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

pub const MSG: &str = env!("CARGO_BIN_EXE_msg");
pub const DRIVER: &str = env!("CARGO_BIN_EXE_msg-driver");

pub struct Lab {
    pub root: PathBuf,
    pub source: PathBuf,
    pub store: PathBuf,
}
impl Lab {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "msg-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        DirBuilder::new().mode(0o700).create(&root).unwrap();
        let store = root.join("store");
        let source = root.join("source");
        Self {
            root,
            store,
            source,
        }
    }

    pub fn command(&self, bin: impl AsRef<Path>, verb: &str) -> Command {
        let mut cmd = Command::new(bin.as_ref());
        cmd.current_dir(&self.root)
            .env_remove("MSG_TEST_FAULT")
            .arg(verb)
            .arg("--store")
            .arg(&self.store);
        cmd
    }
    pub fn import(&self, format: &str, input: &Path) -> Command {
        let mut cmd = self.command(MSG, "import");
        cmd.args(["--format", format, "--input"]).arg(input);
        cmd
    }
    pub fn db(&self) -> Connection {
        Connection::open_with_flags(
            self.store.join("archive.db"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
    }
    pub fn events(&self, after: i64) -> Vec<Value> {
        let cmd = self.root.join("msg");
        let mut c = self.command(if cmd.exists() { cmd } else { MSG.into() }, "events");
        let bytes = ok(c.arg("--after").arg(after.to_string())).stdout;
        let lines = String::from_utf8(bytes).unwrap();
        lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
    pub fn sql_events(&self) -> Vec<Value> {
        self.db().prepare("SELECT seq,message_key FROM v_events ORDER BY seq").unwrap()
       .query_map([],|r|Ok(json!({"seq":r.get::<_,i64>(0)?, "message_key":r.get::<_,String>(1)?, "event":"message_created"})))
       .unwrap().map(Result::unwrap).collect()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn ok(cmd: &mut Command) -> Output {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    out
}

pub fn fails(cmd: &mut Command, code: &str) -> Output {
    let out = cmd.output().unwrap();
    assert!(!out.status.success(), "{out:?}");
    assert_eq!(out.stderr, format!("{code}\n").as_bytes(), "{out:?}");
    assert!(out.stdout.is_empty());
    out
}
pub const WX: &str = "Msg_1e6b2fc46b9ba81cf3f3ec023cf385a7";
pub const CHAT: &str = "demo@chatroom";
pub const MARK: &str = "SYNTHETIC-NEVER-LOG-b04c";

impl Lab {
    pub fn fixture() -> Self {
        let lab = Self::new();
        let setup = "import sys, pathlib; sys.path.insert(0,sys.argv[1]); import verify; verify.fixture(pathlib.Path(sys.argv[2]))";
        ok(Command::new("python3")
            .args(["-I", "-B", "-c", setup, "acceptance"])
            .arg(&lab.source));
        lab
    }
    pub fn shard(&self, name: &str) -> Connection {
        Connection::open_with_flags(self.source.join(name), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap()
    }
    pub fn manifest(&self) -> Value {
        serde_json::from_slice(&fs::read(self.source.join("manifest.json")).unwrap()).unwrap()
    }
    pub fn put_manifest(&self, value: &Value) {
        fs::write(self.source.join("manifest.json"), value.to_string()).unwrap();
    }
    pub fn select(&self, indices: &[usize]) {
        let mut m = self.manifest();
        m["sources"] = Value::Array(indices.iter().map(|i| m["sources"][i].clone()).collect());
        self.put_manifest(&m);
    }
}
pub fn fingerprint(path: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            out.extend(fingerprint(&entry.path()));
        } else if entry.file_type().unwrap().is_file() {
            out.push((entry.path(), fs::read(entry.path()).unwrap()));
        }
    }
    out.sort();
    out
}
impl Lab {
    pub fn sync_with(&self, bin: impl AsRef<Path>, size: u32) -> Command {
        let mut cmd = self.command(bin, "sync");
        cmd.arg("--source")
            .arg(&self.source)
            .arg("--page-size")
            .arg(size.to_string());
        cmd
    }
    pub fn sync(&self, size: u32) -> Command {
        self.sync_with(MSG, size)
    }
    pub fn append(&self, file: &str, id: &str, ts: i64, body: &[u8]) {
        self.shard(file)
            .execute(
                &format!("INSERT INTO {WX} VALUES(1,?,1,?,?,NULL)"),
                rusqlite::params![ts, body, id],
            )
            .unwrap();
    }
    pub fn progress(&self) -> Vec<(String, String, i64)> {
        let mut rows: Vec<_> = self
            .db()
            .prepare("SELECT scope,last_rowid FROM v_progress")
            .unwrap()
            .query_map([], |r| {
                let s: Value = serde_json::from_str(&r.get::<_, String>(0)?).unwrap();
                Ok((
                    s["file"].as_str().unwrap().to_owned(),
                    s["chat"]["kind"].as_str().unwrap().to_owned(),
                    r.get::<_, i64>(1)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        rows
    }
    pub fn ids(&self) -> Vec<String> {
        self.db().prepare("SELECT coalesce(source_id,'-') FROM v_messages JOIN v_events USING(message_key) ORDER BY seq").unwrap()
        .query_map([],|r|r.get(0)).unwrap().map(Result::unwrap).collect()
    }
    pub fn media(&self) -> Vec<(String, String, Option<String>)> {
        self.db()
            .prepare("SELECT source_id,status,sha256 FROM v_media ORDER BY source_id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}
impl Lab {
    pub fn with_peer(&self, mode: &str, size: u32) -> Command {
        let msg = self.root.join("msg");
        if !msg.exists() {
            install_msg(&msg);
        }
        let wrapper = self.root.join("msg-driver");
        if !wrapper.exists() {
            let setup = "import pathlib,sys; p=pathlib.Path(sys.argv[1]); p.write_text('#!'+sys.executable+' -I\\n'+sys.argv[2]); p.chmod(0o700)";
            ok(Command::new("python3")
                .args(["-I", "-B", "-c", setup])
                .arg(&wrapper)
                .arg(include_str!("peer.py")));
        }
        fs::write(self.root.join("mode"), mode).unwrap();
        fs::write(self.root.join("real"), DRIVER).unwrap();
        let _ = fs::remove_file(self.root.join("hit"));
        self.sync_with(msg, size)
    }
    pub fn assert_hit_and_reaped(&self, mode: &str) {
        let hit = fs::read_to_string(self.root.join("hit")).unwrap();
        let (observed, pid) = hit.split_once(' ').unwrap();
        assert_eq!(observed, mode);
        assert!(
            !Path::new("/proc").join(pid).exists(),
            "driver still alive or not reaped"
        );
    }
}

// Keep writable executable handles out of the concurrent test launcher.
pub fn install_msg(path: &Path) {
    ok(Command::new("python3")
        .args([
            "-I",
            "-B",
            "-c",
            "import shutil,sys; shutil.copy(sys.argv[1],sys.argv[2])",
            MSG,
        ])
        .arg(path));
}
pub fn interrupted(cmd: &mut Command, mode: &str, code: i32) {
    let out = cmd.env("MSG_TEST_FAULT", mode).output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{mode} was not reached");
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
}

#[cfg(feature = "fault-injection")]
pub mod controls {
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, ChildStderr, Command, Stdio},
    };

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
