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

An absent account database before login leaves its format unknown. A recognizable [SQLite header](https://www.sqlite.org/fileformat2.html) alone cannot establish readable tables or ownership. An unrecognized header alone cannot prove encryption. If a store is protected and no authorized read-only method is available, stop that reader. Never extract keys, copy credentials, inject code, change client protections or drive the chat UI.

For a live SQLite source, validate a consistent read transaction and its [WAL prerequisites](https://www.sqlite.org/wal.html). Do not copy only the main file, force a checkpoint or use [immutable mode](https://www.sqlite.org/uri.html) on changing files. If consistency or visibility of committed rows cannot be established, report `BLOCKED` without writing archive data. Keep identifiers, chat content, samples and the operator guide private.

[Lab evidence and commands](lab/README.md) track current observations. Desktop health, local database access and complete live acceptance are separate results.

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
