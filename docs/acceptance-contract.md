# Tantu Phase 0 public acceptance contract

This document is self-contained for an independent test author. Use only this contract and synthetic fixtures to design a black-box suite. Compile as Rust 2024 integration tests in the core-storage package. Import `core_storage::*` and `graph_model::*`. Use `tempfile` for fresh paths. A separate runner can compile against the workspace. Keep the tests independent of internal tables, serialization, benchmark scripts and builder tests.

## Values

- GraphId, NodeId, EdgeId and RevisionId are distinct public tuple structs wrapping u128, with Copy, Eq and Ord. Treat generated identifiers as opaque. The caller supplies node and edge IDs.
- Instant(i64) is UTC Unix microseconds. Validity::new(Option<Instant>, Option<Instant>) returns Option<Validity>. Bounds are inclusive start and exclusive end. Either may be open. Empty and reversed intervals are invalid. Default covers all time. Methods bounds() and contains(Instant) return the bounds pair and bool.
- Value variants are Text(String), Integer(i64), Boolean(bool), Timestamp(Instant) and Bytes(Vec<u8>). Records below support Clone, Debug and structural equality. All fields are public.

```rust
Evidence { source: String, version: String, locator: BTreeMap<String, Value>, observed_at: Option<Instant> }
Facts { properties: BTreeMap<String, Value>, validity: Validity, evidence: Vec<Evidence> } // Default
Node { id: NodeId, labels: BTreeSet<String>, facts: Facts }
Edge { id: EdgeId, from: NodeId, to: NodeId, kind: String, facts: Facts }
Branch { name: String, head: RevisionId }
Change<T> { before: Option<T>, after: Option<T> }
Diff { nodes: Vec<Change<Node>>, edges: Vec<Change<Edge>> }
```

## Public operations

Signatures below use shorthand. All fallible operations return core_storage::Result<T>. Read and Write denote the associated types of GraphStore, not named imports. Use type inference. Path accepts impl AsRef<Path>.

```rust
Store::create(path) -> Result<Store>
Store::open(path) -> Result<Store>
Store::inspect(path, branch: &str) -> Result<impl Snapshot>
// Corresponding create_with_key, open_with_key and inspect_with_key
// take an additional final argument Option<&[u8;32]>.
Store::rewrite_protected(path, old: &[u8;32], new: &[u8;32], forget: &BTreeSet<NodeId>)
    -> Result<BTreeSet<EdgeId>>

GraphStore::graph_id(&self) -> GraphId
GraphStore::fork(&self, name: &str, from: RevisionId) -> Result<Branch>
GraphStore::snapshot(&self, branch: &str, at: AsOf) -> Result<Read>
GraphStore::begin(&self, branch: &str, expected: RevisionId) -> Result<Write>
GraphStore::diff(&self, before: RevisionId, after: RevisionId) -> Result<Diff>

Snapshot::revision(&self) -> RevisionId
Snapshot::node(&self, id: NodeId) -> Result<Option<Node>>
Snapshot::edge(&self, id: EdgeId) -> Result<Option<Edge>>
Snapshot::incoming(&self, target: NodeId) -> Result<Vec<Edge>>

Transaction::stage(&mut self, change: Mutation) -> Result<()>
Transaction::commit(self) -> Result<RevisionId>
Transaction::abort(self)
```

- AsOf variants are Head, Revision(RevisionId) and Recorded(Instant). Mutation variants are PutNode(Node), PutEdge(Edge), DeleteNode(NodeId) and DeleteEdge(EdgeId).
- Error variants are BranchExists, UnknownBranch, UnknownRevision, DanglingEdge(EdgeId), StaleHead { expected: RevisionId, actual: RevisionId } and Storage(String). Do not assert on message text.

## Invariants

1. Creation never replaces an existing path. A fresh graph has empty main. A closed file copied alone preserves graph identity, heads, revisions, fields and paths. Unknown formats must be rejected.
2. A fork points at the requested committed revision. Duplicate names fail. Later edits remain isolated. Revision selection requires ancestry. Recorded selects the newest eligible first-parent commit at or before the timestamp. Pinned readers never move. Effective time is independent of recorded time.
3. Within a batch the final edit per entity wins. Validate endpoints at commit. Parallel directed edges and self-loops are valid. A deleted node cannot leave a dangling edge. An aborted, dropped, stale or invalid batch publishes nothing.
4. Incoming returns live edges in ID order across all effective intervals. `incoming_at(&edges, target, kind, instant)` filters direction, kind and validity, returning ordered references. A two-way diff contains only net changes sorted by ID in each list. Absence is None.
5. Two valid competing writes from one head yield one success and one stale-head error. Test independent processes and a pinned read-only inspector. Test both protection modes. After a process kill, acknowledged revisions must remain reachable. An unacknowledged batch must appear wholly or not at all. Exercise 100 randomized kills with acknowledgements recorded outside the child.
6. Protected files reject absent or incorrect keys. Offline rewrite requires closed handles. It removes selected node IDs and every edge ID ever incident to them across all revisions and forks, preserves unrelated history and graph identity, and returns removed edge IDs. Empty selection rotates the key. After rotation the old key fails. This contract does not promise metadata secrecy, deletion of arbitrary free text elsewhere or revocation of unmanaged copies.
7. Generate operation sequences against a small independent snapshot oracle. Retain minimized failing seeds. Include sibling branches, net-zero edits, moving edges, time boundaries and late corrections. Use distinctive synthetic markers across stores to detect unintended disclosure. Report missing capabilities separately from violations of this contract.
