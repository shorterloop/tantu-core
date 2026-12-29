"""Review a synthetic build update and read the earlier evidence."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def review(binary):
    with tempfile.TemporaryDirectory() as folder:
        graph = Path(folder) / "build.graph"

        def run(command, *args):
            result = subprocess.check_output([binary, command, graph, *args], text=True)
            return json.loads(result)

        run("demo")
        plan = run("merge", "handoff", "main")
        print(json.dumps(plan, indent=2))
        if plan["conflicts"] or (plan["source"], plan["target"]) != (2, 1):
            raise RuntimeError("Unexpected demo changes. Stopping before merge.")
        revision = run("merge", "handoff", "main", "--apply", str(plan["source"]), str(plan["target"]))
        for word, rev in [("passed", revision), ("pending", 1)]:
            hit = run("search", "main", word, str(rev))["hits"][0]
            print(f"r{rev} {word}", hit["evidence"])


if __name__ == "__main__":
    review(Path(sys.argv[1]).resolve(strict=True))
