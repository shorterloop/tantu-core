"""Pack a native release from the workspace root and test it outside the checkout."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile
from boundary import verify, verify_zip


def output(*args):
    return subprocess.check_output(args, text=True, encoding="utf-8")


allowed = verify()
target = next(line.split()[1] for line in output("rustc", "-vV").splitlines()
              if line.startswith("host:"))
binary = "graphdb.exe" if sys.platform == "win32" else "graphdb"
metadata = json.loads(output("cargo", "metadata", "--locked", "--offline",
                             "--format-version=1", "--filter-platform", target))
release = Path(metadata["target_directory"]) / "release"
tantivy = next(pkg for pkg in metadata["packages"] if pkg["name"] == "tantivy")
tantivy_license = Path(tantivy["manifest_path"]).parent / "LICENSE"
archive = release.parent / f"tantu-alpha-{target}.zip"
with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, strict_timestamps=False) as bundle:
    bundle.write(release / binary, binary)
    if target.endswith("windows-gnu"):
        for dll in ["libstdc++-6.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll"]:
            bundle.write(release / dll, dll)
        for lib in ["libstdc++", "libgcc", "libwinpthread"]:
            notices = list((release.parent / "cxx/mingw64/share/licenses" / lib).glob("COPYING*"))
            if not notices:
                raise RuntimeError(f"Missing runtime license for {lib}")
            for notice in notices:
                bundle.write(notice, f"licenses/{lib}/{notice.name}")
    for path in ["LICENSE", "README.md", "Cargo.lock", "CONTRIBUTING.md",
                 "examples/context_git.py", "examples/lookup.py", "examples/review.py",
                 "scripts/bench_cli.py"]:
        bundle.write(path)
    for path in sorted(allowed):
        if path.startswith("docs/"):
            bundle.write(path)
    bundle.write("crates/inspector/assets/LICENSE", "licenses/cytoscape/LICENSE")
    deps = []
    for package in metadata["packages"]:
        if not package["source"]:
            continue
        name = f'{package["name"]}-{package["version"]}'
        deps.append(f'{name}  {package["license"]}  {package["repository"] or ""}')
        notices = [file for file in Path(package["manifest_path"]).parent.iterdir()
                   if file.is_file() and file.name.upper().startswith(("LICENSE", "NOTICE", "COPYING"))]
        # Some subcrates omit the workspace license from their own crate archive.
        if not notices and package["repository"] == tantivy["repository"] and package["license"] == "MIT":
            notices = [tantivy_license]
        if not notices and name in {"htmlescape-0.3.1", "usearch-2.26.6",
                                    "winapi-x86_64-pc-windows-gnu-0.4.0"}:
            if "Apache-2.0" not in package["license"]:
                raise RuntimeError(f"License changed for {name}")
            notices = [Path("LICENSE")]
        if not notices:
            raise RuntimeError(f"Review missing license file for {name}")
        for file in notices:
            bundle.write(file, f"licenses/{name}/{file.name}")
    bundle.writestr("THIRD-PARTY.txt", "\n".join(sorted(deps)) + "\n")

verify_zip(archive, allowed)
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    with zipfile.ZipFile(archive) as bundle:
        bundle.extractall(root)
    exe = root / binary
    exe.chmod(0o755)
    for example in ["lookup", "review"]:
        subprocess.run([sys.executable, f"examples/{example}.py", exe],
                       cwd=root, check=True, timeout=90)
    subprocess.run([exe, "demo", "build.graph"], cwd=root, check=True, timeout=60)
    subprocess.run([sys.executable, "examples/context_git.py", exe, "--scripted"],
                   cwd=root, check=True, timeout=90)

digest = hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_suffix(".zip.sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
print(archive.name, digest)
