"""Exercise the live acceptance rule on fictional rows in the real archive schema."""

from hashlib import sha256
from pathlib import Path
import sqlite3
import unittest

from baseline import Sample, verify_baseline

SCHEMA = Path(__file__).resolve().parents[1] / "src/archive/schema.sql"
PEERS = {"direct": "contact", "group": "room"}
PICTURES = {kind: sha256(kind.encode()).hexdigest() for kind in PEERS}
REQUIRED = [
    Sample("direct", "B", "text", "first"),
    Sample("direct", "B", "text", "line one\nline two \U0001f30f"),
    Sample("direct", "B", "text", "repeat"),
    Sample("direct", "B", "text", "repeat"),
    Sample("direct", "B", "image", PICTURES["direct"]),
    Sample("direct", "B", "text", "both chats"),
    Sample("direct", "A", "text", "reply"),
    Sample("group", "B", "text", "both chats"),
    Sample("group", "B", "image", PICTURES["group"]),
    Sample("group", "B", "text", "group text"),
    Sample("group", "A", "text", "both chats"),
    Sample("group", "A", "text", "reply"),
]


class Baseline(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript(SCHEMA.read_text())
        for number, sample in enumerate(REQUIRED, 1):
            self.add(number, sample)

    def add(self, number, sample):
        kind, sender, media_type, value = sample
        key = str(number)
        self.db.execute("""
            INSERT INTO messages(message_key,source,account,kind,peer,source_id,text,type,
                                 raw,sender,timestamp_exact,origin,record)
            VALUES (?,'wechat','test',?,?,?,?,?,X'',?,'100','fixture','{}')
        """, (key, kind, PEERS[kind], key, value if media_type == "text" else None, media_type, sender))
        self.db.execute("INSERT INTO events(message_key) VALUES (?)", (key,))
        if media_type == "image":
            self.db.execute("INSERT INTO media VALUES (?, ?, ?, 'digest', 'available', ?)",
                            (key, kind, number, value))

    def verify(self, *kinds, required=REQUIRED, platform="wechat"):
        return verify_baseline(self.db, platform=platform, account="test", since=100, until=200,
                               peers={k: PEERS[k] for k in kinds},
                               required=[row for row in required if row.kind in kinds])

    def test_only_extra_in_scope_messages_are_counted(self):
        self.assertEqual(self.verify(*PEERS), {"direct": 0, "group": 0})
        self.add(13, REQUIRED[2])
        self.add(14, Sample("group", "A", "text", "typo"))
        self.add(15, REQUIRED[8])
        self.assertEqual(self.verify(*PEERS), {"direct": 1, "group": 2})
        self.db.execute("UPDATE messages SET source='qq'")
        self.assertEqual(self.verify(*PEERS, platform="qq"), {"direct": 1, "group": 2})

    def test_each_scope_requires_its_own_samples(self):
        self.db.commit()
        for kind in PEERS:
            with self.subTest(kind=kind):
                self.db.execute("DELETE FROM events WHERE message_key IN "
                                "(SELECT message_key FROM messages WHERE kind!=?)", (kind,))
                self.db.execute("DELETE FROM media WHERE scope!=?", (kind,))
                self.db.execute("DELETE FROM messages WHERE kind!=?", (kind,))
                self.assertEqual(self.verify(kind), {kind: 0})
                self.db.rollback()

    def test_an_extra_cannot_replace_a_repeat_or_a_sender(self):
        self.add(13, REQUIRED[0])
        self.db.commit()
        for sql in (
            "UPDATE messages SET text='typo' WHERE source_id='3'",
            "UPDATE messages SET sender='B' WHERE source_id='11'",
            "UPDATE messages SET text='line one line two' WHERE source_id='2'",
            "UPDATE media SET expected=(SELECT expected FROM media WHERE message_key='9') WHERE message_key='5'",
            "UPDATE messages SET source_id='3' WHERE message_key='4'",
            "DELETE FROM events WHERE message_key='13'",
            "INSERT INTO events(message_key) VALUES ('orphan')",
        ):
            with self.subTest(sql=sql):
                self.db.execute(sql)
                with self.assertRaises(ValueError):
                    self.verify(*PEERS)
                self.db.rollback()

    def test_extras_never_extend_the_authorized_scope(self):
        self.add(13, REQUIRED[0])
        self.db.commit()
        for column, value in (("source", "qq"), ("account", "other"), ("sender", "stranger"),
                              ("peer", "room"), ("timestamp_exact", "99.999"), ("timestamp_exact", "200")):
            with self.subTest(column=column):
                self.db.execute(f"UPDATE messages SET {column}=? WHERE source_id='13'", (value,))
                with self.assertRaises(ValueError):
                    self.verify(*PEERS)
                self.db.rollback()

    def test_incomplete_expectations_and_unselected_chats_fail(self):
        with self.assertRaises(ValueError):
            self.verify(*PEERS, required=REQUIRED[1:])
        with self.assertRaises(ValueError):
            self.verify("group")
