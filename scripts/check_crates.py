"""Stage only the five library archives in a temporary Cargo app (Python 3.12+)."""
import json
from pathlib import Path
import subprocess
import tarfile
import tomllib

PACKAGES = ["tantu-model", "tantu-storage", "tantu-query", "tantu-versioning", "tantu"]


def stage(root, app):
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version=1"],
        cwd=root))
    published = {p["name"]: p for p in metadata["packages"] if p["publish"] != []}
    if set(published) != set(PACKAGES):
        raise SystemExit(f"Unexpected publishable packages: {sorted(published)}")
    version = published["tantu"]["version"]
    # Verify normalized releases together in the consumer below. Cargo's own
    # temporary registry can fail to supply hashes for sibling packages.
    selectors = [arg for name in PACKAGES for arg in ("-p", name)]
    subprocess.run(["cargo", "package", "--offline", "--locked", "--no-verify", *selectors],
                   cwd=root, check=True)
    directory = Path(metadata["target_directory"]) / "package"
    patches = []
    for name in PACKAGES:
        folder = f"{name}-{version}"
        if published[name]["version"] != version or published[name]["publish"] != ["crates-io"]:
            raise SystemExit(f"Unexpected release metadata for {name}")
        with tarfile.open(directory / f"{folder}.crate") as archive:
            for member in archive:
                if not member.isfile() or not member.name.startswith(folder + "/"):
                    raise SystemExit(f"Unexpected archive entry: {member.name}")
                archive.extract(member, app, filter="data")
        crate = app / folder
        manifest = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
        package = manifest["package"]
        if (package["name"], package["version"], package["license"]) != (name, version, "Apache-2.0"):
            raise SystemExit(f"Invalid manifest for {name}")
        if (crate / package["readme"]).read_bytes() != (root / "docs/crates.md").read_bytes():
            raise SystemExit(f"Missing release README for {name}")
        for alias, dep in manifest.get("dependencies", {}).items():
            if "path" in dep or "git" in dep:
                raise SystemExit(f"Non-registry dependency in {name}")
            if dep.get("package", alias) in PACKAGES and dep["version"] != "=" + version:
                raise SystemExit(f"Mismatched internal dependency in {name}")
        patches.append(f'{name} = {{ path = "{folder}" }}')
    return f'[dependencies]\ntantu = "={version}"\n[patch.crates-io]\n' + "\n".join(patches)
