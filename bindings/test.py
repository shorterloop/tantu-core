"""Install both local artifacts in isolation and pass a graph between runtimes."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent
dist = root / "target/dist"
wheel, = dist.glob("tantudb-*.whl")
tarball, = dist.glob("tantudb-*.tgz")
with tempfile.TemporaryDirectory() as tmp:
    app = Path(tmp)
    (app / "package.json").write_text('{"name":"tantu-check","private":true}')
    for name in ["contacts.py", "contacts.js"]:
        shutil.copyfile(root / "tests" / name, app / name)
    subprocess.run([sys.executable, "-m", "pip", "install", "--no-index", "--no-deps",
                    "--target", ".", wheel], cwd=app, check=True)
    subprocess.run([shutil.which("npm.cmd" if sys.platform == "win32" else "npm"),
                    "install", "--prefix", app, "--offline", "--ignore-scripts", "--no-audit", "--no-fund",
                    tarball], cwd=app, check=True)
    for command in [[sys.executable, "contacts.py", "seed"], ["node", "contacts.js"],
                    [sys.executable, "contacts.py", "verify"]]:
        subprocess.run(command, cwd=app, check=True)
    print("Python -> Node.js -> Python passed")
