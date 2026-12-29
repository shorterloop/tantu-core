# Search a graph

Use synthetic data only. Authorize the graph before opening it. `Search::build(&view, effective_time)` creates an in-memory Tantivy index scoped to a single immutable read view. Nodes contribute labels and text properties except internal `_tantu.` metadata. The index borrows its snapshot. A later write cannot alter those results. Open a new snapshot and build again for a new head. Drop all readers and search handles before purge.

```sh
graphdb search build.graph handoff "build passed"
graphdb search build.graph main '"build pending"' 1
graphdb hybrid build.graph main query.json
```

All unquoted terms must occur. Double quotes around the full input select phrase matching. Punctuation follows Tantivy's default tokenizer. The CLI returns up to 20 keyword hits. The optional fourth argument selects a revision on that branch.

## Host embeddings

Use `Embedding::attach` when writing nodes. Provide an immutable model identifier including its version. The engine stores little-endian float32 values on the same record as the text. Replace or remove the embedding whenever the underlying text changes. A model's metric and dimension must be consistent. Reject empty, nonfinite and incompatible queries. A zero vector cannot be used with cosine. No embedding service runs inside Tantu.

Example query file for a graph populated with three-dimensional sample vectors

```json
{
  "text": "bulk import",
  "vector": {"model":"demo-v1","metric":"cosine","values":[1,0,0]},
  "limit": 5,
  "exact": false
}
```

Optional `revision` pins a recorded snapshot. Optional `effective` is a UTC Unix timestamp in microseconds applied to both candidates and graph paths. Supported metrics are `cosine` and `squared_l2`. Only vectors from the selected model enter its index. Text-only candidates can still rank, including when that model has no vectors.

USearch supplies approximate candidates. Request `exact` for exhaustive distance scoring. Rerank candidates by distance then stable ID. Combine each ranking using the sum of 1 / (60 + one-based rank) across available lists. Take up to max(64, 4 × limit) candidates per list. Resolve score ties by node ID. Each returned hit includes its own evidence and up to 32 two-hop paths in either direction. The caller must enforce output and model disclosure policy.

## Reproduction

Run `cargo run --release --locked --example recall` with a native C++ toolchain. The fixture uses 4,096 deterministic 64-dimensional vectors, 100 held-out queries and no network. The memory number is USearch's own estimate, excluding Tantivy, decoded records and exact reranking vectors. The single-update example measures a delete and complete index rebuild. This implementation favors isolation and correctness over startup latency. Keep a handle for repeated reads on the same revision.

On Windows x86-64 GNU, the initial search width recovered 915 of 1,000 exact neighbors. Setting expansion_search to 128 recovered 988, with mean query time 0.502 ms versus 1.301 ms for exhaustive search. The combined build took 1.44 s, of which 74 ms was text indexing. USearch reported 16,812,800 bytes. A deletion took 4.4 ms, or 1.27 s including the fresh rebuild. These are synthetic single-run measurements, not guaranteed performance.
