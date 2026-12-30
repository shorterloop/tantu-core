# Embedding Tantu in a Rust application

**Decision for the [product requirements](embedded-database-prd.md)** — Keep the storage engine. Build one public Rust library over it. Put the everyday operations in that library and keep applications, protocols and native search dependencies outside the default build.

## What a developer can do today

A Rust program can create, reopen, query and update a local graph with no server, CLI, MCP client, model or account. The [standalone address book](../scripts/measure_embed.rs) does so using synthetic data. It adds Mira and Cedar, connects them with a WORKS_AT edge, closes and reopens the file, follows the edge, renames Mira and checks both versions. It then measures repeated reads.

The audit uses main commit `e17593b`. The storage, model, query and versioning implementations are unchanged in alpha.2 (`c3c6154`). That release adds a Rust example and renames the command package and executable from `graphdb` to `tantu`. The alpha.2 CLI is still a binary. A Rust dependency named `tantu` needs a library target. The workspace currently sets `publish = false` and uses local paths between packages.

| Developer task | Working route | Friction a public API can remove |
| --- | --- | --- |
| Start a project | Point Cargo at a checkout. Use `core-storage` and `graph-model` for writes, plus `query` for typed patterns. | Three path dependencies and several traits before the first traversal. |
| Open an address book | [Store::create and Store::open](../crates/core-storage/src/store.rs) have separate semantics. | A first-run application has to handle creation races and error classification. |
| Save two records and one relationship | Construct typed IDs, labels, properties and facts. Resolve a branch head, begin, stage and commit. | The fixture takes 27 nonblank lines through its first commit, counting the function header and necessary imports. Other implementations may need fewer lines. |
| Read or change one property | Get a pinned snapshot, load a node and put the modified record in a transaction. | A partial reconstruction can discard existing evidence, labels or validity. |
| Follow a relationship | [Pattern](../crates/query/src/lib.rs) supports direction, kind, property filters, effective time, shortest path and bounded traversal. | Even a one-hop filter needs a view and pattern. A returned vector can grow with degree. |
| Compare versions | [GraphStore](../crates/core-storage/src/lib.rs) supports revision and recorded-time snapshots, forks and diffs. [Versioning](../crates/versioning/src/lib.rs) plans merges and reverts. | Ordinary reads should default to main. Advanced workflows should keep access to pinned snapshots and explicit conflicts. |
| Use an assistant | The [MCP adapter](../crates/mcp/Cargo.toml) depends on storage. The reverse dependency does not exist. | Lead library documentation with a Rust application. Offer the adapter to developers who need a protocol. |

## Dependency footprint

Counts below include each selected root and its transitive normal and build dependencies, deduplicated by package name and version. They exclude dev dependencies. These are resolved packages on Windows GNU, not runtime processes or linked code size.

| Root | Packages | Interpretation |
| --- | ---: | --- |
| core-storage | 39 | Includes graph-model, redb, serialization, temporary files and record protection dependencies. |
| query | 40 | Adds traversal over storage. |
| versioning | 40 | Adds change planning over storage. |
| mcp | 41 | Pulls in versioning. Optional for an embedded program. |
| inspector | 77 | Separate visualization layer. |
| search | 148 | Includes Tantivy, USearch and the C++ bridge. |
| CLI | 181 | Aggregates search, inspector, MCP and versioning. |

The full CLI's C++ build requirement comes through [search](../crates/search/Cargo.toml). The tested standalone app had no C++ search packages. It still needs a Rust toolchain and platform linker. Splitting MCP out of storage would accomplish nothing because it is already separate. The default-build test should instead catch new dependencies leaking in through the public crate. Keep record protection available while measuring its cost. Removing it by default could make existing files unreadable to callers.

## Measured baseline

Windows 11 x64, Intel Core Ultra 7 265KF, Rust 1.101.0, `x86_64-pc-windows-gnu`, release profile, cached dependency sources and a new target directory. The consumer built in **11.53 seconds**. Its executable was **4,780,933 bytes (4.56 MiB)** with 40 packages excluding the application. This is the size of one complete executable, including runtime and measurement code. It does not isolate the library's contribution. Across three runs the highest observed process peak working set was **9,252,864 bytes (8.82 MiB)**. The Windows counter was sampled every 10 ms using psutil 7.2.2. It includes the host and may miss the last interval.

Each run starts with a new file, two nodes and one edge. The first commit creates the graph contents, the second renames the person. Subsequent commits update one integer on the same node. Each query follows one outgoing WORKS_AT edge. The pinned case reuses a view. The fresh case opens a head snapshot on each iteration. Timing stops after retrieving the result and before validation and destruction. Each cell reports the median of three per-run percentiles with 10 warmups and 100 timed reads per case per run. File sizes are logical bytes measured with the store open.

| Commits | Pinned p50 / p95 (µs) | Fresh p50 / p95 (µs) | File bytes |
| ---: | ---: | ---: | ---: |
| 2 | 9.7 / 10.3 | 17.6 / 23.1 | 143,360 |
| 100 | 12.7 / 16.7 | 25.1 / 32.4 | 282,624 |
| 1,000 | 9.7 / 10.4 | 112.4 / 141.2 | 630,784 |

A second clean build took 18.71 seconds and produced the same executable size. In three more fresh graphs, the median of the per-run p50s at 1,000 commits was 10.3 µs pinned and 123.7 µs fresh. This variation is why the release scorecard compares equivalent workloads on the same host.

**Design consequence.** At 1,000 commits a fresh read took about 11.6 times as long as a pinned read at the median. [View::resolve](../crates/core-storage/src/store.rs) walks the parent chain. Expose a reusable read view for a screen or request. Never silently reuse an old view when a caller asks for current data. Profile long histories before choosing a storage optimization.

This workload measures history depth on a tiny graph. It cannot establish throughput on large graphs, performance on other platforms, concurrency limits, crash durability or parity with another database. The repeated reads are warm. A CLI process benchmark measures different work.

## Reproduce

From the repository root with stable Rust, a linker and Python 3.10+ installed, run the following. On Windows select the GNU toolchain and use `python` for the closest match. The optional Python package psutil adds Windows memory reporting.

```sh
cargo fetch --locked
python3 scripts/measure_embed.py
cargo tree --locked --offline -p tantu-storage -e normal,build --prefix none
```

[The runner](../scripts/measure_embed.py) creates a disposable external Cargo project, seeds its lockfile from the workspace, resolves the consumer offline and runs it against three fresh files. It prints the actual resolved packages. For the other rows substitute the root package name in the tree command. Count distinct name/version pairs after removing repeat markers. Use `graphdb` for the audited main CLI and `tantu` for alpha.2.

For the next baseline, compare a minimal empty host to an equivalent facade consumer on the same target and profile. Extend the existing [depth and hub workload](../crates/core-storage/examples/depth.rs) with matched facade calls, interleaved branches, 10,000 revisions, concurrent readers and bulk writes. Measure build time, final bytes, peak working set, latency percentiles and disk growth separately.
