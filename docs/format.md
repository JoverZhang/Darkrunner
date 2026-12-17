# Supported formats and guarantees

## Files

Keep import files outside the store. The importer checks normalized paths before opening SQLite. It returns `overlap` for an input at or under the store path, including files named like SQLite journals.

An inbox is one UTF-8 JSON array. Each record has exactly one of `chat_room` (WeChat) and `chat_uid` (QQ), plus `account_id`, `conversation_type`, `conversation_id`, a numeric `ts` and string `content`. See [the example](../examples/inbox.json).

A [window](../examples/readback.ndjson) is a single NDJSON stream with zero or more message frames followed by exactly one `window_end`. Message timestamps lie in the closed interval from `since` to `until`. Frames share a source, account and conversation. Coverage must be `local_only`. The nonnegative integer count `records` must cover `emitted`, which must equal the message count. Local coverage cannot establish completeness on any client. The importer validates the whole file and commits in one transaction without moving shard progress.

## Scoped receive

[`msg receive`](../lab/README.md#receive-a-text-window) reads one window from noninteractive stdin. The owner-only request file must be a regular file outside the archive. It contains exactly four JSON strings, `source` (`wechat` or `qq`), `account_id`, `conversation_type` (`direct` or `group`) and `conversation_id`. WeChat group IDs end in `@chatroom`. Use exact IDs and pass inclusive integer Unix seconds as `--since` and `--until`.

The command checks every record against the request and verifies both time bounds and the source on the final frame, including for empty windows. It requires a nonempty `source_offset`. It rejects unreadable records, WeChat types other than text (1) and recognized attachment metadata. A rejected window adds no messages or events. The caller must establish the account, active session and authorization at the source. Passing these checks cannot establish that an upstream reader returned every message.

QQ records can have an empty `sender_uid`. Imports retain `sender_qq` in the sender object when available. Replays of older rows check the number in the original record.

## Synthetic source

The source contains a version 1 `manifest.json`, ordinary SQLite files and optional media under `media/`. Use the [fixture builder](../acceptance/verify.py) for the exact table layouts. This minimal manifest selects a direct conversation.

```json
{
  "fixture_version": 1,
  "dataset": "lab1",
  "sources": [
    {"source":"qq","account":"A","kind":"direct","peer":"123","file":"qq.db"}
  ]
}
```

Each scope combines the dataset, source, account, kind, peer and relative file name. Use nonempty identifiers and at least one scope. The first successful preflight binds the store to the entire set, including scopes without rows. Manifest order can change. A physical database belongs to one platform and account. A table selection can appear only once per file, with QQ selections additionally distinguished by peer.

- WeChat selects `Msg_` followed by lowercase MD5 of the UTF-8 peer. Sender resolution follows message selection. A missing or empty `Name2Id` match uses the shard and raw sender ID. Types 1 and 3 mean text and image. All other types retain their original bytes as unknown.
- QQ uses `c2c_msg_table` with `40030` for direct messages and `group_msg_table` with `40021` for groups. The synthetic `40800` column contains UTF-8 text unless the optional `fixture_image BLOB` column holds a non-null value. That value supplies the synthetic image metadata. Absent or null metadata leaves the existing text representation and checkpoint digest unchanged. A nonempty `40020` UID takes priority over a positive `40033` UIN. Their namespaces differ. Both original columns stay in the record.
- Open checks the declared SQLite affinity of every selected column, including `Name2Id.user_name` and both QQ peer columns when selected. Declarations with the same affinity work interchangeably, such as `VARCHAR` and `TEXT`. Row decoding checks the stored values separately.
- SQLite sources must have positive increasing row IDs and both file format version bytes set to 1. WAL, shared memory, leftover journals, views and schema changes are unsupported. Keep files and directory entries stable during a round. Append rows or change image availability between rounds.

## Identity and time

[Message keys](../src/message/identity.rs) use SHA-256 over length-prefixed, versioned UTF-8 fields. A conversation and format namespace isolate IDs. Synthetic rows also include the dataset. Strong IDs use WeChat `server_id`, imported QQ `msg_id` or synthetic QQ `40001`. Integer IDs use exact decimal text. Other nonempty strings retain their spelling. SQLite storage class after column affinity determines what the reader sees. Float and Boolean IDs are invalid.

Missing, null, empty and zero IDs use a separate fallback namespace. Inbox fallback uses the file digest and zero-based array index. Window fallback uses the nonempty `event_id`. Database fallback uses the shard and row ID. Changing file bytes or switching formats can create new identities. A digest of a guessable identity offers limited privacy.

Replays must agree on business time, original body, sender identity, raw type and media metadata. Imported sender identifiers and `is_self` preserve the distinction between missing and present. Display names, observation time and resolved local sender numbers do not define identity. Conflicts roll back the file or page. `timestamp_exact` retains the normalized decimal value. `timestamp` is a SQLite numeric projection. Use the exact form for subsecond precision beyond a double. Decimal exponents must fit signed 32 bits.

## Process and recovery

The parent takes an exclusive store directory lock for each write. `watch` starts immediately, sleeps only between completed rounds, and stops on the first failure. A later invocation resumes the committed scopes. The sibling process receives the source root, a cleared environment and private pipes. Its only operations are Open, ReadPage, ReadMedia and Close. [Protocol types](../src/driver/protocol.rs) define the version 1 NDJSON envelope, monotonic request ID and session. BLOBs use standard Base64.

Open establishes independent read transactions and filtered maximum row IDs. The parent checks all windows and previous raw row digests before creating a new archive, binding the manifest or writing a page. A failed first preflight can leave an empty private directory so competing writers still lock the same directory. Existing stores can need SQLite journal recovery to read prior checkpoints. The writer installs the schema in one transaction after preflight.

A changed or missing checkpoint row stops the round. Earlier edits or replacement by an identical shard may escape detection. Independent shards have no shared snapshot.

Each page advances only to its last consumed row, including a page of duplicates. Empty pages leave progress unchanged. The transaction checks the previous checkpoint and commits new messages, image jobs, unique creation events and the next checkpoint together. Earlier pages survive failure. Events use a permanent increasing sequence independent of source position and business time. Readers drain batches of 128 through the committed upper bound observed at startup. Gaps in sequence numbers are valid.

Both platforms use a UTF-8 JSON object for synthetic image metadata. It has a `fixture_media` path relative to `media/`. The child rechecks the stored scope, position and raw digest. The parent retries pending and missing jobs even on empty rounds. An initial `Missing` reply leaves the job retryable. An initial `Rejected` reply ends retries for an invalid reference. Once bytes arrive, either status interrupts the round with `media_interrupted`. A closed pipe also fails the transfer. In both cases the job remains retryable and the parent discards the partial file.

Chunks must have contiguous offsets, stable total size and an exact final marker. The parent writes a private file, persists the expected digest, atomically renames it under `objects/<sha256>`, then publishes the digest through `v_media` as available. Only matching bytes may satisfy a durable expectation. A verified published object can finish a pending job without the original. Corrupt objects block repair until addressed. These are process-exit guarantees. Power-loss recovery is unverified.

## Limits and error codes

| Resource | Inclusive bound | Failure |
| --- | --- | --- |
| Import file or receive stream | 16 MiB | `input_limit` |
| Receive request file | 16 KiB | `input_limit` |
| Manifest | 1 MiB | `input_limit` |
| Protocol frame in either direction | 1,048,576 encoded bytes excluding LF | `frame_limit` |
| Page | 1 to 32 rows, watch uses 16 | `page_limit` |
| Source text or BLOB field | 65,536 bytes before Base64 | `field_limit` |
| ReadMedia request | 1 to 65,536 bytes | `block_limit` |
| Object | 2,097,152 bytes | `object_limit` |
| Response or child shutdown | 3 seconds each | `driver_timeout` |
| Watch interval and round count | 1 to 60,000 ms and 1 to 10,000 polls | `poll_limit` |

The frame limit applies after JSON escaping and Base64 expansion. Reduce the page size if a response exceeds it. Open and resume metadata must also fit. A malformed reply or timed-out child stops the round without committing the failed page. Oversized images leave their messages and events readable. Source paths and outputs must be disjoint. Avoid symbolic links, hard-linked files, absolute entries and parent traversal. The store and object directories must belong to the current user and exclude group and other access. The process boundary does not protect against malicious replacement by the same user during a round.

## Code map

The two [entry points](../src/bin/) dispatch to [import, receive, sync and watch](../src/engine/) or [driver service](../src/driver/). The parent validates each page before [decoding](../src/message/). [Archive transactions](../src/archive/) own the only writes to SQLite. [Media recovery](../src/media/) owns staging and publication. [Path checks](../src/paths.rs) apply to both programs. Production builds omit test-only interruption and synchronization hooks.
