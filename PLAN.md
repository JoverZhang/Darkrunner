# Offline archive plan

This package targets owner-controlled local Linux directories with synthetic SQLite shards and fictional JSON only. The source tree stays stable during a round. Between rounds, row IDs increase and media can arrive or disappear. No client adapter or network helper belongs in these binaries.

## Acceptance boundaries

- Run `msg` in a separate process. Its status, diagnostics and event stream cover the user contract but cannot prove rollback by themselves.
- Exercise `msg-driver` over its actual pipes. A controlled peer can produce malformed responses. A valid sparse page alone cannot prove completeness.
- Reopen the documented SQLite views and inspect object bytes, independent of both processes. These checks cannot prove power-loss safety.
- Interrupt test binaries, force database errors and retry. Dedicated exit codes and synchronization points distinguish the intended failure from startup errors. Release checks use fresh data with the same environment values.

## Order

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

## Design review

A single writer owns the local archive. A bounded driver session owns the read views. Consumers store their last successful event sequence separately from the archive's per-scope source position. The identity design follows the stable resource identifier guidance in AIP-122. AIP-158 informs bounded pagination. The private protocol requires explicit versioned positions instead of opaque page tokens because the parent must validate the final consumed row. The CLI exposes a durable exclusive event cursor and drains a fixed range itself. These AIPs are design guidance. The documented local contract defines the required behavior.

Unverified assumptions include the stability of real accounts and IDs, real message encodings and any platform beyond Linux. A matching last-row digest cannot identify all earlier edits or identical replacements. The same user can replace a binary or race a file check. Keep the installation and directories under your control.
## Status

T0 through T6 are complete. T7 implementation checks and author review are complete. The [verification record](VERIFICATION.md) includes follow-up checks for import paths, media interruptions, schema compatibility and first sync. Independent review is tracked separately. The remaining unknowns are real client behavior, macOS compatibility and upstream safety. None is a prerequisite for running this synthetic Linux example.
