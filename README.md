<p align="center">
  <img src="docs/tantu.jpeg" width="480" alt="Tantu — Local versioned graph database">
</p>

# Tantu

Tantu is an embedded graph database for Rust. Store nodes, edges, and their history in one local file. Fork a branch, inspect the exact changes, and merge them without losing the previous state.

**Alpha** · [Apache License 2.0](LICENSE) · [Quickstart](docs/quickstart.md) · [Two-client demo](docs/handoff.txt) · [Issue tracker](https://github.com/shorterloop/tantu-core/issues)

## Try Graph Explorer

[Explore the sample in your browser](https://tantudb.dev/#explorer) or [download alpha.3](https://github.com/shorterloop/tantu-core/releases/tag/v0.1.0-alpha.3) to run it locally. The binaries are unsigned. [Verify the checksum](docs/quickstart.md), extract the ZIP and open a terminal in the extracted folder.

**Windows x64 (PowerShell)**

```powershell
.\tantu.exe explore
```

**macOS (Apple Silicon) or Linux x64 (glibc)**

```sh
chmod +x ./tantu
./tantu explore
```

Choose **Find path** and trace **Storefront** to **Card gateway**. Switch to **fraud-check** and compare with **main** to see how Payments adds risk screening. Press Ctrl+C in the terminal to stop Explorer.

Use `tantu explore my.graph` for a read-only view of your own unprotected file. From a source checkout, run `cargo run --locked --release -p tantu-cli -- explore` for the sample. [Explorer guide](crates/inspector/README.md)

[Roadmap and benchmark](docs/roadmap.md) · [Contributing](CONTRIBUTING.md)

**Python and Node.js** · [Build and try the native bindings](bindings/README.md). Both preview packages read and write the same graph files as Rust. They are available from source and as platform-specific CI artifacts.

## Start with the Rust library

Use stable Rust. The library runs in process without a server, MCP, or the CLI's C++ search engine. For the [crates.io release](https://crates.io/crates/tantu), run this in your application directory once version 0.1.0 is indexed.

```sh
cargo add tantu
```

To use a local checkout of `tantu-core` beside your app, add this dependency to your app's `Cargo.toml` instead.

```toml
[dependencies]
tantu = { path = "../tantu-core/crates/tantu" }
```

Put this in `src/main.rs` and run `cargo run`. Each run adds two nodes and one directed edge in a single revision.

```rust
use tantu::{Graph, Result};

fn main() -> Result<()> {
    let db = Graph::open_or_create("contacts.graph")?;
    let (person, company) = db.write(|tx| {
        let p = tx.node("Person", [("name", "Mira")])?;
        let c = tx.node("Company", [("name", "Cedar")])?;
        tx.connect(p, "WORKS_AT", c)?;
        Ok((p, c))
    })?;
    assert_eq!(db.neighbors(person, "WORKS_AT")?, vec![company]);
    Ok(())
}
```

Keep the returned IDs to look up records with `get_node` or `get_edge`. Names can repeat. `neighbors` returns distinct destinations of outgoing edges of the given type.

Single edits like `db.set(person, "active", true)?` commit automatically on `main`. Use `remove` to drop a property and `delete` to remove a record from the current graph. Earlier revisions retain their history. Inside `write`, you can read staged edits. A failed operation or a concurrent change to the branch head aborts the batch. Tantu never reruns the closure.

### Which services depend on a library?

Suppose the web service calls the API, and the API uses a library that needs an upgrade. Follow incoming `DEPENDS_ON` edges to find both services. Replace `src/main.rs` with this example and run `cargo run` again.

```rust
use tantu::{Direction, Graph, Properties, Result};

fn main() -> Result<()> {
    let db = Graph::open_or_create("deps.graph")?;
    let lib = db.node("Library", Properties::new())?;
    let api = db.node("Service", [("active", true)])?;
    let web = db.node("Service", [("active", true)])?;
    for (from, to) in [(api, lib), (web, api)] {
        let edge = db.connect(from, "DEPENDS_ON", to)?;
        db.set(edge, "scope", "runtime")?;
    }

    let dependents = db.query(lib, "DEPENDS_ON")
        .direction(Direction::Incoming)
        .edge_property("scope", "runtime")
        .node_property("active", true);
    assert_eq!(dependents.neighbors(10)?.items, [api]);
    let paths = dependents.traverse(2, 100)?;
    assert_eq!(paths.items[1].nodes, [lib, api, web]);
    assert!(!paths.truncated);
    Ok(())
}
```

- Queries default to outgoing edges. Choose `Direction::Both` to follow either direction. Each call reads a single snapshot of the latest commit on `main`.
- `edges(limit)` keeps parallel edges and their original direction. `neighbors(limit)` returns each endpoint once, in order of first matching edge ID. Both count a self-loop once.
- `traverse(hops, limit)` returns one shortest path per destination, excluding the starting node. Breadth-first traversal breaks ties by edge ID at each step. Each edge and reached node must pass all its filters, so an inactive API also cuts off the route to the web service.
- `truncated` means at least one more match exists within the requested radius. A zero limit checks for a match without returning items. Limits cap returned items. Each expanded node still requires scanning its adjacency history and collecting live edge IDs.

### Who owned this task before reassignment?

Pin a view when several reads must agree. Here the old view keeps showing Mira while fresh reads see Jo. Save the revision and task ID to recover the earlier assignment after reopening the file.

```rust
use tantu::{Graph, Result, Value};

fn main() -> Result<()> {
    let db = Graph::open_or_create("tasks.graph")?;
    let task = db.node("Task", [("owner", "Mira")])?;
    let before = db.view()?;
    let saved = before.revision();
    db.set(task, "owner", "Jo")?;
    assert_eq!(before.get_node(task)?.unwrap().facts.properties["owner"], Value::from("Mira"));
    let diff = db.diff(saved, db.revision()?)?;
    assert_eq!(diff.nodes.len(), 1);
    drop(before);
    drop(db);

    let db = Graph::open("tasks.graph")?;
    let old = db.at(saved)?.get_node(task)?.unwrap();
    assert_eq!(old.facts.properties["owner"], Value::from("Mira"));
    assert_eq!(db.get_node(task)?.unwrap().facts.properties["owner"], Value::from("Jo"));
    Ok(())
}
```

`view.history()` lists revisions from initial creation to the pinned head, following the first parent at merges. The first view walks this history. Subsequent reads on the same handle can reuse the revision IDs after checking the latest head. Pin one view for a consistent screen or report, then drop it to release the pages it retains. See the [read benchmarks](docs/read-performance.md) for costs and limitations.

### When was a relationship recorded and when did it apply?

`recorded_at` selects the last commit on the main branch recorded at or before a timestamp. Ties follow commit order. Use a revision for an exact match. Within a snapshot, `effective_at` checks the validity of the start node, edges and reached nodes. Times are UTC Unix microseconds, with an inclusive start and exclusive end.

```rust
use tantu::{Graph, Instant, Properties, Result, Validity};

fn main() -> Result<()> {
    let db = Graph::open_or_create("contracts.graph")?;
    let client = db.node("Client", Properties::new())?;
    let vendor = db.node("Vendor", Properties::new())?;
    let contract = db.connect(client, "HIRED", vendor)?;
    let end = Instant(1_735_689_600_000_000); // 2025-01-01 UTC
    db.set_validity(contract, Validity::new(None, Some(end)).unwrap())?;

    let recorded = db.view()?.recorded_time()?;
    let snapshot = db.recorded_at(recorded)?;
    let earlier = snapshot.query(client, "HIRED").effective_at(Instant(end.0 - 1));
    assert_eq!(earlier.neighbors(10)?.items, [vendor]);
    let expired = snapshot.query(client, "HIRED").effective_at(end);
    assert!(expired.edges(10)?.items.is_empty());
    Ok(())
}
```

### Review a branch and reverse a merge

Run this example with a fresh `review.graph`. A fork starts at an existing revision. Writes to the fork stay isolated until you apply the merge. Branches share the same file and access permissions.

```rust
use tantu::{AsOf, Graph, Result};

fn main() -> Result<()> {
    let db = Graph::create("review.graph")?;
    let task = db.node("Task", [("owner", "Mira")])?;
    let base = db.revision()?;
    db.fork("handoff", base)?;
    db.write_on("handoff", |tx| tx.set(task, "owner", "Jo"))?;
    let draft = db.snapshot("handoff", AsOf::Head)?;
    let review = db.preview_merge("handoff", "main")?;
    assert_eq!(review.changes(), &db.diff(base, draft.revision())?);
    assert!(review.conflicts().is_empty());
    let merged = review.apply()?;

    let undo = db.preview_revert("main", merged)?;
    assert!(undo.conflicts().is_empty());
    let corrected = undo.apply()?;
    assert_eq!(db.at(corrected)?.get_node(task)?, db.at(base)?.get_node(task)?);
    assert_ne!(db.at(merged)?.get_node(task)?, db.get_node(task)?);
    Ok(())
}
```

Drop a preview to reject it. Applying checks the reviewed heads again. If either branch moved, inspect a fresh preview. Resolve conflicting edits explicitly before retrying. Reverting appends a revision that preserves later unrelated edits. The original data remains in history.

## Try a merge from source

You need stable Rust with Cargo and a C++ compiler for USearch. On Windows, install the Visual Studio **Desktop development with C++** workload. Run the commands from the repository root with a fresh `build.graph` path. On Windows, use `.\target\release\tantu.exe` for the executable.

```sh
cargo build --locked --release -p tantu-cli
./target/release/tantu demo build.graph
./target/release/tantu merge build.graph handoff main
```

The demo creates a `Build` node connected to a `Module` by a `checks` edge. The merge command prints a JSON preview and leaves both branches unchanged.

| Branch | Revision | Build status |
| --- | ---: | --- |
| `main` | 1 | Build pending |
| `handoff` | 2 | Build passed |

Inspect `changes.nodes` and `conflicts`. If the preview shows `source: 2` and `target: 1` with no conflicts, apply it and search both revisions.

```sh
./target/release/tantu merge build.graph handoff main --apply 2 1
./target/release/tantu search build.graph main passed
./target/release/tantu search build.graph main pending 1
```

The merge returns revision `3`. Both searches find node `1`. The first cites the updated build log. The second reads the original evidence at revision `1`. If either branch moves after review, Tantu rejects the merge. Run the preview again before retrying.

To browse the graph, run `./target/release/tantu inspect build.graph` and open the local URL it prints. Stop the inspector with Ctrl+C.

## Low-level Rust API for branches and history

After creating `build.graph` above, run `cargo run --locked --release -p tantu-storage --example review` once from the repository root. The [ten-line example](crates/core-storage/examples/review.rs) forks a branch called `review` from the current revision of `main` and verifies its starting point.

The low-level packages are now named `tantu-storage`, `tantu-model`, `tantu-query` and `tantu-versioning`. Keep your existing Rust imports by using aliases. For example, an application next to a checkout named `tantu-core` can use these path dependencies.

```toml
[dependencies]
core-storage = { package = "tantu-storage", path = "../tantu-core/crates/core-storage" }
graph-model = { package = "tantu-model", path = "../tantu-core/crates/graph-model" }
```

A snapshot pins a revision. Pass that revision to `begin` so a concurrent write to the same branch cannot silently overwrite your changes.

```rust
use core_storage::{AsOf, GraphStore, Mutation, Result, Snapshot, Store, Transaction};
use graph_model::{Facts, Node, NodeId};

fn main() -> Result<()> {
    let db = Store::create("modules.graph")?;
    let before = db.snapshot("main", AsOf::Head)?;
    let id = NodeId(42);

    let mut tx = db.begin("main", before.revision())?;
    tx.stage(Mutation::PutNode(Node {
        id,
        labels: ["Module".to_owned()].into(),
        facts: Facts::default(),
    }))?;
    let revision = tx.commit()?;

    let after = db.snapshot("main", AsOf::Revision(revision))?;
    assert!(before.node(id)?.is_none());
    assert!(after.node(id)?.is_some());
    Ok(())
}
```

`Store::create` refuses to overwrite a file. Use `Store::open` to reopen an existing graph. See the [storage contract](docs/acceptance-contract.md) for record types and transaction rules.

## Choose a workflow

| Task | Where to start |
| --- | --- |
| Import records without duplicating changes on retry | [Batch imports, source versions, and cursors](docs/imports.md) |
| Search text and vectors together | [BM25, host-supplied embeddings, and graph paths](docs/retrieval.md) |
| Resume a consumer after a restart | [Change feeds and checkpoints](docs/change-feed.md) |
| Give an agent a branch and review its changes | [Context Git over MCP](docs/quickstart.md#2-try-context-git) |

The two-client demo runs offline with Python 3.10+ and the compiled CLI. It starts a writer and a reader, tests stale approvals, and repeats the handoff from a copy of the closed graph.

```sh
python3 examples/context_git.py ./target/release/tantu
python3 examples/review.py ./target/release/tantu
python3 examples/lookup.py ./target/release/tantu
```

Run these scripts from the checkout. The review example compares build evidence before and after a merge. The lookup example imports the same deck twice, checks that the revision stays at 1 and locates the matching slide.

## Operating limits

- **Use synthetic data during the alpha.** Record encryption leaves graph structure and some metadata visible. Review [protected storage and recovery](docs/protected-retrieval.md) before using private data.
- **Branches share a trust boundary.** Use separate files and OS permissions for separate users. Direct file access bypasses MCP restrictions.
- **Search indexes live in memory.** Reuse an index for queries against the same snapshot. Build a new one to read a later revision. Your application supplies embeddings.

## Development

The [embedding audit](docs/embedding-audit.md) measures the original low-level address book. See the [embedded database PRD](docs/embedded-database-prd.md) for the plan and the [Rust example](#start-with-the-rust-library) for the current API.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

See [release checks](docs/release.md) for the file inventory, native packages, and dependency notices.

## License

Tantu is licensed under the [Apache License, Version 2.0](LICENSE). Bundled third-party components retain their own licenses.
