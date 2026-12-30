# Graph Explorer

Run `tantu explore` to open a temporary sample graph in your default browser. The CLI serves all assets locally and needs no internet connection.

1. Select **Checkout API** to inspect its properties and neighbors.
2. Trace a path from **Storefront** to **Card gateway**. The shortest directed path takes three hops through **Checkout API** and **Payments**.
3. On **main**, compare revision 2 with revision 1. Checkout now checks inventory and no longer reads Orders DB directly.
4. Switch to **fraud-check** and compare with **main**. Look for the new **Risk engine**, the edge from **Payments**, and the change to the Payments version.

## Open a file

Run `tantu explore FILE` for an unprotected graph. Append `--no-open` to print the local URL without launching a browser. The existing `tantu inspect FILE` command also prints the URL. Keep the URL private because its fragment grants read access. Press Ctrl+C in the terminal to end the session and clean up the sample.

Each data request requires the per-process token and the exact loopback Host header. The server opens a read-only file handle. There are no mutation endpoints. This does not isolate a user from another process that can read the original file or terminal.

Use Refresh to discover new heads. Compare any two first-parent revisions. Added and deleted records use their respective snapshots. A tilde marks modifications and an exclamation mark identifies incompatible field edits. Run the CLI merge preview to check full-graph endpoint and uniqueness constraints. Effective date means midnight UTC.

A page includes up to 1,000 nodes, or a focus node and 999 neighbors. The view shows up to 5,000 edges between included nodes per snapshot. Counts, comparison marks and search apply to the displayed page. Path tracing follows directed edges in the selected revision on that page. A route through nodes on other pages may still exist. Expanding a node replaces the page with its neighborhood. The server currently scans stored node versions to page the graph.

Bundled asset [Cytoscape.js 3.33.1](https://www.npmjs.com/package/cytoscape/v/3.33.1) comes from the npm distribution. Its [MIT license](assets/LICENSE) accompanies the minified script.
