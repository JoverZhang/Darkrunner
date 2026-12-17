"""Fictional homes only. No client, account, network or Podman required."""

import json
import os
from pathlib import Path
import tempfile
import unittest

from storage import inspect_home, require_read_only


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


if __name__ == "__main__":
    unittest.main()
