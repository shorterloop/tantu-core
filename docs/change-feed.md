# Change feed

Choose an opaque numeric consumer ID per branch and filter. Keep it stable across launches. Load `store.checkpoint(branch, id)`, then call `store.subscribe(cursor, filter)`. A new consumer replays the branch's ancestry from genesis. Use a zero timeout for nonblocking reads or a bounded wait to tail across processes. The polling interval is at most 25 ms between checks.

Each successful poll advances the in-memory cursor through one whole revision. A timeout returns None. A revision with no matches yields an empty batch so a filtered consumer can still make progress. Events are ordered by revision, then nodes before edges, then ascending ID. Match old or new labels and changed property keys. Deduplicate on graph, revision and typed entity ID. A revision is one changeset. Only net changes are emitted.

For durable progress, begin a write on the same branch at its current head. Stage any finding with a stable ID and call `write.acknowledge(id, &batch)` before committing. A checkpoint-only commit creates no graph revision. On failure discard the subscription and reload the saved checkpoint. A stale consumer fails with StaleCheckpoint. External notification delivery still requires host deduplication.

A protected rewrite invalidates existing cursors and removes stored checkpoints. On RescanRequired, discard derived results and start a fresh replay. Restarted consumers without a checkpoint also replay from genesis. Consumer IDs, like branch names, are visible metadata. Do not put private text in branch names.

See the [restart and deduplication test](../crates/core-storage/tests/feed.rs) for executable usage.
