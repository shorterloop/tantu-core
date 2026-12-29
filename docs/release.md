# Release checks

Build in a fresh checkout. Review the diff, the complete tracked inventory in release-files.txt, all embedded assets, dependency sources, and the transcript before sharing a build. Run `python scripts/boundary.py` and the locked workspace tests. A new tracked file requires explicit review and a matching inventory update. Keep application hosts, connectors, user data, local configuration and product specifications outside this repository.

The packager includes only reviewed documentation, a generic client, the compiled CLI, runtime libraries and notices. It checks the ZIP against the source inventory and runs the demo from a clean extraction. The inventory is a guard against accidental additions. It cannot detect all content changes in an approved file. Require review of changes to the inventory, scanner, workflows and dependency manifests.

The engine has the Apache-2.0 license. The inspector bundles Cytoscape.js under MIT. The native ZIP includes the Cargo dependency inventory and available license and notice files. Review transitive and native redistribution obligations, especially platform runtimes, before external distribution. Packages are unsigned.

The last release step is a separate visibility decision. Review every reachable commit and branch before exposing a repository. Never publish an application repository by deleting files in its latest commit.
