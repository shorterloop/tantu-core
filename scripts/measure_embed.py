"""Build a standalone Rust consumer in a fresh directory. Run cargo fetch --locked first."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import time

try:
    import psutil
except ImportError:
    psutil = None

root = Path(__file__).resolve().parents[1]
source = root / "scripts/measure_embed.rs"
print("Nonblank lines excluding comments", sum(
    bool(line.strip()) and not line.lstrip().startswith("//")
    for line in source.read_text(encoding="utf-8").splitlines()
))
subprocess.run(["rustc", "-Vv"], check=True)
with tempfile.TemporaryDirectory() as folder:
    app = Path(folder)
    (app / "src").mkdir()
    shutil.copyfile(source, app / "src/main.rs")
    shutil.copyfile(root / "Cargo.lock", app / "Cargo.lock")
    deps = ["core-storage", "graph-model", "query"]
    manifest = '[workspace]\n[package]\nname="address-book"\nversion="0.1.0"\nedition="2024"\n[dependencies]\n'
    for name in deps:
        path = (root / "crates" / name).as_posix()
        package = {"core-storage": "tantu-storage", "graph-model": "tantu-model", "query": "tantu-query"}[name]
        manifest += f'{name} = {{ package = "{package}", path = "{path}" }}\n'
    (app / "Cargo.toml").write_text(manifest, encoding="utf-8")
    env = dict(os.environ, CARGO_TARGET_DIR=str(app / "target"))
    start = time.perf_counter()
    subprocess.run(["cargo", "build", "--release", "--offline"], cwd=app, env=env, check=True)
    print("Release build seconds", round(time.perf_counter() - start, 2))
    tree = subprocess.check_output(
        ["cargo", "tree", "--locked", "--offline", "--prefix", "none", "-e", "normal,build"],
        cwd=app, env=env, text=True
    )
    packages = {tuple(line.split()[:2]) for line in tree.splitlines()}
    print("Resolved packages excluding app", len(packages) - 1)
    print("Packages", ", ".join(sorted(n for n, _ in packages)))
    exe = app / "target/release" / ("address-book.exe" if os.name == "nt" else "address-book")
    print("Executable bytes", exe.stat().st_size, flush=True)
    for run in range(3):
        print("Fresh graph run", run + 1, flush=True)
        with tempfile.TemporaryDirectory(dir=app) as work:
            with subprocess.Popen([exe], cwd=work) as child:
                try:
                    if psutil is not None and os.name == "nt":
                        process = psutil.Process(child.pid)
                        peak = 0
                        deadline = time.monotonic() + 180
                        while child.poll() is None and time.monotonic() < deadline:
                            try:
                                peak = max(peak, process.memory_info().peak_wset)
                            except psutil.NoSuchProcess:
                                break
                            time.sleep(0.01)
                        print("Observed peak working set bytes", peak)
                    if child.wait(timeout=180):
                        raise SystemExit("Address book failed")
                finally:
                    if child.poll() is None:
                        child.kill()
