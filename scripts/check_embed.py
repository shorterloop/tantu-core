"""Run the README app offline after cargo fetch --locked."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument("--check-cli", action="store_true")
source = parser.add_mutually_exclusive_group()
source.add_argument("--packaged", action="store_true")
source.add_argument("--published", action="store_true")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
guide = (root / "README.md").read_text(encoding="utf-8").split(
    "## Start with the Rust library", 1)[1].split("\n## ", 1)[0]
dependencies = guide.split("```toml\n", 1)[1].split("```", 1)[0]
examples = [block.split("```", 1)[0] for block in guide.split("```rust\n")[1:]]
programs = ["contacts", "dependents", "tasks", "contracts", "review"]

with tempfile.TemporaryDirectory() as tmp:
    app = Path(tmp)
    if args.packaged:
        from check_crates import stage
        dependencies = stage(root, app)
    if args.published:
        dependencies = ""
    (app / "src").mkdir()
    (app / "src/bin").mkdir()
    for name, source in zip(programs, examples, strict=True):
        (app / f"src/bin/{name}.rs").write_text(source, encoding="utf-8")
    (app / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname = "contacts"\nversion = "0.1.0"\nedition = "2024"\n'
        + dependencies.replace("../tantu-core/", root.as_posix() + "/"), encoding="utf-8")
    env = dict(os.environ, CARGO_TARGET_DIR=str(app / "target"))
    if args.published:
        subprocess.run(["cargo", "add", "tantu"], cwd=app, env=env, check=True)
        subprocess.run(["cargo", "fetch", "--locked"], cwd=app, env=env, check=True)
    else:
        shutil.copyfile(root / "Cargo.lock", app / "Cargo.lock")
    for name in programs:
        subprocess.run(["cargo", "run", "--release", "--offline", "--bin", name],
                       cwd=app, env=env, check=True)
    tree = subprocess.check_output(
        ["cargo", "tree", "--frozen", "--prefix", "none", "-e", "normal,build"],
        cwd=app, env=env, text=True)
    unexpected = {line.split()[0] for line in tree.splitlines() if line.strip()} & {
        "tantu-cli", "inspector", "mcp", "search", "tantivy", "usearch", "cxx", "cxx-build"}
    if unexpected:
        raise SystemExit(f"Unexpected dependencies in embedded app: {sorted(unexpected)}")
    if args.packaged or args.published:
        from check_crates import PACKAGES
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--frozen", "--format-version=1"], cwd=app, env=env))
        libraries = [p for p in meta["packages"] if p["name"] in PACKAGES]
        if sorted(p["name"] for p in libraries) != sorted(PACKAGES):
            raise SystemExit("Expected exactly one copy of each Tantu library")
        for package in libraries:
            if args.packaged and not Path(package["manifest_path"]).resolve().is_relative_to(app.resolve()):
                raise SystemExit("A staged library resolved outside the temporary app")
            if args.published and package["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                raise SystemExit("Expected a crates.io dependency")
            print(package["name"], package["version"], package["source"] or "staged")
    if args.check_cli:
        cli = root / "target/release" / ("tantu.exe" if os.name == "nt" else "tantu")
        graph = json.loads(subprocess.check_output(
            [cli, "export", "contacts.graph", "main", "1"], cwd=app))
        if len(graph["nodes"]) != 2 or [e["kind"] for e in graph["edges"]] != ["WORKS_AT"]:
            raise SystemExit("CLI did not see the complete address book at revision 1")
