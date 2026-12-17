# Verification record

## T0 | D1, D10

An empty package on x86_64 Linux used stable rustc 1.95.0, Cargo 1.95.0, rustfmt 1.9.0, Clippy 0.1.95 and Python 3.14.7. With `CARGO_NET_OFFLINE=true`, `cargo generate-lockfile` and `cargo fetch --locked` resolved 32 cached packages. See [the source review](DEPENDENCIES.md) for precompile checks. The verifier was inspected before execution. The original extraction reported four matching SHA-256 digests.

Build outputs belong under `target/`. Tests create disposable private data under the system temporary directory. Preparation places only the two ignored inputs under `acceptance/fixtures/`. The application writes only in the selected store. This step checks no application behavior or real client compatibility.

`bash scripts/check.sh t0` verified all four inputs and printed `PASS fixtures only (no implementation tested)`.
## T1 | D2, D6, D7 | B1, B2 (import)

`bash scripts/check.sh t1` passed all four tests after compiling both programs offline. The initial `cargo test --locked --all-features --test t1_import` failed at the first import with exit 2. The new window and conflict checks then exposed two invalid batches accepted with exit 0. After the changes all invalid batches leave the prior rows and events intact. T0 was rerun when enabling raw JSON preservation with the same locked graph.

- `replay_originals_and_translations_then_read_without_inputs_or_driver` exercises `engine/import.rs` and `archive/event.rs`. Replaying each sample twice in each language produced four rows and events per store. The test removes the inputs and uses an isolated copy of the CLI. It joins each event to the original channel, account, conversation, ID, text and bytes.
- `whole_file_rejection_and_inclusive_window_boundaries` accepts both endpoints, zero messages and counts (2,1,1). It rejects a double channel after a valid row, extra or missing final frames, unknown events, mixed scopes, unsupported coverage, reversed or exceeded times, negative counts, (2,2,1) and (1,2,2). SQL confirms the newline, event ID and unknown nested field.
- `archive_namespaces_exact_ids_and_atomic_conflicts` checks `message/identity.rs` and the transaction in `archive/mod.rs`. Equal times and bodies survive, missing/null/empty/zero IDs stay weak, typed strong IDs preserve leading zeros and adjacent large integers. Floating and Boolean IDs fail. Changes to observed time replay. Body, sender, missing self flag, timestamp, type or media conflicts roll back the entire batch.
- `events_span_multiple_pages_and_resume_at_a_midpoint_or_end` compares 389 rows with an independent SQL query, including a resume after row 151 and an empty tail after row 389.

Weak inbox identity depends on the exact input bytes. Consumers must persist their own last successfully handled sequence.
## T2 | D3, D4 | B3, B4 (driver)

The initial offline `cargo test --locked --all-features --test t2_driver` failed with no child response. A seeded checkpoint also caught an ordering difference between structured serialization and sorted JSON. The driver now hashes the complete row serialized as compact sorted-key JSON. `bash scripts/check.sh t2` passed five tests, then T1 and all-target Clippy passed.

- `open_read_both_platforms_and_close_from_unrelated_directory` drives `driver::serve`, `wechat::fields` and `qq::fields` over pipes in an empty environment. It compares all raw fields, Base64 bytes, positions, four high watermarks and envelope IDs.
- `preflight_enforces_physical_selections_paths_layout_and_readonly_sqlite` compares source fingerprints around duplicate scope, dual ownership, duplicate selection, absolute and escaping names, a linked parent, both header bytes, each SQLite sidecar and a missing column. The restored read-only directory opens successfully.
- `last_row_must_still_exist_and_match_the_seeded_checkpoint` uses an independently hashed row to resume and then rejects an edit or deletion at the same high watermark.
- `exact_and_oversize_page_field_and_encoded_frame_limits` covers requests of 32/33 rows, 65,536/65,537 bytes per BLOB and 1,048,576/1,048,577 bytes before LF. `only_registered_scopes_and_matching_envelopes_are_accepted` changes each of the version, request ID, session ID and scope.

These checks stop at the pipe. Archive behavior on child failure is tested separately.
## T3 | D3-D7, D10 | P1, P2, B2-B4 (sync)

The initial `cargo test --locked --all-features --test t3_sync` failed with `usage`. `bash scripts/check.sh t3` passed 12 tests after implementation. T1 and T2 passed again. One concurrent test run hit OS error 26 while executing a fresh copy. The harness now writes executable copies from a separate process so parallel forks cannot inherit a writable handle.

- `fixture_replay_keeps_raw_rows_media_and_independent_progress` compares the complete ID sequence, exact unknown type 987654 and bytes 00FFAE, QQ time 100.25 and source fingerprints. `engine::sync_once` and `archive/progress.rs` commit eight messages, eight events and three media associations with progress 5,1,1,1. Manifest reversal replays. `empty_round_binds_dataset_and_manifest_before_later_append` rejects both kinds of drift after an empty first sync and imports a later append from the original.
- P1 uses `p1_missing_or_empty_mapping_keeps_the_middle_row` for missing and empty names on row 2 with page sizes 1 and 3, independent stores and restart. It checks all IDs, the original sender, fallback, event keys and progress 3. `p1_mapped_sender_replays_across_shards_but_local_weak_keys_do_not` verifies two local IDs mapping to one sender, weak keys at equal positions and strong IDs in separate accounts.
- P2 uses `p2_sparse_peer_selection_and_same_number_group_preserve_all_bytes` to compare complete QQ direct and group rows at page sizes 1 and 3 with other peers, gaps and final positions 9 and 1. `p2_bad_next_cannot_skip_the_unconsumed_row` observes progress 1 after returning row 2 with next 3 and high 4. `engine::validate_page` rejects it and the corrected driver imports the remaining three.
- `qq_uid_fallback_and_adjacent_exact_integer_ids` exercises `message/decode.rs` with equal UID and changed UIN, different UID and same UIN, tagged UID 7 versus fallback UIN 7, neither sender, REAL 42.5, both preserved sender columns and adjacent integers above the double precision boundary. `conflict_on_page_three_retains_only_the_first_two_pages` keeps progress 4 and four messages after the sixth row conflicts. Repair commits rows 5 and 6.
- `fresh_round_rejects_external_database_or_duplicate_owner_before_binding` uses a valid external database and identical bytes restored inside the source. `late_shard_failure_blocks_earlier_appends_and_retries_cleanly` checks unchanged events, progress, jobs and source fingerprints on a shrinking last scope, equal-height edit, missing column, WAL mode or leftover journal. Restoring a read-only directory permits the first shard's append.
- `malformed_pages_and_envelopes_fail_closed_reap_and_resume` exercises `driver/client.rs` and the parent validator. It checks windows, anchors, stalled next, wrong continuation, early empty page, scope, upper bound, order, short and overfull pages, version, ID, session, truncation, encoded limit plus one, oversized sender, timeout and recovery at the exact frame limit. `no_driver_fallback_and_second_request_exit_preserve_committed_page` observes a missing sibling and an exit after the second request. A marker and the absence of the recorded PID in procfs distinguish actual failures from setup errors.

A syntactically plausible sparse page cannot prove absence of omissions. Independent expected row sets check the supplied driver.
## T4 | D5-D7 | P3, P4 and negative controls

The first `cargo test --locked --all-features --test t4_recovery` reported a normal exit in place of 71 and a generic database failure on the event trigger. With test-only exits in `archive/progress.rs` and distinct write diagnostics, `bash scripts/check.sh t4` passed four tests. The full 25-test suite and strict Clippy passed.

- P3 `p3_exit_on_either_side_of_commit_then_restart` starts with one committed row and a new image. Exit 71 leaves message, job, event and progress unchanged. Exit 72 leaves all four committed before a new sync. Independent SQLite reads and two retries confirm one event per message. Empty rounds ignore the hook.
- `p3_event_insert_abort_rolls_back_before_restart` and `p3_last_progress_write_abort_rolls_back_before_restart` install independent SQLite RAISE(ABORT) triggers. The CLI reported `event_write` and `progress_write`. Before removal, a fresh read showed the original message, no job, the original event and progress 1. Retrying after removal commits the image exactly once.
- P4 `p4_late_replay_preserves_every_committed_event_prefix` appends w1, A at 91 and B at 90 after the full fixture. At page size 1 the replay advances wx2 to 2 before exit 71 with eight events, then exit 72 leaves position 3 with nine. Restart and an empty round leave position 4 with ten. The other three scopes stay fixed. The test compares CLI, event keys, message IDs, all prefixes, the two-event tail and empty final read.

`python3 -I -B scripts/mutations.py` ran each minimal source change in a separate disposable copy. Each compiled, failed at the named assertion, and passed the same test after restoring the source. The script contains the exact replacements.

| Defect | Test | Observed failure |
| --- | --- | --- |
| M1 skip an unmapped sender | P1 missing mapping | missing middle row |
| M2 remove the last-row equality check | P2 bad next | accepted prefetch cursor |
| M3 insert events in a second transaction | P3 event INSERT abort | partial message commit |
| M4 assign output sequences by business time | P4 late replay | committed prefix changed |

The transaction checks cover process exits and observed database failures. Power loss and storage hardware failures remain untested.
## T5 | D3, D9, D10 | B4, B6, B7 (media)

`cargo test --locked --all-features --test t5_media` initially showed three pending jobs. After implementing `driver/media.rs`, `media::recover_media`, `media/object.rs` and archive updates, `bash scripts/check.sh t5` passed six tests. T2 (now six), T3, T4 and strict Clippy passed again.

- `missing_retry_deduplicates_exact_bytes_and_preserves_message_keys` binds two identical images and a different late image to the correct three keys. It checks two files, digests, bytes and unchanged events.
- `changed_nonterminal_reference_or_unsafe_path_never_binds` changes the image reference below the checkpoint. It checks rejection of that row, an absolute entry, traversal, intermediate and final symbolic links, a hard link and a directory, with no outside changes.
- `durable_intent_recovers_before_or_after_publication` starts each interruption with a fresh store. Exits 73 and 74 leave a durable internal digest and NULL public hash. Only the latter leaves the final object. With a removed or replaced original, the former waits for matching bytes and the latter claims the verified object. The event prefix stays fixed.
- `corrupt_or_aliased_object_is_never_overwritten` keeps bad bytes and link targets intact and only succeeds after removal of the obstruction.
- `repeated_skipped_or_early_final_block_never_publishes_partial_bytes` changes one response at the second block. Every attempt reaches the marker, reports an offset or length failure, reaps the child and leaves the committed job with no object. A normal retry publishes the full bytes without another event.
- `object_limit_and_one_extra_byte_leave_committed_message_repairable` rejects 2,097,153 bytes and succeeds at 2,097,152. T2 `media_requires_a_registered_row_and_bounded_request` rejects the wrong digest, confirms a 65,536-byte block and single-byte tail, and rejects a request for 65,537.

The reader interprets synthetic metadata only. Tests cover process interruptions, with no guarantee of a durable atomic update across SQLite and the filesystem on power loss.
## T6 | D1, D3, D4, D8 | B4, B5, B7

The first `cargo test --locked --all-features --test t6_watch_security` saw `usage` instead of a completed poll. The writer test initially saw EOF instead of the lock marker. Oversized encoded rows and blocks also exposed generic diagnostics. After adding the watch loop, gates and bounded decoding, `bash scripts/check.sh t6` passed seven tests. The complete 39-test run passed under `unshare --user --map-root-user --net` with Cargo offline. Strict Clippy passed.

- `watch_initial_empty_append_and_reconnect_at_exact_poll_boundaries` uses stdin handshakes after each round of `engine/watch.rs`. It checks the immediate first sync, unchanged second round, append during the pause, exactly three rounds, a failed round, restart, fixed prefix and exclusive tail. No sleep estimates determine assertions.
- `a_second_writer_cannot_race_a_round_or_import` pauses just after the directory lock. Both competing operations return `writer_busy` and a concurrent reader sees the prior prefix. Releasing the first writer and retrying produces one append at position 2.
- `overlap_traversal_and_intermediate_links_fail_before_source_changes` checks equal roots, both nesting directions, traversal and linked parent directories. `preexisting_db_links_companions_and_object_tree_do_not_reach_external_files` tries a linked archive, journal, WAL, shared memory, object tree and a hard link to an external copy of a valid archive. The checked handles and link counts in `paths.rs` precede SQLite opening the constrained path with NOFOLLOW. Input and outside fingerprints stay unchanged. Hashes alone do not establish that no reads occurred.
- `private_store_and_descriptive_codes_keep_content_out_of_logs_and_events` checks owner-only modes, marker-free normal and failing output, event field count and keys, and rejection of a public store. `full_page_field_and_encoding_limits_never_silently_truncate` commits 32 rows including 65,536 bytes, rejects 33 and a 65,537-byte field, then forces an encoded page overflow and retries with smaller pages. `bounded_options_fail_without_starting_a_round` checks both poll parameters, zero page size and a negative event cursor. T3 and T5 additionally send excessive row counts, block bytes and object totals from an invalid peer.

After all stages passed, the first intact verifier invocation on a host-target debug build printed PASS 01 through 08 once each in order. Under a new user and network namespace, `strace -ff -qq -e trace=network,execve,execveat` on that invocation followed the verifier, 15 CLI launches, six driver launches and their threads. No network system calls appeared. A static review of process creation found only the absolute sibling with a cleared environment, private pipes and discarded child diagnostics. No application socket, shell, extension loader, messaging or downloader path was identified. The optional input download runs only in the separate preparation script.
## T7 | Author review and release

`bash scripts/check.sh all` passed on Linux with fresh temporary data. The script verified all four pinned files, checked rustfmt, ran locked Clippy with warnings denied, ran the locked all-feature tests, checked that every named test reported success, reran each mutation in a disposable copy, verified the ordered black-box output, and exercised both no-default-feature release binaries. The separate `cargo clippy --locked --all-targets --no-default-features -- -D warnings` check also passed. All builds used Cargo offline. The README example and read-only SQL ran as written.

| Integration target | Passed | Additional cases from author review |
| --- | ---: | --- |
| [t1_import](tests/t1_import.rs) | 6 | `fractional_timestamp_on_the_far_side_of_a_boundary_is_not_rounded_away` |
| [t2_driver](tests/t2_driver.rs) | 7 | Media reference and block checks are included here. |
| [t3_sync](tests/t3_sync.rs) | 18 | `generated_rowid_alias_cannot_hide_late_rows_in_the_last_shard`, `fractional_qq_anchor_round_trips_through_the_driver` |
| [t4_recovery](tests/t4_recovery.rs) | 4 | P4 captures all five independent archive and CLI snapshots before comparing consecutive prefixes. |
| [t5_media](tests/t5_media.rs) | 8 | `interrupted_reuse_of_existing_object_leaves_no_temporary_duplicate` |
| [t6_watch_security](tests/t6_watch_security.rs) | 7 | The synchronization helpers also pass compilation checks with the feature off. |

The final run passed 50 integration tests with none ignored. The first author review reproduced four failures before the fixes.

- A file with a timestamp just above the upper bound was accepted after floating-point rounding. `message/time.rs` now orders normalized decimal digits and stores `timestamp_exact`. Equal values with trailing zeros replay, while a change below double precision conflicts.
- A generated column named `rowid` hid a physical row. `driver::check_table` now checks generated columns as well as ordinary columns. The malformed final scope fails preflight with no committed progress. Repair imports the hidden append.
- A QQ REAL timestamp changed from 1700000000.0000021 to 1700000000.000002 on the wire. After repeating T0 and enabling precise float parsing, the unchanged source resumes. An additional release run compared all 1,000 synthetic values from two series against the raw records after two syncs. The series used 1700000000 plus multiples 1 through 500 of two to the power of -22, and 100.12345678901234 plus integers 0 through 499. The earlier parser changed 64 of those values. The final build changed zero.
- Reusing an existing digest after interruption could leave two files for one object. Recovery now clears only the corresponding checked staging path before verifying the published digest. Both interruption points recover with one file and unchanged events even after deleting the original.

### Follow-up regressions

Each correction started with a failing CLI or protocol test. After the fixes, `bash scripts/check.sh` passed with each argument from `t0` through `t6` under a new network namespace. The counts above include seven additional integration tests.

- T1 `import_inside_store_preserves_inputs_and_never_opens_sqlite` reproduced a successful import that deleted the input named `archive.db-journal`. The normalized path check now rejects the store itself, nested inputs and the journal, WAL and shared memory names. Input bytes survive, no archive appears and the same data outside the store imports three events.
- T5 `a_status_or_an_exit_after_media_bytes_keeps_the_job_retryable` requests block two of a 131,076-byte image at offset 65,536. A late rejection previously returned success. Both late status replies now fail with `media_interrupted`. A peer exit closes the pipe and produces `driver_exit`. Each failure leaves one pending job without a digest, no files and one event. Two real retries produce the exact image and preserve that event.
- T3 `incompatible_final_peer_affinity_blocks_every_scope_before_paging` changed QQ group column `40021` to INTEGER. Page size one initially committed seven messages, seven events, three progress rows and three jobs before failing. It now reports `layout` with all four counts zero, no binding and no objects. Repair with VARCHAR restores the full fixture. T2 `open_checks_the_declared_affinity_of_each_selected_table` also rejects incompatible WeChat, mapping and QQ columns during Open and checks fractional time and BLOB bytes with equivalent declarations.
- T3 `parent_rejects_bad_open_response_before_initializing_the_store` and the fresh B3 cases initially found `archive.db` after a bad anchor, invalid path, duplicate owner, generated column or missing driver. The store directory now remains empty. T6 checks that unsafe output entries remain the only entries. T3 `an_empty_existing_archive_waits_for_successful_preflight` preserves a zero-byte archive until a missing final shard is restored. The empty-source binding and committed-page recovery cases also pass.
- T3 `schema_failure_rolls_back_all_initial_ddl_and_allows_a_sync_retry` obstructs creation of the progress table during initial import. The failed batch left ten schema entries including the two fixture entries. Atomic initialization retains only those two. Removing the obstruction allows sync to import eight messages and events with all four positions and three jobs.

### Coverage review

| Decision | Rationale and applicable boundary | Observed check |
| --- | --- | --- |
| D1 | Separate dependency preparation and runtime. Trust the local toolchain and pinned packages. | T0 provenance, T6 and T7 process traces, release fault checks |
| D2 | File-level integrity protects local window completeness. | T1 B1 and B2, verifier 01 and 02 |
| D3 | Versioned, bounded, sequential pipes constrain a trusted sibling and allow failure cleanup. | T2, T3 and T5 B4, T6 limits, verifier 08 |
| D4 | Synthetic files have no account column. Preflight must enforce ownership, structure and read-only state. | T2 and T3 B3, T6 B7, verifier 03 and 08 |
| D5 | An append-only source uses filtered high watermarks, consumed rows and last-row anchors. | P1, P2 and P4, B3, generated-column and REAL checks |
| D6 | Strong and fallback identities separate replay from ordering. Preserve raw values as stored. | T1 and T3 B2, P1 and P2, verifier 03 |
| D7 | One writer and one transaction per page keep jobs, messages, events and progress together. | P3, P4, B5, verifier 05 and 06 |
| D8 | Immediate polling and consumer-owned sequences support reconnects. | T6 B5, P4 and release watch |
| D9 | A durable digest bridges two local writes during process recovery. | T5 B6 and B7, verifier 04 and 07 |
| D10 | UTF-8 QQ text and fixture JSON image references apply only to synthetic rows. | T3 raw fields and unknown bytes, T5 image checks, release smoke run |

Author review covered 10/10 decisions. The stage entries above map all 11/11 scenario groups (P1-P4 and B1-B7) to named tests and their individual conditions. The final run detected 4/4 mutations at their designated assertions and passed the restored tests. The original verifier reported 8/8 in order, covering sample replay, invalid windows, shard selection, media repair, transaction recovery, event replay, media confinement and manifest rejection.

[The production check](scripts/release.py) used a fresh temporary directory with no PATH entry in the child environment. It replayed both English files, resumed events, synced the fixture and watched an append and an empty round. It checked a stable eight-event prefix, one new event, three repaired image associations and the exact PNG bytes. Separate new sources and stores ignored each of `before_commit`, `after_commit`, `before_publish`, `after_publish`, `poll_gate` and `writer_gate`. Every case committed eight messages and events and published the expected object.

### Runtime observation and remaining scope

The final debug verifier and production checks ran separately under `unshare --user --map-root-user --net` and `strace -ff -qq -e trace=network,execve,execveat`. Each trace included its Python harness. Debug launched 15 CLI and six driver processes. Release launched 23 CLI and nine driver processes. Neither trace contained a network syscall or an additional helper invocation. A separate release sync with a hard-linked valid archive returned `file_alias`. A trace of open, openat, openat2, newfstatat and statx showed five archive or sidecar metadata queries and zero opens of those paths. With traversal in the final manifest entry, sync returned `path`, made four such metadata queries, opened none of those paths and left an empty store directory.

These observations cover the executed paths, installed libraries and host. They do not exclude unobserved branches or behavior on another build, and isolation here depends on host permissions. Writing and reading as the same user assumes stable directories during a round. Source mutations outside the append-only model, power loss and consumer-side duplicate handling remain outside the guarantees.

| Scope | Status |
| --- | --- |
| Linux synthetic offline contract | Passed the above author checks |
| macOS build | Unverified |
| Real WeChat or QQ access and decoding | Unverified and outside this implementation |
| Upstream program safety audit | Unverified. Only pinned fictional data and the license were used. |

This is the implementation author's record. Independent review results belong with the review.

### Fresh-copy replay

A clean directory received only the intended public files, excluding build outputs and both original data files. Every public file decoded as ASCII and all relative documentation links resolved. The two originals were restored with `python3 -I -B scripts/kit.py --from-dir "$ORIGINALS"` under network isolation. A clean `unshare --user --map-root-user --net bash scripts/check.sh all` passed all 50 tests, four mutation and restoration pairs, eight ordered checks and all production runs. The separate download option was also tested during preparation in an empty copy and produced the same digests.
