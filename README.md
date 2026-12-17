# Darkrunner

Archive fictional WeChat and QQ messages on Linux. `msg` imports JSON files, synchronizes synthetic SQLite shards and replays committed events. Its sibling `msg-driver` reads only the selected local source. Once archived, messages and events remain readable without the source or driver.

Use local directories you control. Keep real clients, credentials and chat data out of this workflow. The [fixture format](docs/format.md) defines the supported data, limits and failure behavior.

The [Linux client lab](lab/README.md) inspects dedicated test volumes read-only. Both signed-in clients passed the sandbox checks. SQLite returned `SQLITE_NOTADB` for both candidate stores, so live message reads remain [blocked](PLAN.md#linux-clients). The [`msg receive` example](lab/README.md#receive-a-text-window) checks a fictional chatlog-keeper text window against a private request. Run `bash scripts/check.sh clients` to repeat the fictional two-platform suite twice without clients or logins.

## Prepare once

Use stable Rust with rustfmt and Clippy, a system linker, pkg-config, SQLite 3.38 or later with JSON support, Bash, GNU coreutils and Python 3.9 or later with sqlite3. Run commands at the project root. Check [dependency provenance and build hooks](DEPENDENCIES.md) before compiling.

First try the local Cargo cache.

```bash
cargo fetch --locked --offline
```

If packages are missing, use `cargo fetch --locked` during preparation on a machine with authorized crates.io access. Review the resolved sources before building there.

The [English examples](examples/) are ready to import. The unchanged verifier also needs two original fictional files. To prepare offline, set `ORIGINALS` to a directory containing the original `inbox.json` and `readback.ndjson`.

```bash
python3 -I -B scripts/kit.py --from-dir "$ORIGINALS"
```

Alternatively, download only these two data files from the [pinned public examples](https://github.com/labazhou2024/chatlog-keeper/tree/014d9d18621c12e578af41170e229cdbcdf8a72c/examples) during preparation.

```bash
python3 -I -B scripts/kit.py --download
```

The preparation script checks hashes before creating the ignored files. It refuses to overwrite mismatches. See the [sample license](acceptance/fixtures/LICENSE-chatlog-keeper.txt).

## Verify offline

```bash
bash scripts/check.sh all
```

This checks all four pinned inputs, formatting, Clippy, integration tests, four isolated mutations, the full black-box suite and fresh release runs. For a single stage use `t0` through `t6` in place of `all`. T0 verifies preparation only. See the [plan](PLAN.md) and [verification record](VERIFICATION.md).

## Try the release programs

After the full check, create an isolated example directory and load the translated files. Keep import files and the source directory outside the store.

```bash
host="$(rustc -vV | sed -n 's/^host: //p')"
msg="$PWD/target/acceptance/$host/release/msg"
work="$(mktemp -d)"
store="$work/store"
"$msg" import --format inbox --input examples/inbox.json --store "$store"
"$msg" import --format window --input examples/readback.ndjson --store "$store"
"$msg" events --store "$store" --after 0
```

The stream contains four NDJSON rows. Save the last successfully handled `seq` and pass it to `--after` to reconnect. Each event contains only `seq`, `message_key` and `event` with value `message_created`. A retry can replay events. Deduplicate by key when needed.

Build the four-scope fictional source locally, sync it, then watch two more rounds.

```bash
python3 -I -B - "$work/source" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "acceptance")
import verify
verify.fixture(Path(sys.argv[1]))
PY
"$msg" sync --source "$work/source" --store "$store" --page-size 3
"$msg" watch --source "$work/source" --store "$store" --interval-ms 100 --max-polls 2
"$msg" events --store "$store" --after 4
```

The fresh example adds eight events and registers three image jobs. Adding `later.png` to the source media directory and syncing again repairs the missing image without a new message event. Keep both release programs together. Successful writes produce no output. Errors return a nonzero status and a code on stderr.

## Read the archive

Use a SQLite shell if available. The first query selects a key from the stream. Replace its subquery with a quoted message key to inspect a specific row. The raw JSON record retains the complete inbox item, window frame or typed database row including unknown fields. The `origin` column records the fallback identity or physical position.

```bash
sqlite3 -readonly "$store/archive.db" <<'SQL'
SELECT message_key,source,account,kind,peer,source_id,type,text,hex(raw),
       sender,raw_type,timestamp,timestamp_exact,hex(media),event_id,record,origin
FROM v_messages
WHERE message_key=(SELECT message_key FROM v_events ORDER BY seq LIMIT 1);

SELECT e.seq,m.message_key,m.source_id,m.status,m.sha256
FROM v_media AS m JOIN v_events AS e USING(message_key) ORDER BY e.seq;

SELECT json_extract(scope,'$.dataset') AS dataset,
       json_extract(scope,'$.chat.source') AS source,
       json_extract(scope,'$.chat.account') AS account,
       json_extract(scope,'$.chat.kind') AS kind,
       json_extract(scope,'$.chat.peer') AS peer,
       json_extract(scope,'$.file') AS file,last_rowid
FROM v_progress ORDER BY scope;
SQL
```

The [archive schema](src/archive/schema.sql) defines the four views. Archive rows and objects contain plaintext. Keep the store private and avoid copying query results into logs.
