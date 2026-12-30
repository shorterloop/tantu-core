"""Build installable, host-specific Python and Node packages without publishing."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent
target = root / "target"
dist = target / "dist"
dist.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, CARGO_TARGET_DIR=str(target), PYO3_PYTHON=sys.executable)


def run(*args, cwd=root):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def windows_gnu():
    # MinGW needs a Node import library. The official Windows distribution
    # exports Node-API from node.exe. Only the resulting addon is packaged.
    node = shutil.which("node")
    exports = subprocess.check_output(["objdump", "-p", node], text=True)
    symbols = re.findall(r"\s((?:napi_|node_api_)\w+)$", exports, re.MULTILINE)
    if "napi_create_object" not in symbols:
        raise RuntimeError("Node executable is missing Node-API exports")
    directory = target / "node-exports"
    directory.mkdir(exist_ok=True)
    (directory / "node.def").write_text("EXPORTS\n" + "\n".join(symbols) + "\n", encoding="ascii")
    run("dlltool", "-D", "node.exe", "-d", "node.def", "-l", "libnode.dll.a", cwd=directory)
    # napi-build searches for libnode.dll first. GNU ld uses the import archive.
    shutil.copyfile(node, directory / "libnode.dll")
    env["LIBNODE_PATH"] = str(directory)


host = subprocess.check_output(["rustc", "-vV"], text=True)
if "windows-gnu" in host:
    windows_gnu()
run("maturin", "build", "--release", "--locked", "--manifest-path", "python/Cargo.toml",
    "--interpreter", sys.executable, "-o", dist)
run("cargo", "build", "--locked", "--release", "-p", "tantu-node")
native = {"win32": "tantu_node.dll", "darwin": "libtantu_node.dylib",
          "linux": "libtantu_node.so"}[sys.platform]
with tempfile.TemporaryDirectory() as tmp:
    stage = Path(tmp)
    for name in ("package.json", "index.js"):
        shutil.copyfile(root / "node" / name, stage / name)
    shutil.copyfile(root.parent / "LICENSE", stage / "LICENSE")
    shutil.copyfile(root / "README.md", stage / "README.md")
    shutil.copyfile(target / "release" / native, stage / "tantu.node")
    platform, arch = json.loads(subprocess.check_output(
        ["node", "-p", "JSON.stringify([process.platform,process.arch])"], text=True))
    manifest = stage / "package.json"
    package = json.loads(manifest.read_text())
    package.update(os=[platform], cpu=[arch])
    manifest.write_text(json.dumps(package, indent=2))
    run(shutil.which("npm.cmd" if os.name == "nt" else "npm"),
        "pack", "--ignore-scripts", "--pack-destination", dist, cwd=stage)
