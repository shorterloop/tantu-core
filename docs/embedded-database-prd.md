# Tantu as an embedded graph database

**Proposed product requirements · Rust first · Decision requested on the public API and release gates**

A developer building an address book should be able to store a person, connect them to a company and follow that relationship in the same process. Six months later, the same application should be able to answer where that person worked at an earlier revision. Its author should never have had to configure a server, learn MCP or design an audit log.

The [developer experience audit](embedding-audit.md) confirms the engine already supports this workflow. The next release should make it easy to discover, install and use. The SQLite analogy describes the installation and embedding experience. It makes no claim of SQL compatibility, comparable performance or equivalent maturity.

## Product boundaries

| User | First useful outcome | What stays optional |
| --- | --- | --- |
| Desktop developer | Store contacts and organizations locally, reopen the file, follow employment links. | Inspector, sync and external processes |
| Developer tool author | Find dependents of a module and compare two revisions. | Language parsers, file watchers and code indexing |
| Application developer | Assign a task, reassign it atomically, read the previous assignment. | Branches, merge review and an application-specific schema |
| Agent developer | Save routine facts directly and isolate selected proposals on a branch. | MCP, inference, embeddings, review rules and extraction |

**Primary user** — A Rust developer building a local application. First release targets Windows, macOS and Linux. A developer can integrate one library, use a local file and choose how much history tooling to expose. The library never starts a listener, spawns an adapter, contacts a model or requires an account.

**Outside this release** — A general-purpose query language, distributed replication, a hosted service, automatic entity extraction, a graphical editor, mobile support, and Python or JavaScript bindings. Explorer, the CLI and adapters are consumers. They must not become prerequisites. Plan bindings after the Rust error and ownership contracts settle.

## First five minutes

The following is a **proposed API**, not an installation instruction for today's alpha. The target is one Cargo dependency, one public namespace and a complete example in at most 15 nonblank formatted lines. A new user should be able to reach the assertion without encountering a branch name, revision number, MCP configuration or manual ID allocation.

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

This example inserts two new records each time. Use a fresh file for the tutorial. A label or display name never implies identity. Follow the first example with a second program that looks up a saved ID, updates one property, closes the file, reopens it and reads the old value at a saved revision. A separate tutorial introduces branches and reviewed merges.

## Required behavior

| ID | Contract | Acceptance check |
| --- | --- | --- |
| E1 | Install one Rust library. Expose identifiers, values, errors and graph operations through `tantu`. | A clean Cargo app with only this direct dependency builds and runs offline after dependencies are fetched. No CLI binary, C++ search toolchain, network service or model is required. |
| E2 | Provide distinct create, open and open-or-create operations. The latter creates only on a confirmed missing path. | Reopening preserves graph identity. Two simultaneous first opens cannot truncate a file. Existing non-graph, unsupported, inaccessible or locked files produce actionable failures and remain untouched. |
| E3 | Generate opaque, typed node and edge IDs. Keep explicit IDs available for advanced imports. | Equal names create distinct nodes. IDs survive restart. A generated collision never overwrites an existing or historical entity, including one on another branch. |
| E4 | Create, retrieve, patch and delete nodes and directed typed edges. Support the existing text, integer, boolean, timestamp and byte values. | Changing a single property preserves all unrelated properties, labels, validity and evidence. Removing a property differs from setting an empty value. Reads distinguish absence from storage failure. |
| E5 | Default to main. A single mutation commits automatically. A write closure commits all its changes as one revision or none. | Three standalone mutations yield three revisions. The example creates one revision. A failed operation, dropped write or stale head leaves no partial graph. Never retry a caller's closure implicitly. |
| E6 | Provide direct incoming and outgoing neighbor lookup by edge type, property equality filters, and bounded multi-hop traversal. | Directed results are deterministic. Two parallel edges remain inspectable as two edges. A distinct-neighbor helper returns the endpoint once. Cycles terminate and a self-loop cannot multiply results. Expose limits and truncation explicitly. |
| E7 | Maintain history by default. Provide latest reads, reusable pinned views, recorded-time and revision snapshots, and diffs. | A pinned view stays stable after a new commit. A fresh read observes it. Earlier revisions remain readable after restart. A recorded-time question and an effective-date filter have separate examples. |
| E8 | Offer branch, merge and revert through an advanced API. Reuse existing validation and conflict detection. | A rejected or stale merge has no effect. Reversing an isolated update creates a new revision. Both the original and the mistake remain inspectable. A conflicting later edit requires explicit resolution. |
| E9 | Preserve file protections and expose typed errors implementing Rust's standard error traits. | Missing keys, invalid files, stale writes, duplicate branches, dangling edges and missing revisions are distinguishable without parsing strings. Errors omit keys and record contents. |
| E10 | Preserve the existing low-level API for current consumers during migration. | Existing engine tests, CLI and MCP fixtures continue to pass. Old-format fixtures either open correctly or return an explicit compatibility error without modification. |

### Semantics that must stay explicit

- **Write visibility.** Reads through a write transaction see its staged changes. Other handles see them only after commit. An operation that fails validation invalidates the batch. Reject deleting a connected node unless the same batch removes or redirects all incident edges. No implicit cascade.
- **Concurrency.** Check the target head at commit. A reviewed merge also checks its source. Expose expected and actual revisions with a stale-write error. The caller chooses whether to reload and retry. A fresh read never uses a stale cache.
- **History and privacy.** A logical delete or revert retains history. Permanent removal requires the separate maintenance workflow with its documented scope. Branches share a trust boundary. Keep the synthetic-data warning until the existing privacy and stability gates close. Document safe closed-file copies and recovery before recommending production use.
- **Cost.** Teach a pinned view for repeated reads on a screen. Expose a bounded alternative to collecting all neighbors. Document scans, temporary indexes, file growth and maintenance costs. Do not promise constant-time snapshot creation.
- **Agent integration.** The host chooses direct commits, selective review or full review. The database supplies transactions and history. The host supplies facts, evidence, approval policy and access control. A direct Rust call and an approved adapter operation must observe the same committed data.

## Packaging and implementation order

1. **Resolve package identity.** Alpha.2 uses the Cargo package name `tantu` for the CLI. Move that package to `tantu-cli` and explicitly keep its binary target named `tantu`. Update package selectors in builds, CI and documentation together. Preserve `./tantu`, `.\tantu.exe` and the executable-based integration tests. Coordinate with the launch PR if it is still open.
2. **Build a thin library over the engine.** Add a library target with the intended package name `tantu`. Re-export stable types. Delegate writes, snapshots, traversal and version operations to the existing model, storage, query and versioning crates. Keep one file format and one validation path. Prototype ID allocation and read-your-writes before freezing the surface. Explicitly test collision handling with concurrent writers and forks.
3. **Prove isolation.** Keep CLI, inspector, MCP, search and connectors out of the default dependency graph. Run the library consumer in its own Cargo project to avoid workspace feature unification. Audit normal and build dependencies for both default and minimal builds. Split keyword and vector integrations only if each can be selected independently. Preserve existing record protection support.
4. **Prepare distribution.** Verify registry names and ownership before promising `cargo add tantu`. Current internal crates inherit disabled publication and use path-only dependencies. Choose available project-prefixed package names for required internal crates, preserve source-level aliases where useful, and add version constraints. Package model first, then storage, query and versioning, then the facade. Verify each dependency against a registry or staged equivalent. Leave unrelated adapters unpublished. Require explicit release authorization before registry publication.
5. **Ship a library-first path.** Put the address book first in the README and Rust docs, then a dependency explorer and a task reassignment example. Include an upgrade note, tested API examples and a compatibility matrix. Keep the CLI and MCP setup instructions separate. Explorer can follow once the same operations work without it.

## Release scorecard

These are proposed gates for a developer preview. Set platform baselines with the same compiler, build profile and fixture before judging regressions.

| Gate | Evidence required |
| --- | --- |
| First use | At least four of five Rust developers unfamiliar with Tantu run the address-book example within five minutes on a prepared Rust machine. Record build time separately, assistance and failed steps. |
| Dependency boundary | CI builds a clean external consumer on all three platforms. Fail if its default tree includes MCP, inspector, CLI, Tantivy, USearch or the C++ bridge. Run an offline smoke test after fetch. |
| Footprint | Measure matched low-level and public-API consumers. Investigate and require a documented decision for more than 10% added release bytes or 20% added median peak working set. Report build time, dependency count and graph bytes separately. |
| Read cost | Compare pinned and fresh reads at 2, 100, 1,000 and 10,000 commits. Use at least five runs per target with the same fixtures. Investigate a facade p95 above 1.2 times its equivalent low-level call. Report high-degree and interleaved-branch results separately. |
| Correctness | Exercise E1–E10, interrupted writes, stale approvals, parallel edges, reopen and existing protected-file recovery checks. Include a compiled and executed version of every published Rust example. |
| Release readiness | Demonstrate a clean install from packaged artifacts without the source checkout. Record supported Rust versions, targets, format policy, known limitations and migration instructions. Independent black-box validation remains a separate gate. |

## Decisions before implementation

- **ID allocation.** Compare a transactionally reserved graph-wide sequence and generated opaque IDs with collision checks. Require evidence for cross-branch safety, rollback and import behavior.
- **Long histories.** Profile ancestry setup separately from lookup. Evaluate shared ancestry or checkpoints only if the measured cost warrants it. Preserve pinned reads and maintenance invalidation.
- **Distribution.** Confirm the desired package names are usable and owned by the project. If unavailable, decide on a public name before changing install instructions.

The first implementation milestone ends when the address book works as a standalone application against a local facade and the existing [storage contract](acceptance-contract.md) still passes its current checks. No website relaunch, registry publication or change to the database format is implied by approval of this PRD.
