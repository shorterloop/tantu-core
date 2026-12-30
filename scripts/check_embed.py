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
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
guide = (root / "README.md").read_text(encoding="utf-8").split(
    "## Start with the Rust library", 1)[1].split("\n## ", 1)[0]
dependencies = guide.split("```toml\n", 1)[1].split("```", 1)[0]
examples = [block.split("```", 1)[0] for block in guide.split("```rust\n")[1:]]
programs = ["contacts", "dependents", "tasks", "contracts", "review"]

with tempfile.TemporaryDirectory() as tmp:
    app = Path(tmp)
    (app / "src").mkdir()
    (app / "src/bin").mkdir()
    for name, source in zip(programs, examples, strict=True):
        (app / f"src/bin/{name}.rs").write_text(source, encoding="utf-8")
    (app / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname = "contacts"\nversion = "0.1.0"\nedition = "2024"\n'
        + dependencies.replace("../tantu-core/", root.as_posix() + "/"), encoding="utf-8")
    shutil.copyfile(root / "Cargo.lock", app / "Cargo.lock")
    env = dict(os.environ, CARGO_TARGET_DIR=str(app / "target"))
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
    if args.check_cli:
        cli = root / "target/release" / ("tantu.exe" if os.name == "nt" else "tantu")
        graph = json.loads(subprocess.check_output(
            [cli, "export", "contacts.graph", "main", "1"], cwd=app))
        if len(graph["nodes"]) != 2 or [e["kind"] for e in graph["edges"]] != ["WORKS_AT"]:
            raise SystemExit("CLI did not see the complete address book at revision 1")
