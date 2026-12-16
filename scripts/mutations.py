"""Check that four independent defects fail their corresponding integration tests."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
INSERT = """        for key in &created {
            super::create_event(&tx, key)?;
        }
"""
COMMIT = "        tx.commit()?;"
CASES = [
    ("M1", "driver/mod.rs", "t3_sync", "p1_missing_or_empty_mapping_keeps_the_middle_row",
     "missing middle row", [
         ("rows.push(SourceRow {",
          "if matches!(fields, Fields::Wechat { user_name: None, .. }) { continue; }\n            rows.push(SourceRow {")
     ]),
    ("M2", "engine/mod.rs", "t3_sync", "p2_bad_next_cannot_skip_the_unconsumed_row",
     "accepted prefetch cursor", [
         ('require(page.next == last.position, "next")?;', "")
     ]),
    ("M3", "archive/progress.rs", "t4_recovery", "p3_event_insert_abort_rolls_back_before_restart",
     "partial message commit", [
         (INSERT, ""),
         (COMMIT, COMMIT + "\n        let tx = self.conn.transaction()?;\n" + INSERT + COMMIT)
     ]),
    ("M4", "archive/event.rs", "t4_recovery", "p4_late_replay_preserves_every_committed_event_prefix",
     "committed prefix changed", [
         ("SELECT seq,message_key FROM events WHERE",
          "SELECT seq,message_key FROM (SELECT row_number() OVER (ORDER BY timestamp,seq) AS seq,"
          " message_key FROM events JOIN messages USING(message_key)) WHERE")
     ]),
]


def run(copy, target, name):
    return subprocess.run(
        ["cargo", "test", "--locked", "--all-features", "--test", target,
         "--target-dir", str(copy.parent / "build"), "--", "--exact", name],
        cwd=copy, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        text=True, timeout=180, env=dict(os.environ, CARGO_NET_OFFLINE="true")
    )


def main():
    with tempfile.TemporaryDirectory(prefix="archive-mutations-") as tmp:
        for label, file, target, name, reason, changes in CASES:
            copy = Path(tmp) / label
            copy.mkdir()
            for entry in ["Cargo.toml", "Cargo.lock"]:
                shutil.copyfile(ROOT / entry, copy / entry)
            for folder in ["src", "tests", "acceptance", "examples"]:
                shutil.copytree(ROOT / folder, copy / folder)
            path = copy / "src" / file
            original = text = path.read_text()
            for old, new in changes:
                if text.count(old) != 1:
                    raise SystemExit(f"{label} source context changed")
                text = text.replace(old, new)
            path.write_text(text)
            result = run(copy, target, name)
            if (result.returncode != 101 or f"test {name} ... FAILED" not in result.stdout
                    or reason not in result.stdout or "panicked at" not in result.stdout):
                raise SystemExit(result.stdout)
            path.write_text(original)
            fixed = run(copy, target, name)
            if fixed.returncode or f"test {name} ... ok" not in fixed.stdout:
                raise SystemExit(fixed.stdout)
            print(f"{label} detected by {name} ({reason}), restored test passed", flush=True)


if __name__ == "__main__":
    main()
