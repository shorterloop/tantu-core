# Embedded read performance

A fresh one-hop read at 10,000 commits took **12.9 µs** at the median on the measured Windows host, down from **982.2 µs** on `781e4b5`. These are warm reads on one open handle with an unchanged branch head. The first read after opening still walks history. A pinned view remains the way to keep several reads consistent.

## What changed

Each open store retains one immutable sequence of first-parent revision IDs. Every head read starts a new storage transaction and reads the branch head and maintenance generation from that transaction. A matching generation and revision allow the new view to share the sequence. No cached view, transaction, graph record or key is needed for this optimization.

A direct child can prepend its revision by copying the old sequence after checking its actual first parent. That copy still costs linear time. A different lineage, a skipped generation of commits or a new maintenance generation requires rebuilding the sequence. Switching between branches can evict it. Explicit revision and recorded-time lookups continue to walk history. There is no file format change.

The retained sequence uses eight bytes per revision plus allocation overhead, approximately 78 KiB for 10,001 IDs. Pinned views can keep older sequences and storage pages alive. Drop them when their consistent read is complete.

## Measurements

Windows x64, Rust 1.101.0, GNU release build, reader processes assigned to logical CPU 4. Each standalone program opens the same synthetic graphs. The low-level reader uses `core-storage`, `graph-model` and `query`. The public reader depends only on `tantu`. Both read all outgoing `uses` edges and validate the count. One program builds a pattern and collects endpoint and edge pairs. The other builds a query and collects edges. Setup measures acquiring a fresh head view and reading its revision. Pinned queries reuse a view. Fresh queries include setup.

All latencies are in microseconds. Each cell reports the median of five per-process p50 or p95 results, with ten warmups and 100 timed reads per case per process. Launch order alternates. Timers exclude validation and dropping the view. File bytes are median logical sizes while open.

| Case | File bytes | Public fresh p50 before → after | Public fresh p95 before → after | Public setup p50 before → after |
|---|---:|---:|---:|---:|
| 2 commits | 114,688 | 15.5 → 15.1 | 16.9 → 15.4 | 7.0 → 6.7 |
| 100 | 204,800 | 17.8 → 13.9 | 19.6 → 14.4 | 10.7 → 6.6 |
| 1,000 | 688,128 | 97.8 → 12.6 | 106.5 → 13.0 | 89.7 → 6.3 |
| 10,000 | 3,481,600 | 982.2 → 12.9 | 1,116.8 → 13.6 | 965.6 → 6.3 |
| Interleaved branches | 1,064,960 | 103.3 → 12.5 | 111.9 → 13.0 | 94.9 → 6.3 |
| 1,000 outgoing edges | 561,152 | 2,970.1 → 2,982.1 | 3,478.5 → 3,576.6 | 6.7 → 6.3 |

Linear files contain two nodes and one edge. Each additional commit updates the same node. The interleaved file has 1,000 commits on main and 999 edits on a sibling branch. Reads target main and check that its counter excludes sibling updates. The wide file contains one commit with 1,001 nodes and 1,000 edges. Decoding the edges and checking endpoints dominates that workload. For a small result set use a bounded query, which still scans adjacency IDs.

### Matched readers after the change

| Case | Engine pinned p50 / p95 | Public pinned p50 / p95 | Engine fresh p50 / p95 | Public fresh p50 / p95 |
|---|---:|---:|---:|---:|
| 2 | 5.5 / 5.7 | 7.2 / 7.5 | 13.2 / 13.7 | 15.1 / 15.4 |
| 100 | 6.8 / 7.3 | 6.0 / 6.3 | 14.6 / 15.3 | 13.9 / 14.4 |
| 1,000 | 5.3 / 5.5 | 5.3 / 5.7 | 12.7 / 13.3 | 12.6 / 13.0 |
| 10,000 | 5.5 / 5.6 | 5.4 / 5.6 | 12.9 / 13.4 | 12.9 / 13.6 |
| Interleaved | 5.4 / 5.9 | 5.4 / 5.5 | 13.1 / 13.6 | 12.5 / 13.0 |
| Wide | 2,981.3 / 3,712.7 | 2,929.3 / 3,316.0 | 2,959.6 / 3,380.4 | 2,982.1 / 3,576.6 |

The two-commit pinned p95 exceeded the 1.2× investigation threshold (7.5 vs 5.7 µs, 1.32×). The baseline had a similar gap (7.7 vs 5.7 µs). Repeating five runs in reverse case order gave 4.7 µs for both readers on this case, and the highest public-to-engine p95 ratio for pinned or fresh queries was 1.02×. The gap is sensitive to run order. Keep the small case visible in future runs and repeat on other platforms before making a general latency claim.

| Reader | Release bytes | Dependencies | Clean build seconds | Median observed peak working set |
|---|---:|---:|---:|---:|
| Engine | 4,529,429 | 40 | 19.12 | 8,126,464 bytes |
| Public | 4,916,356 | 42 | 15.61 | 8,171,520 bytes |

The public executable adds 8.5% and observed peak memory adds 0.6%, within the [PRD investigation thresholds](embedded-database-prd.md). Sizes include the application and runtime. Counts exclude the application and dev dependencies. Build time is one offline build per reader with a new target directory. Windows peak working set was sampled via psutil every 10 ms and may miss the last interval.

## Reproduce

From the repository root, fetch locked dependencies first. Use a new empty fixture directory. The generator creates disposable local graphs. It never needs a running service.

```sh
cargo fetch --locked
cargo build --locked --release -p tantu-storage --example read_fixtures
mkdir target/phase5-fixtures
cd target/phase5-fixtures
../release/examples/read_fixtures
cd ../..
python scripts/bench_reads.py
```

On Windows use `..\release\examples\read_fixtures.exe` and optionally install psutil and set `$env:TANTU_BENCH_CPU = "4"` if that processor is available. Set `TANTU_REVERSE_CASES=1` to run the cases in reverse order. To compare with the baseline, use these same benchmark scripts and synthetic files with the library sources and lockfile from `781e4b5`. The measurements describe a single machine, warm data and a read-only workload. Cold starts, concurrent throughput, large working sets and write latency need separate measurements.
