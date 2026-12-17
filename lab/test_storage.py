"""Fictional homes only. No client, account, network or Podman required."""

from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from storage import check_schema, inspect_home, require_read_only


class Inventory(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)

    def put(self, path, content=b"private"):
        file = self.home / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(content)
        return file

    def test_application_state_is_not_an_account_store(self):
        self.put(".xwechat/component/web/storage/index.db")
        self.put(".xwechat/component/web/storage/index.db-journal")
        self.put(".config/QQ/global/nt_db/shared.db")
        self.put(".config/QQ/global/nt_db/shared.db-wal")
        self.put(".config/QQ/global/nt_db/shared.db-shm")
        self.assertEqual(inspect_home(self.home, "wechat"), {"web": 1, "journal": 1})
        self.assertEqual(inspect_home(self.home, "qq"), {"global": 1, "wal": 1, "shm": 1})

    def test_header_hints_are_redacted_and_cannot_claim_readability_or_encryption(self):
        root = "xwechat_files/private-account"
        self.put(root + "/db_storage/message/message_0.db", b"SQLite format 3\0private body")
        self.put(root + "/db_storage/message/message_1.db", b"unknown format!!")
        self.put(root + "/db_storage/message/message_2.db", b"short")
        self.put(root + "/media/private-contact/message.db")
        self.put(root + "/other.db")
        self.put(".config/QQ/private-account/nt_db/nt_msg.db")
        before = self.contents()
        counts = inspect_home(self.home, "wechat")
        self.assertEqual(counts, {"sqlite_header": 1, "unknown_header": 1, "short_header": 1,
                                  "media_dirs": 1, "unclassified": 1})
        self.assertEqual(inspect_home(self.home, "qq"), {"short_header": 1})
        self.assertNotIn("private", json.dumps(counts))
        self.assertEqual(before, self.contents())

    def contents(self):
        return {p: p.read_bytes() for p in self.home.rglob("*") if p.is_file()}

    def test_qq_linux_fixture_marker_never_grants_schema_access(self):
        # chatlog-keeper's Linux discovery fixture uses a nonstandard prefix.
        marker = b"SQLite header 3\0" + bytes(64)
        self.put(".config/QQ/nt_qq_abcdef0123456789/nt_db/nt_msg.db", marker)
        self.put("xwechat_files/private-account/db_storage/message/message_0.db", marker)
        before = self.contents()
        self.assertEqual(inspect_home(self.home, "qq"), {"qq_linux_marker": 1})
        self.assertEqual(inspect_home(self.home, "wechat"), {"unknown_header": 1})
        self.assertEqual(check_schema(self.home, "qq")[0], "BLOCKED")
        self.assertEqual(before, self.contents())

    def test_known_media_directories_are_counted_without_opening_files(self):
        for folder in ("msg/attach", "msg/file", "msg/video"):
            self.put(f"xwechat_files/profile/{folder}/message.db")
        self.put(".config/QQ/profile/nt_data/Pic/nt_msg.db")
        self.assertEqual(inspect_home(self.home, "wechat"), {"media_dirs": 3})
        self.assertEqual(inspect_home(self.home, "qq"), {"media_dirs": 1})

    def test_no_credential_paths_links_special_files_or_unrelated_trees(self):
        target = self.put("outside/message.db")
        self.put("xwechat_files/account/credentials/message.db")
        self.put("xwechat_files/account/cache/message.db")
        self.put("xwechat_files/account/cookies.db")
        (self.home / ".config").symlink_to(target.parent)
        (self.home / "xwechat_files/link").symlink_to(target.parent)
        (self.home / "xwechat_files/msg.db").symlink_to(target)
        os.link(target, self.home / "xwechat_files/message.db")
        os.mkfifo(self.home / "xwechat_files/message_2.db")
        self.assertEqual(inspect_home(self.home, "wechat"), {})
        self.assertEqual(inspect_home(self.home, "qq"), {})

    def test_writable_mount_fails_before_inspection(self):
        with self.assertRaises(PermissionError):
            require_read_only(self.home)

    def test_only_the_journal_mode_is_reported_for_a_readable_schema(self):
        for app, relative in (
            ("wechat", "xwechat_files/private #1?/db_storage/message/message_0.db"),
            ("qq", ".config/QQ/private #1?/nt_db/nt_msg.db"),
        ):
            with self.subTest(app=app):
                db = self.put(relative, b"")
                with closing(sqlite3.connect(db, isolation_level=None)) as writer:
                    writer.execute("CREATE TABLE private_table (secret TEXT)")
                    writer.execute("INSERT INTO private_table VALUES ('private message')")
                before = self.contents()
                self.assertEqual(check_schema(self.home, app),
                                 ("PASS", "SQLite schema readable, journal=delete"))
                self.assertEqual(before, self.contents())

    def test_unknown_format_stays_blocked_without_exposing_identifiers(self):
        self.put("xwechat_files/private/db_storage/message/message_0.db", b"private" * 600)
        self.put(".config/QQ/private/nt_db/nt_msg.db", b"private" * 600)
        code = "SQLITE_NOTADB" if hasattr(sqlite3, "SQLITE_NOTADB") else "SQLITE_ERROR"
        for app in ("wechat", "qq"):
            self.assertEqual(check_schema(self.home, app),
                             ("BLOCKED", f"SQLite metadata unavailable ({code})"))

    def test_a_concurrent_commit_invalidates_the_observation(self):
        db = self.put(".config/QQ/profile/nt_db/nt_msg.db", b"")
        with closing(sqlite3.connect(db, isolation_level=None)) as writer:
            writer.execute("CREATE TABLE private_table (secret TEXT)")

            def concurrent_commit(path):
                self.assertEqual(path, db)
                writer.execute("INSERT INTO private_table VALUES (zeroblob(65536))")
                return "PASS", "SQLite schema readable, journal=delete"

            with patch("storage.read_metadata", side_effect=concurrent_commit):
                self.assertEqual(check_schema(self.home, "qq"),
                                 ("BLOCKED", "database files changed during check"))

    def test_schema_check_never_guesses_a_profile_or_opens_unrelated_databases(self):
        for folder in ("global", "cache", "credentials", "web"):
            self.put(f".config/QQ/{folder}/nt_db/nt_msg.db")
        self.put(".config/QQ/profile/unrelated/nt_msg.db")
        target = self.put("outside/nt_db/nt_msg.db")
        (self.home / ".config/QQ/link").symlink_to(target.parent.parent)
        self.assertEqual(inspect_home(self.home, "qq"), {"global": 1, "web": 1, "unclassified": 1})
        self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "no message database"))
        for account in ("one", "two"):
            self.put(f".config/QQ/{account}/nt_db/nt_msg.db")
        self.assertEqual(check_schema(self.home, "qq"),
                         ("BLOCKED", "multiple message databases"))

    def test_unsafe_files_and_incomplete_sidecars_block_before_sqlite(self):
        db = self.put(".config/QQ/profile/nt_db/nt_msg.db", b"private" * 600)
        outside = self.put("outside")
        for suffix in ("-journal", "-shm", "-wal", ""):
            p = Path(str(db) + suffix)
            if p == db:
                p.unlink()
            p.symlink_to(outside)
            self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "unsafe or unavailable database file"))
            p.unlink()
        os.link(outside, db)
        self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "unsafe or unavailable database file"))
        db.unlink()
        self.put(".config/QQ/profile/nt_db/nt_msg.db", b"private" * 600)
        self.put(".config/QQ/profile/nt_db/nt_msg.db-wal")
        self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "incomplete WAL companions"))

    def test_empty_schema_and_rollback_journal_are_not_ready(self):
        self.put(".config/QQ/profile/nt_db/nt_msg.db", b"")
        self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "no tables in SQLite schema"))
        self.put(".config/QQ/profile/nt_db/nt_msg.db-journal")
        self.assertEqual(check_schema(self.home, "qq"), ("BLOCKED", "rollback journal present"))


if __name__ == "__main__":
    unittest.main()
