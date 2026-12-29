"""Retry an import and locate the slide supporting the top result."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

fixtures = Path(__file__).resolve().parents[1] / "docs" / "fixtures"
binary = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as folder:
    graph = Path(folder) / "slides.graph"
    subprocess.run([binary, "init", graph], check=True)
    ingest = [binary, "ingest", graph, "main", fixtures / "deck.json"]
    revisions = [int(subprocess.check_output(ingest)) for _ in range(2)]
    if revisions != [1, 1]:
        raise RuntimeError(f"Unexpected import revisions {revisions}")
    result = subprocess.check_output([binary, "hybrid", graph, "main", fixtures / "query.json"])
    citation = json.loads(result)["hits"][0]["evidence"][0]
    print("Import revisions", revisions)
    print(citation["source"], "slide", citation["locator"]["slide"]["Integer"])
