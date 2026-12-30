# Release checks

## Rust library

Use stable Cargo with workspace packaging and Python 3.12 or newer. From a clean checkout, run `cargo fetch --locked`, `cargo test --locked --workspace` and `python scripts/check_embed.py --packaged`. The last command builds five archives and runs the standalone examples with the extracted crates. This exercises the normalized manifests without relying on the source tree. Cargo's multi-package verification can fail on a missing checksum in its temporary registry, so the script verifies the archives in a separate consumer. Keep normal Cargo verification enabled for each real upload.

Only the library packages are publishable. Verify the account, release approval, repository commit, package names, versions and archive contents. Publish from the approved merged revision in dependency order, waiting for each version to appear on crates.io before uploading dependents.

```sh
cargo publish --locked -p tantu-model
cargo publish --locked -p tantu-storage
cargo publish --locked -p tantu-query
cargo publish --locked -p tantu-versioning
cargo publish --locked -p tantu
```

If interrupted, verify ownership and versions before resuming with the first missing package. Run `python scripts/check_embed.py --published` to install with `cargo add tantu` in a fresh project and run the README examples against the public registry. Confirm that all five reported versions match the release.

## Native CLI

Build in a fresh checkout. Review the diff, the complete tracked inventory in release-files.txt, all embedded assets, dependency sources, and the transcript before sharing a build. Run `python scripts/boundary.py` and the locked workspace tests. A new tracked file requires explicit review and a matching inventory update. Keep application hosts, connectors, user data, local configuration and product specifications outside this repository.

The packager includes only reviewed documentation, a generic client, the compiled CLI, runtime libraries and notices. It checks the ZIP against the source inventory and runs the demo from a clean extraction. The inventory is a guard against accidental additions. It cannot detect all content changes in an approved file. Require review of changes to the inventory, scanner, workflows and dependency manifests.

The engine has the Apache-2.0 license. The inspector bundles Cytoscape.js under MIT. The native ZIP includes the Cargo dependency inventory and available license and notice files. Review transitive and native redistribution obligations, especially platform runtimes, before external distribution. Packages are unsigned.

The last release step is a separate visibility decision. Review every reachable commit and branch before exposing a repository. Never publish an application repository by deleting files in its latest commit.
