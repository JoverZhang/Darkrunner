CREATE TABLE IF NOT EXISTS messages (
    message_key TEXT PRIMARY KEY NOT NULL,
    source TEXT NOT NULL, account TEXT NOT NULL, kind TEXT NOT NULL, peer TEXT NOT NULL,
    source_id TEXT, text TEXT, type TEXT NOT NULL, raw BLOB NOT NULL,
    raw_type INTEGER, sender TEXT NOT NULL, timestamp_exact TEXT NOT NULL,
    timestamp NUMERIC GENERATED ALWAYS AS (timestamp_exact), media BLOB,
    origin TEXT NOT NULL, record TEXT NOT NULL, event_id TEXT
);
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    message_key TEXT UNIQUE NOT NULL REFERENCES messages(message_key)
);
CREATE VIEW IF NOT EXISTS v_messages AS SELECT * FROM messages;
CREATE VIEW IF NOT EXISTS v_events AS SELECT seq, message_key FROM events;
CREATE TABLE IF NOT EXISTS binding (
    id INTEGER PRIMARY KEY CHECK(id=1), manifest TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS progress (
    scope TEXT PRIMARY KEY NOT NULL, last_rowid INTEGER NOT NULL CHECK(last_rowid>0), anchor TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS media (
    message_key TEXT PRIMARY KEY NOT NULL REFERENCES messages(message_key),
    scope TEXT NOT NULL, position INTEGER NOT NULL, row_hash TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','available','missing','rejected')),
    expected TEXT, CHECK(status!='available' OR expected IS NOT NULL)
);
CREATE VIEW IF NOT EXISTS v_progress AS SELECT scope,last_rowid FROM progress;
CREATE VIEW IF NOT EXISTS v_media AS
    SELECT message_key,source_id,status,CASE WHEN status='available' THEN expected END AS sha256
    FROM media JOIN messages USING(message_key);
