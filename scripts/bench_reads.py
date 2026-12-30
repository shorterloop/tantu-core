"""Compare isolated Rust readers on the same closed synthetic files."""
from collections import defaultdict
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import tempfile
import time

try:
    import psutil
except ImportError:
    psutil = None

root = Path(__file__).resolve().parents[1]
fixtures = root / "target/phase5-fixtures"


def build(app, name, deps):
    (app / "src").mkdir(parents=True)
    shutil.copyfile(root / "scripts/bench_reads.rs", app / "src/main.rs")
    shutil.copyfile(root / "Cargo.lock", app / "Cargo.lock")
    default = '["public"]' if name == "public" else "[]"
    manifest = f"""[workspace]
[package]
name = "reader"
version = "0.1.0"
edition = "2024"
[features]
default = {default}
public = []
[dependencies]
"""
    for dep in deps:
        directory = (root / "crates" / dep).as_posix()
        package = {"core-storage": "tantu-storage", "graph-model": "tantu-model", "query": "tantu-query"}[dep]
        manifest += f'{dep} = {{ package = "{package}", path = "{directory}" }}\n'
    (app / "Cargo.toml").write_text(manifest, encoding="utf-8")
    env = dict(os.environ, CARGO_TARGET_DIR=str(app / "target"))
    start = time.perf_counter()
    subprocess.run(["cargo", "build", "--release", "--offline"], cwd=app, env=env, check=True)
    seconds = time.perf_counter() - start
    tree = subprocess.check_output(
        ["cargo", "tree", "--frozen", "--prefix", "none", "-e", "normal,build"],
        cwd=app, env=env, text=True)
    packages = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    exe = app / "target/release" / ("reader.exe" if os.name == "nt" else "reader")
    print(name, "build_seconds", round(seconds, 2), "exe_bytes", exe.stat().st_size,
          "dependencies", len(packages) - 1, flush=True)
    return exe


def run(exe):
    peak = 0
    with subprocess.Popen([exe], cwd=fixtures, stdout=subprocess.PIPE, text=True) as child:
        if psutil and os.name == "nt":
            process = psutil.Process(child.pid)
            if "TANTU_BENCH_CPU" in os.environ:
                process.cpu_affinity([int(os.environ["TANTU_BENCH_CPU"])])
            while child.poll() is None:
                try:
                    peak = max(peak, process.memory_info().peak_wset)
                except psutil.NoSuchProcess:
                    break
                time.sleep(0.01)
        output, _ = child.communicate()
        if child.returncode:
            raise SystemExit("Reader failed")
    return peak, output.splitlines()


if not fixtures.is_dir():
    raise SystemExit("Run read_fixtures in target/phase5-fixtures first")
subprocess.run(["rustc", "-Vv"], check=True)
if "TANTU_BENCH_CPU" in os.environ:
    if not psutil or os.name != "nt":
        raise SystemExit("TANTU_BENCH_CPU needs Windows and psutil")
    print("Reader CPU", os.environ["TANTU_BENCH_CPU"])
with tempfile.TemporaryDirectory() as tmp:
    readers = {
        "engine": build(Path(tmp) / "engine", "engine", ["core-storage", "graph-model", "query"]),
        "public": build(Path(tmp) / "public", "public", ["tantu"]),
    }
    peaks = defaultdict(list)
    rows = defaultdict(list)
    for i in range(5):
        for name in (reversed(readers) if i % 2 else readers):
            peak, lines = run(readers[name])
            peaks[name].append(peak)
            for line in lines:
                case, mode, size, p50, p95 = line.split()
                rows[case, mode, name].append((int(size), int(p50), int(p95)))
    for name in readers:
        print(name, "peak_bytes", median(peaks[name]) or "unavailable")
    print("case mode bytes engine_p50_ns engine_p95_ns public_p50_ns public_p95_ns p95_ratio")
    for case, mode, api in rows:
        if api != "engine":
            continue
        data = []
        for name in readers:
            samples = rows[case, mode, name]
            assert len(samples) == 5
            size, p50, p95 = map(median, zip(*samples))
            data.extend([p50, p95])
        print(case, mode, size, *data, round(data[3] / data[1], 3))
