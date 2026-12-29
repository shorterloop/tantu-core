# Alpha roadmap

The alpha supports local graphs, branching, reviewed merges, historical search and a two-client MCP example. Use synthetic data while evaluating it.

## What we want to learn next

1. **Installation.** Can a developer unpack a native build, run the demo and see the first diff without a Rust toolchain? Report platform and runtime issues.
2. **Merge review.** Try a stale approval in the [two-client walkthrough](quickstart.md). What information would help you decide whether to accept a change?
3. **Performance.** Start with the small CLI baseline below. Larger workloads should vary graph size, branch depth and change count, and measure embedded reads separately from process startup.
4. **Rust distribution.** Choose stable package names and a public API, then test installing the dependency graph in an empty Cargo project before publishing crates.

These are proposed priorities. [Describe your workload or suggest a change](https://github.com/shorterloop/tantu-core/issues).

## CLI baseline

From a source checkout, run `python3 scripts/bench_cli.py ./target/release/graphdb` or pass the path to the unpacked executable. On Windows use `python` and the path to `graphdb.exe`.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Preview a merge | 15.66 ms | 17.00 ms |
| Search revision 1 for pending | 20.93 ms | 22.37 ms |

One run of the v0.1.0-alpha.1 Windows x64 release on Windows 11, Intel Core Ultra 7 265KF, Python 3.14.7. Each operation used five warmups and 50 measured subprocesses on the same two-node demo file. The 95th percentile is sample 48 in ascending order. Timing includes process startup, file access and capturing stdout. Validation and fixture creation are outside the timed interval. These numbers describe command latency on one machine. They do not predict large graph throughput or embedded API latency.
