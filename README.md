# Tantu

Tantu is an embedded Rust graph engine for applications that need to track relationships, inspect earlier revisions and review changes before merging them. Each graph lives in one file.

Start with the [five-minute quickstart](docs/quickstart.md) or [read the two-client handoff](docs/handoff.txt).

```sh
cargo build --locked --release -p graphdb
./target/release/graphdb demo build.graph
./target/release/graphdb diff build.graph main handoff
python3 examples/context_git.py ./target/release/graphdb
```

## What belongs here

| Layer | Crates |
| --- | --- |
| Records, evidence, transactions and snapshots | graph-model, core-storage |
| Branch review, merge and undo | versioning |
| Paths, keyword and vector retrieval | query, search |
| Local development tools | inspector, mcp, graphdb |

Hosts own their domain schema, identity matching, authorization, policies, prompts and integrations. Keep those in a separate application. The engine does not scan folders or call models.

See [imports](docs/imports.md), [change feeds](docs/change-feed.md), [retrieval](docs/retrieval.md) and [the storage contract](docs/acceptance-contract.md). This alpha uses synthetic data. Review [protection limits](docs/protected-retrieval.md) and [release checks](docs/release.md) before distribution.

Licensed under [Apache-2.0](LICENSE).
