# Tantu for Python and Node.js

These preview packages embed the published Rust library `tantu 0.1.0` in the calling process. They share its graph format. No CLI, server, or MCP adapter runs in the background. Use synthetic data. History retains earlier values and branches share access permissions.

## Build and install

Use stable Rust with a platform linker, CPython 3.10 or later, Node.js 20 or later, npm and [maturin](https://www.maturin.rs/). Run from the repository root in an activated Python virtual environment with its scripts directory on PATH.

```sh
python -m pip install "maturin>=1.9,<2"
python bindings/build.py
python bindings/test.py
```

The build produces a Python wheel and an npm tarball under `bindings/target/dist`. Install the wheel with `python -m pip install <wheel-path>` and the tarball with `npm install <tarball-path>` in your app. Build on the target OS and architecture. The wheel uses the CPython stable ABI and the Node addon uses Node-API. On Windows prefer the MSVC Rust toolchain. Windows GNU builds require MinGW binutils (objdump and dlltool) on PATH and a Node executable exporting Node-API. Use a standard GIL-enabled Python build.

## Python

```python
from tantu import Graph

with Graph("contacts.graph") as db:
    mira = db.node("Person", {"name": "Mira"})
    company = db.node("Company", {"name": "Cedar"})
    db.connect(mira, "WORKS_AT", company)
    print(db.query(mira, "WORKS_AT")["items"])
```

## Node.js

```js
const { Graph } = require('tantudb');
const db = new Graph('services.graph');
try {
  const [api, lib] = db.write([
    { op: 'node', label: 'Service', properties: { name: 'API' } },
    { op: 'node', label: 'Library' },
    { op: 'connect', from: '$0', kind: 'DEPENDS_ON', to: '$1' }
  ]);
  console.log(db.query(lib, 'DEPENDS_ON', { direction: 'incoming' }).items);
} finally {
  db.close();
}
```

## API

Both APIs are synchronous. Use a worker for expensive queries on a Node event loop. Python takes keyword options and JavaScript takes an options object. A graph opens or creates a file by default. Choose mode `open` to require an existing file or `create` to require a new file. Close the handle when finished. Graphs requiring a protection key must currently be opened through Rust.

- `node`, `connect`, `set(id, key, value)`, `remove(id, key)` and `delete(id)` commit individually on main. Delete incident edges before removing a node. `get(id)` returns a record or Python None / JavaScript null. IDs and revisions are opaque strings.
- `write(edits)` commits one revision or rolls back the batch. Supply a branch option for a named branch. Operations use the fields shown above or `{op: 'set', id, key, value}`, `{op: 'remove', id, key}` and `{op: 'delete', id}`. A reference such as `$0` uses the ID created by a previous operation at that zero-based position.
- Values include text, booleans, signed 64-bit integers, `Timestamp(micros)` and bytes (Uint8Array or Buffer in Node). Use JavaScript bigint for integers outside the safe Number range. Those integers read back as bigint. Record validity and evidence times are decimal microsecond strings or null.
- `query(start, kind)` returns `items` and `truncated`. Options include direction (outgoing, incoming, both), result (neighbors, edges, paths), limit (100), hops (1 for paths) and typed equality maps `nodes` and `edges`. Each hop must match. Paths use breadth-first traversal. Parallel edges remain distinct in edge results.
- Save `revision()` for consistent reads. Both `get` and `query` accept branch and revision options. Use `history()`, `diff(before, after)`, `fork(name, revision)` and `branches()` for versioning.
- Use `preview_merge(source, target)` or `preview_revert(revision, target)` in Python and `previewMerge` or `previewRevert` in Node. The target defaults to main. Inspect `changes` and `conflicts`, then call `apply()` to append a revision. The native bridge reconstructs the plan and verifies the reviewed heads before applying. Discarding a preview has no effect.
- Catch `TantuError` and inspect `code` for storage and graph failures such as `stale_head`, `conflicts`, `unknown_revision`, `missing`, or `closed`. Invalid language values can raise native type or range errors.
