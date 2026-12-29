"""Measure end-to-end CLI latency on Tantu's two-node demo."""
import json
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile
import time

binary = Path(sys.argv[1]).resolve(strict=True)
print(platform.system(), platform.release(), platform.machine(), platform.python_version())
with tempfile.TemporaryDirectory() as folder:
    graph = Path(folder) / "build.graph"
    subprocess.check_output([binary, "demo", graph])
    for command in [("merge", "handoff", "main"), ("search", "main", "pending", "1")]:
        samples = []
        for i in range(55):
            start = time.perf_counter_ns()
            output = subprocess.check_output([binary, command[0], graph, *command[1:]])
            elapsed = (time.perf_counter_ns() - start) / 1e6
            result = json.loads(output)
            if command[0] == "merge":
                if result["conflicts"] or (result["source"], result["target"]) != (2, 1):
                    raise RuntimeError("Unexpected merge preview")
            elif not result["hits"]:
                raise RuntimeError("Missing historical search result")
            if i >= 5:
                samples.append(elapsed)
        print(command[0], "median ms", round(statistics.median(samples), 2),
              "p95 ms", round(sorted(samples)[47], 2))
