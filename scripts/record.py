"""Capture actual fixture output as plain text and a paced asciicast v2 replay."""
import json
from pathlib import Path
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
lines = []
for title, command in [
    ("python examples/context_git.py ./graphdb --scripted",
     [sys.executable, "examples/context_git.py", binary, "--scripted"]),
]:
    lines.append(f"$ {title}")
    lines.extend(subprocess.check_output(command, text=True, timeout=90).splitlines())
    lines.append("")

Path("docs/handoff.txt").write_text("\n".join(lines), encoding="utf-8")
with Path("docs/handoff.cast").open("w", encoding="utf-8", newline="\n") as out:
    print(json.dumps({"version": 2, "width": 120, "height": 48, "title": "Tantu alpha handoff"}), file=out)
    elapsed = 0.1
    for line in lines:
        print(json.dumps([round(elapsed, 2), "o", line + "\r\n"]), file=out)
        elapsed += 0.10 if line.startswith("  ") else max(0.35, len(line) / 34)
