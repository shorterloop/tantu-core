# Contributing to Tantu

Start with the [five-minute demo](docs/quickstart.md). To [report a bug](https://github.com/shorterloop/tantu-core/issues), include your OS, CPU architecture, release tag or commit, commands, expected result and actual output. Reproduce with synthetic data. Keep credentials, private graph files and personal information out of public reports.

For a change to the file format, merge semantics or public API, describe the use case and compatibility implications in an issue first. For a small fix, fork the repository, create a topic branch and add a regression test or runnable example.

## Check a change

Install stable Rust, a C++ toolchain and Python 3.10 or later. Run these checks from the repository root.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/boundary.py
```

On Windows use `python` for `python3`. Stage new files and list their paths in `release-files.txt` after reviewing them. See [release checks](docs/release.md) for packaging rules.

Open a pull request describing the behavior change and the checks you ran. Include a small before-and-after example when changing CLI output. Keep application-specific integrations outside the engine.
