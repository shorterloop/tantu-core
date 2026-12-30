# Tantu alpha in five minutes

**Want to start with a graph you can explore?** In builds with `explore` in the CLI help, run `./tantu explore` (Windows PowerShell `.\tantu.exe explore`). The browser opens a local sample. Compare the `fraud-check` branch against `main` to see the new Risk engine. Press Ctrl+C in the terminal when finished. If your build predates Explorer, follow the CLI walkthrough below.

Download the ZIP for your platform and its matching .sha256 file from [Tantu releases](https://github.com/shorterloop/tantu-core/releases). The builds are unsigned. In a directory containing just that pair, check the hash before extracting.

The CLI is called `tantu` starting with alpha.2. If you have alpha.1, rename the unpacked `graphdb` to `tantu` (on Windows, `graphdb.exe` to `tantu.exe`) before following this guide.

| Platform | ZIP name contains | Verify |
| --- | --- | --- |
| Windows x64 (PowerShell) | x86_64-pc-windows-msvc | Compare `Get-FileHash *.zip -Algorithm SHA256` with `Get-Content *.sha256` |
| macOS (Apple Silicon) | aarch64-apple-darwin | `shasum -a 256 -c *.sha256` |
| Linux x64 (glibc) | x86_64-unknown-linux-gnu | `sha256sum -c *.sha256` |

If the digest matches, extract the ZIP into an empty directory and open a terminal there. The examples use synthetic inputs, local processes and no account or API key. Python 3.10+ is needed only for the two-client example. No pip dependencies.

From a source checkout, install stable Rust and a C++ compiler (MSVC Desktop development with C++ on Windows). Run `cargo build --locked --release -p tantu-cli`. Substitute `./target/release/tantu` below. The initial build can take several minutes. Use `python scripts/package.py` after the build to create and check a native bundle. CI uses the native MSVC toolchain on Windows. The alternative Windows GNU packaging path requires the three runtime DLLs in target/release and their licenses under target/cxx/mingw64/share/licenses.

## 1. Explore a graph

On macOS or Linux grant execute permission with `chmod +x ./tantu`. On Windows use `.\tantu.exe`. Run these commands in an empty directory.

```sh
./tantu demo build.graph
./tantu diff build.graph main handoff
./tantu inspect build.graph
```

Open the loopback address in the terminal. Compare the build status on main and handoff. Press Ctrl+C to stop the inspector.

## 2. Try Context Git

```sh
python3 examples/context_git.py ./tantu
```

On Windows use `python examples/context_git.py .\tantu.exe`. Two subprocesses speak MCP over stdio. The script deliberately moves each reviewed head, checks both rejections and prints a fresh comparison. Inspect the change, then type **approve**. The second client sees revision 4 without reconnecting. Repeat on the copy to reach revision 8. Both files live in a temporary directory.

For unattended fixture runs append `--scripted` to the Python command. [Read the transcript](handoff.txt) or play the [terminal recording](handoff.cast) with `asciinema play docs/handoff.cast`. The recording uses actual scripted output with pacing added for readability. Regenerate it from a checkout with `python scripts/record.py ./target/release/tantu`.

## 3. Connect an MCP client

Initialize a new synthetic file with `./tantu init context.graph`. Configure one stdio command per client using absolute paths. For a reader use `tantu mcp FILE`. For a writer use `tantu mcp FILE --writer agent-a`. The host must allocate a unique non-main branch and restrict process and file access.

| Tool | Arguments | Scope |
| --- | --- | --- |
| get_schema, get_history | none | Visible labels and kinds, or first-parent revisions |
| get_neighbors, get_provenance | id | Node and incident edges, or citations |
| diff_graph | before | Reachable ancestor to current head |
| create_branch | none | Writer forks main into its assigned branch |
| write_graph | expected, nodes, edges | Writer upserts complete records at a checked head |
| request_merge | none | Writer returns a proposal for host review |

Read calls always use the latest main or assigned branch snapshot. The writer also sees main through fork and comparison. See [the client](../examples/context_git.py) for record examples. Launch the reader and writer with separate OS permissions where needed. Agents with direct OS or shell access can bypass MCP. Never give them the host CLI or a protected store. Branches share a trust boundary. This alpha refuses protected files over MCP and accepts a maximum request line of 1 MiB. It implements a small synchronous [MCP tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) server with JSON-RPC, initialization, ping, tool discovery and calls.

A human runs `tantu merge FILE agent-a main` offline and reviews the exact JSON. Apply only that preview using `tantu merge FILE agent-a main --apply SOURCE_HEAD TARGET_HEAD`. On a mismatch repeat the preview and review. MCP has no approval or purge tool.

Tantu is Apache-2.0 licensed. Bundles include dependency notices and a checksum. The builds are unsigned. The [private-data gates](protected-retrieval.md) remain open.
