# Protected desktop retrieval

Use synthetic data for this phase. The Rust host supplies keys. The CLI examples in [imports](imports.md) and [retrieval](retrieval.md) are for readable fixtures. Never pass keys as CLI arguments. Search takes an already authorized snapshot. Text and vector indexes live in memory and rebuild from the file. The host must drop handles on revocation and prevent unauthorized access to memory, crash dumps and paging files.

## Backup and recovery

1. Fence the original path and all aliases from other clients. Close stores, inspectors and search handles. Keep the parent directory private and under host control.
2. Call Store::protected_backup with the source, fresh destination, current key and a distinct backup key. The export re-encrypts history, resets consumer checkpoints and advances the generation in the destination. It leaves the original alone and refuses to replace an existing destination.
3. Reopen with the backup key and rebuild search. Treat a restored file as a replacement for the original lineage. Maintain an inventory of copies. Independently retained backups still contain any data subsequently purged from the live store.

## Reviewed purge

1. Call Store::preview_purge with opaque IDs. Review the graph, generation, branch heads, deleted nodes, historical incident edges and surviving records whose citations would change. For Document nodes the source key must be unique to the logical document. The rewrite removes citations matching any historical source key on the selected documents. It also clears the corresponding stored vectors for regeneration.
2. Inspect dependent records for copied private text and unsupported claims. Include dependent node IDs when needed and preview again. The engine cannot recognize a paraphrase or infer the provenance of arbitrary properties. A surviving record can have no citations after cleanup. Do not approve the scope if it would leave sensitive material.
3. Persist the approved plan in trusted host storage, retain both keys and fence the file. Drop all readers. Call Store::apply_purge with a fresh key. A changed scope requires fresh review. Hold the host fence until verification.
4. After interruption retry the same operation with the same plan and keys. An empty maintenance marker blocks ordinary opens. Before replacement, retry rebuilds from the original. After replacement, retry checks the installed key, graph, generation, heads and suppression entries before clearing the marker. Never manually clear the marker to bypass a failed verification. Reopen and rescan from fresh change cursors.
5. Reconcile all managed copies, temporary files and external sources before retiring keys. The import guard requires consistent IDs. Only the trusted host may authorize reimport.

## Verification and release limits

The workspace tests exercise a copied build graph and document, two private files, a shared file, an isolated draft, a stale plan, simulated interruption before and after replacement, historical search after purge and a rekeyed export. The exercise simulates maintenance marker states. Real power loss during replacement and restore policy still need validation.

Record encryption leaves topology, IDs, branch names, revision and connector metadata visible. A process holding keys can read plaintext. Host key custody, OS permissions, backup expiry, disclosure controls, independent validation and privacy checks on future agent interfaces remain release gates. This prototype does not establish secure erasure on physical media.
