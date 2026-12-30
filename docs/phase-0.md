# Phase 0 architecture decisions

**Decision** — Proceed with synthetic Phase 1 work. Freeze the [public acceptance contract](acceptance-contract.md) for independent testing. The private-data gate and stable file format remain open. No real PM data should enter this prototype.

## Architecture for Phase 1

1. **Keep redb and immutable deltas.** In experimental format 2, key records by entity ID then revision. Key both adjacency directions by endpoint, revision and edge ID. Resolve the branch ancestry once per snapshot. Scan candidate versions newest first, rejecting sibling revisions and respecting tombstones. A separate revision-first changed-ID index bounds diff enumeration to the divergent suffixes. A fork still writes only a head.
2. **Defer shared-root and checkpoint complexity.** Entity-first seeks removed the dominant repeated cost in the tested hub workload. Opening a snapshot still walks its ancestors. Reads can scan many sibling versions of the same ID and hubs with repeated rewires can accumulate many entries. Measure long-lived, heavily interleaved branches before promising a fixed latency. If snapshot setup dominates, prototype shared ancestor segments. If version scans dominate, test per-entity checkpoints.
3. **Use compatible multi-process opens for normal operation.** Readers pin one snapshot. Writers recheck the branch head inside the serialized redb write transaction. Reserve exclusive access for offline rewrites. A host must coordinate maintenance across clients.
4. **Persist canonical data and structural indexes.** Persist records, evidence, vectors supplied as properties, adjacency, history, branch heads and changed IDs. Initially rebuild derived retrieval indexes in memory per graph, revision, authorization scope and model configuration. On purge invalidate all caches, including those keyed by unchanged revision IDs. Introduce a persisted maintenance generation before publishing change cursors or reusable caches. Do not serve results from the wrong generation.
5. **Protect payloads and rewrite offline.** The spike uses [RustCrypto XChaCha20Poly1305](https://docs.rs/chacha20poly1305/0.10.1/chacha20poly1305/) with a host-supplied 32-byte key, fresh random nonce per record and associated data containing format domain, graph ID, record type, entity ID and revision. Use opaque IDs and branch names. Branch names, timestamps, IDs, table keys, file sizes and topology are visible. This is a feasibility demonstration for content protection only.

### Format boundary

Version 2 rejects format 1 rather than reinterpreting keys. No automatic migration is shipped. Recreate disposable fixtures from their source. If a format 1 graph must be retained, keep a closed copy with its matching reader. A future migration must replay deltas into a fresh file, preserve graph and revision IDs, rebuild derived tables and verify all heads and diffs before replacement. Never upgrade in place.

### Offline rewrite and privacy gates

Use `Store::rewrite_protected` only with synthetic, host-controlled files. Keep both keys available until the new generation is verified. Empty selection rotates the key. A selection removes every version of those nodes and every edge ID that ever touched them, even if subsequently reassigned. The choice is deliberately conservative. An approved scope preview is required before exposing this to users.

The host first prevents new opens, including alias paths, and drains handles. The rewrite obtains exclusive access, builds a fresh protected file in the same directory, copies surviving histories and indexes, checks the new header, syncs and replaces the path. On Windows the old handle must close before replacement. A temporary maintenance marker blocks cooperating clients around that window. Before publication the old graph is authoritative. Interrupted publication can leave a marker, in which case normal opens fail closed. Keep the path isolated until the host identifies the committed generation and reconciles the requested purge. Do not blindly clear a marker or discard a key.

Before real data, add protected metadata or an approved equivalent, a durable maintenance journal with automatic recovery and stale-temp cleanup, cache and reader invalidation, dependency preview, imported-source suppression, backup expiry, OS key custody, export policy and independent privacy review. A rewrite cannot erase unrelated free text, alternate hard links, existing backups or external copies. It makes no claim of physical media sanitization.

## Format 2 measurements

Windows x86-64, Intel family 6 model 198, Rust 1.101.0 GNU release, redb 5.0.1. Same local machine for both layouts. Single-run times vary with machine load. The independent suite is still pending.

| Workload | Format 1 | Format 2 |
| --- | ---: | ---: |
| 2,048 edits to one edge across 32 nested forks | 5.74 s | 4.00 s |
| File growth during these edits | 696,320 B | 1,945,600 B |
| Unchanged node p95, 100 reads | 532.7 µs | 3.7 µs |
| Current hub, 1,024 incoming edges | 688.6 ms | 4.18 ms |
| Old snapshot and 1,023 incoming edges | 3.48 ms | 3.50 ms |
| Closed file reopen, snapshot and first read | 14.18 ms | 7.93 ms |

The depth test moves one edge in and out of a hub after seeding 1,025 nodes. Reopen includes a cold application handle. The OS page cache was not flushed. The old layout can be measured by running the same depth example against commit 5e1fd39.

| Format 2 scale workload | p50 | p95 | p99 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| Node | 4.2 µs | 14.6 µs | 20.2 µs | 370.2 µs |
| Five incoming edges | 28.2 µs | 98.4 µs | 167.6 µs | 1.088 ms |
| Durable fork | 0.889 ms | 1.339 ms | 4.599 ms | 5.992 ms |

The 100k-node, 500k-edge seed took 4.68 s. File length was 285,216,768 bytes before and after 100 forks. Both warm p95 gates passed. These scale and depth numbers use plaintext files.

- **Recovery** — 100 forced stops per mode preserved all acknowledged writes. The in-flight commit survived fully 54 times in plaintext and 22 times with protected payloads. No partial batches were observed. These tests cover ordinary commits, not interrupted rewrites or power loss.
- **Sharing** — Competing writer processes and a pinned read-only inspector passed in both modes. Reopening retained a late ownership correction. A protected fork rewrite preserved unrelated history and rejected the old key.
- **Retrieval baseline** — A protected synthetic corpus of 4,096 documents, each with 40 templated lines and a 384-float vector, occupied 35,655,680 bytes. Reopening, tokenizing 688 distinct terms into postings and loading 1,572,864 floats took 0.43–0.59 s. This is a lower-complexity proxy. Do not set a startup budget until measuring Tantivy and USearch with representative permitted documents, realistic vocabulary and incremental updates.

### Reproduce

Run the following from the workspace root with a release toolchain. Repeat recovery and sharing with `TANTU_TEST_PROTECTED=1`. Set `TANTU_CRASH_CYCLES=100` for full recovery runs.

```sh
cargo run --release --locked --example depth
cargo run --release --locked --example scale
cargo run --release --locked --example rebuild
cargo test --release --locked --test recovery --test sharing --test protected -- --nocapture
```

### Delivery estimate

Allow 3–5 engineering weeks after independent contract validation for the synthetic Phase 1 slice. Start with change replay and a durable checkpoint, then implement conditional undo, CLI and offline inspection. Budget a separate 2–3 week investigation for maintenance recovery, generation invalidation and metadata protection before estimating a private pilot. These are planning assumptions for one engineer, not a release commitment.

## Original format 1 baseline (historical)

Run from the repository root with stable Rust, Cargo and a native linker.

```sh
cargo test --locked --workspace
cargo run --locked -p tantu-model --example ownership
```

The example uses two in-memory snapshots. At time 16 the recorded owner is East. At time 18 the host learns that West took over at time 15. Asking about time 16 again with the correction returns West. The earlier snapshot still returns East.

The graph-model crate defines values and time selection. The core-storage crate includes the first file-backed implementation. Its public API tests are builder-authored and still need independent validation.

## File-backed spike

The initial format 1 files were unencrypted and retain history. Format 1 is experimental. Use `Store::create` for a new path, `Store::open` to edit an existing graph and `Store::inspect` for a read-only snapshot. See [the copy and reopen test](../crates/core-storage/tests/persistence.rs) for a complete example.

Each fork writes a head pointer. A commit appends JSON entity deltas and incoming and outgoing adjacency deltas, recording the parent and advancing the head in one redb write transaction. Reads follow the selected parent chain. Tombstones hide older entries. Diff compares the IDs touched since divergence. Cost grows with history depth, particularly for unchanged records and high-degree neighborhoods. Compare checkpoints or shared roots before choosing the permanent layout.

### Reproduction

```sh
cargo run --locked --release -p tantu-storage --example scale
cargo test --locked --release --test recovery -- --nocapture
cargo test --locked --test sharing
```

Set environment variable `TANTU_CRASH_CYCLES` to 100 for the longer recovery run. The default runs three cycles. Ignored worker tests are launched by the parent tests. Each recovery cycle creates a fresh graph, waits for an acknowledged write, kills the child around its second commit and checks both records and adjacency after reopening. This exercises process failure, not power loss.

### Initial measurements

Windows x86-64, Intel family 6 model 198, Rust 1.101.0 GNU release build, redb 5.0.1. One synthetic seed commit with 100,000 nodes, 500,000 edges and five edges per target. Seed 42, 1,000 warm-up iterations, then 10,000 random reads from a pinned snapshot. Forks start from the same revision.

| Operation | p50 | p95 | p99 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| Node read | 3.2 µs | 5.2 µs | 9 µs | 94.6 µs |
| Five incoming edges | 22.3 µs | 39.5 µs | 79.5 µs | 783.7 µs |
| Durable fork, 100 trials | 1.685 ms | 2.283 ms | 2.811 ms | 3.744 ms |

File length remained 285,216,768 bytes across the forks. This measures file length, not internal allocation. All 100 forced stops preserved the acknowledged revision. The second commit was fully present 52 times and absent 48 times. The two-process race produced one winner and one stale-head rejection while a read-only snapshot stayed pinned.

See the format 2 measurements above for follow-up work.
