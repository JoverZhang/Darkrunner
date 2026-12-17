# Local database archive plan

Read message history and later arrivals directly from the authorized Linux WeChat and QQ databases and local media. A public API is not required. Keep one driver boundary between the client files and the archive writer. Both platforms must pass independently.

```text
test account's local databases and media (read-only view)
    -> platform-specific driver -> validated pages and image references
    -> msg -> private archive, checkpoints, objects and creation events
```

## Linux clients

The operator completed setup on both clients. Both renderer checks passed. [Local storage checks](lab/README.md#inspect-storage) found one candidate database per client. SQLite could not read either schema. Live access is blocked at step 3. Preserve the signed-in volumes and the original sample window.

| Step | Evidence required |
| --- | --- |
| 1. Inspect the signed-out lab | Validate the pinned binaries, isolated homes, desktop access, main process restrictions and any visible renderer sandboxes. Inventory only the two test volumes through read-only mounts. Separate application state from potential account stores. |
| 2. Prepare the baseline once | The operator signs in to each test account. The everyday account stays on its own device. If the WeChat login window exposes no renderer, follow the [staged check](lab/README.md#isolation-and-verification). Verify both renderer sandboxes before the operator sends the private baseline in the direct and two-person group conversations. The account store may first appear during this session. |
| 3. Establish local access | Compare scoped metadata before and after setup. Bind the test account, two exact chat IDs and approved time window before reading message content. Verify the database format, schema, permissions, journal mode, consistent snapshot and media layout. Record the evidence separately for each client version. |
| 4. Implement the readers | Use read-only handles and bounded pages. Map local IDs, sender and direction, exact timestamps, text and image references. Reject unsupported data, stale sessions, scope drift and inconsistent snapshots before committing. Preserve the last committed checkpoint. Never route a profile through the fixture reader. |
| 5. Verify unattended reads | With the browser disconnected, repeat direct, group and combined runs from fresh archives. Match all [required samples](lab/README.md#verify-the-live-baseline) one to one. Count extra authorized messages separately. Verify exact identities and event counts across runs, excluded rows, idle syncs, restart, retries and cursor replay. |
| 6. Verify the final increment once | After both platforms pass, save the actual counts and cursors. The operator sends one new direct text per platform. Require exactly one new message and creation event per archive, no group or image changes and zero additions on retry. Keep the original baseline window for future runs. |

An absent account database before login leaves its format unknown. A recognizable [SQLite header](https://www.sqlite.org/fileformat2.html) alone cannot establish readable tables or ownership. An unrecognized header alone cannot prove encryption.

An isolated reader may use database keys provisioned for the operator's test account. A key can open data beyond the two requested conversations. Keep it inside the reader and enforce the approved scope before querying messages. If the reader cannot open that account read-only, stop the round. Never probe client memory for secrets, change client protections or drive the chat UI.

For a live SQLite source, validate a consistent read transaction and its [WAL prerequisites](https://www.sqlite.org/wal.html). Do not copy only the main file, force a checkpoint or use [immutable mode](https://www.sqlite.org/uri.html) on changing files. If consistency or visibility of committed rows cannot be established, report `BLOCKED` without writing archive data. Keep identifiers, chat content, samples and the operator guide private.

[Lab evidence and commands](lab/README.md) track current observations. Desktop health, local database access and complete live acceptance are separate results.

### Existing readers

Use the pinned [chatlog-keeper reader](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/docs/receive.zh.md) for both clients. The [adapter](lab/keeper.py) reuses its single-conversation request, page readers and window formatter. It requires previously authorized reader state and disables live key extraction on both platforms. The upstream WeChat test covers 4.1.13.9. Compatibility with our WeChat 4.1.13.29 and QQ 3.2.34-53644 remains unverified.

| Decision | Evidence to reuse | Check in Darkrunner |
| --- | --- | --- |
| Receive a window | [Time bounds](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/receive.py#L104-L133) and [scoped paging](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/cli.py#L2265-L2470) | [Verify the returned window](lab/README.md#receive-a-text-window) against the same private request and inclusive Unix seconds. Reject incomplete or mismatched input before writing. |
| Locate the stores | [Directory and marker rules](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/locate.py#L93-L123) and [Linux test cases](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/tests/test_linux_platform.py#L75-L94) | Limit discovery to the two dedicated homes. Keep candidate detection separate from account binding and schema access. |
| Read WeChat | [Table fixture](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/tests/test_wechat_paged_reader.py#L21-L68), [page query and sender resolution](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/wechat_db.py#L2124-L2189) and [image metadata](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/wechat_db.py#L1750-L1768) | Select the exact chat table. Keep rows with missing sender mappings. Verify image references independently of the fixture JSON. |
| Read QQ | [Table fixture](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/tests/test_qq_keyset_pages.py#L17-L76), [peer and time filters](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/qq_db.py#L2855-L2888), [page boundary](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/qq_db.py#L3167-L3198) and [body decoder](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/chatlog_keeper/qq_db.py#L1500-L1522) | Keep separate chat types and peer columns. Advance only over returned rows. The upstream paging test substitutes UTF-8 for the live protobuf decoder. |
| Resume safely | [Committed QQ snapshots](https://github.com/labazhou2024/chatlog-keeper/blob/014d9d18621c12e578af41170e229cdbcdf8a72c/docs/qq-snapshots.md), wxkit's [per-shard positions](https://github.com/liusheng22/wxkit/blob/80f52fc2c3fb2b583e2d1f5e9af427b1a7d0474a/src/domain/message.rs#L737-L759) and [delivery order](https://github.com/liusheng22/wxkit/blob/80f52fc2c3fb2b583e2d1f5e9af427b1a7d0474a/src/domain/watch.rs#L213-L239) | Verify committed WAL visibility. Save progress with the archive transaction. Test same-second arrivals, retry and restart. |

The [offline cases](tests/clients.rs) check the two published text fixtures. The [wxkit compatibility matrix](https://github.com/liusheng22/wxkit/blob/80f52fc2c3fb2b583e2d1f5e9af427b1a7d0474a/docs/compatibility-and-risk.md#L3-L14) lists no tested Linux build. Use it for WeChat behavior only. [WeChatDataAnalysis](https://github.com/LifeArchiveProject/WeChatDataAnalysis/blob/9263bff1b098c3d567d289f94c82b6f7b7e70bba/src/wechat_decrypt_tool/routers/chat_realtime_sse.py#L345-L439) is background on change detection.

The [text window check](lab/README.md#receive-a-text-window) passed with synthetic pages for all four platform and chat combinations. The lab still needs an authorized reader for each account. Verify the account, current session, catalog and committed WAL before reading the approved window. Verify image references and bytes before running the baseline. A successful text import cannot satisfy the image checks.

## Offline baseline

The original T0-T7 checks use fictional JSON and synthetic SQLite shards in owner-controlled directories. The source tree stays stable during a round. Between rounds, row IDs increase and media can arrive or disappear. The fixture reader stays isolated from real profiles. Run `bash scripts/check.sh clients` for the repeatable two-platform cases.

### Offline acceptance boundaries

- Run `msg` in a separate process. Its status, diagnostics and event stream cover the user contract but cannot prove rollback by themselves.
- Exercise `msg-driver` over its actual pipes. A controlled peer can produce malformed responses. A valid sparse page alone cannot prove completeness.
- Reopen the documented SQLite views and inspect object bytes, independent of both processes. These checks cannot prove power-loss safety.
- Interrupt test binaries, force database errors and retry. Dedicated exit codes and synchronization points distinguish the intended failure from startup errors. Release checks use fresh data with the same environment values.

### Offline test order

| Step | Evidence required before moving on |
| --- | --- |
| T0 | Verify inputs, lockfile and build hooks before compiling. |
| T1 | Import and replay atomic files. Reopen and page events without a source. |
| T2 | Read both platforms in the child. Reject invalid layouts, anchors and frames. |
| T3 | Validate every window before committing pages. Compare independent keys, raw data and progress. |
| T4 | Interrupt and abort transactions, check reconnects and run four mutations in disposable copies. |
| T5 | Stream media, interrupt publication and verify recovery without duplicate events. |
| T6 | Exercise watch, concurrency, output privacy and process boundaries. Run the intact acceptance suite. |
| T7 | Recheck the final source, mutations and production binaries from new temporary data. Record the evidence. |

[Verification](VERIFICATION.md) tracks completion. Recheck T0 after a dependency change. Recheck affected steps after fixes.

### Design review

A single writer owns the local archive. A bounded driver session owns the read views. Consumers store their last successful event sequence separately from the archive's per-scope source position. The identity design follows the stable resource identifier guidance in AIP-122. AIP-158 informs bounded pagination. The private protocol requires explicit versioned positions instead of opaque page tokens because the parent must validate the final consumed row. The CLI exposes a durable exclusive event cursor and drains a fixed range itself. These AIPs are design guidance. The documented local contract defines the required behavior.

Unverified assumptions include the stability of real accounts and IDs, real message encodings and any platform beyond Linux. A matching last-row digest cannot identify all earlier edits or identical replacements. The same user can replace a binary or race a file check. Keep the installation and directories under your control.

### Offline status

T0 through T6 are complete. T7 implementation checks and author review are complete. The [verification record](VERIFICATION.md) includes follow-up checks for import paths, media interruptions, schema compatibility and first sync. Independent review is tracked separately. The remaining unknowns are real client behavior, macOS compatibility and upstream safety. None is a prerequisite for running this synthetic Linux example.
