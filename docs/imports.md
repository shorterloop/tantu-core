# Importing extracted records

Run these commands from the repository root with a fresh synthetic file.

```sh
graphdb init sample.graph
graphdb ingest sample.graph main docs/fixtures/deck.json
graphdb ingest sample.graph main docs/fixtures/deck.json
graphdb hybrid sample.graph main docs/fixtures/query.json
graphdb search sample.graph main activation
```

Both imports return revision 1. Both queries cite deck-01 version 1, slide 6. The CLI uses readable fixture files. For protected data call Store::import_batch with an unlocked store. The host handles permission checks, extraction, verified renames, embedding and ID assignment. No source path is opened by Tantu.

Use one opaque numeric stream per connector and stable opaque node IDs across renames and reauthorization. Never recycle IDs. Versions are positive increasing integers per record. The evidence source is a stable key. Use a locator for the current page or path. Times are UTC Unix microseconds. A replacement supplies a complete document, including a fresh vector if available. Use View::citation_current with the original ID and evidence to flag an old citation. Historical revisions keep the original locator.

Read View::import_cursor on the target branch, starting at zero. Set previous to that value and cursor to a higher number. One atomic commit includes all changes and progress. A retry of the latest identical batch returns the current head. Older batches, conflicting versions, duplicate IDs and attempts to take ownership of existing records fail. Forks inherit progress from the fork revision. Connectors should own their records on one branch. Merge and revert of graph records do not transfer or rewind connector progress.

Omitted records stay intact. To remove an unlinked record, send a newer version explicitly.

```json
{"stream":7,"previous":1,"cursor":2,"changes":[{"id":8102,"version":2,"remove":true}]}
```

Dangling edges abort the batch. Resolve those links first. Ordinary removal preserves history. Offline purge blocks subsequent connector imports by opaque ID until the privileged host calls Store::authorize_reimport. This requires consistent ID mapping across connectors. Generic writes are trusted and must stay behind host authorization. Stream IDs, cursors, counts, record IDs, suppression flags and numeric versions are visible metadata. Keep personal information out of those fields.
