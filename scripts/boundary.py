"""Check the tracked release surface and the contents of the native distribution."""
from pathlib import Path
import re
import subprocess
import sys
import zipfile


def tracked():
    names = subprocess.check_output(["git", "ls-files", "-z"]).decode().split("\0")
    return {f for f in names if f}


def verify():
    allowed = set(Path("release-files.txt").read_text(encoding="utf-8").splitlines())
    delta = tracked() ^ allowed
    if delta:
        raise SystemExit(f"Review changes to the release inventory: {sorted(delta)}")
    for name in sorted(allowed):
        path = Path(name)
        if path.is_symlink() or not path.is_file():
            raise SystemExit(f"Expected a regular release file: {name}")
        if name.endswith(".rs"):
            for resource in re.findall(r'include(?:_str|_bytes)?!\s*\(\s*"([^"]+)"',
                                       path.read_text(encoding="utf-8")):
                resolved = (path.parent / resource).resolve().relative_to(Path.cwd()).as_posix()
                if resolved not in allowed:
                    raise SystemExit(f"Unreviewed embedded file in {name}")
        if path.name == "Cargo.toml":
            manifest = path.read_text(encoding="utf-8")
            if re.search(r'\bgit\s*=', manifest):
                raise SystemExit(f"Unreviewed Git dependency in {name}")
            # An explicit binary target points at a tracked source, not a package.
            for target in re.findall(r'(?m)^\[\[bin\]\]\n(?:[^\[\n].*\n)*', manifest):
                for src in re.findall(r'\bpath\s*=\s*"([^"]+)"', target):
                    resolved = (path.parent / src).resolve().relative_to(Path.cwd()).as_posix()
                    if not src.endswith(".rs") or resolved not in allowed:
                        raise SystemExit(f"Unreviewed binary target: {src}")
                manifest = manifest.replace(target, "")
            for local in re.findall(r'\bpath\s*=\s*"([^"]+)"', manifest):
                package = (path.parent / local / "Cargo.toml").resolve()
                if package.relative_to(Path.cwd()).as_posix() not in allowed:
                    raise SystemExit(f"Unreviewed path dependency in {name}")
    return allowed


def verify_zip(archive, allowed):
    runtime = {"tantu", "tantu.exe", "THIRD-PARTY.txt", "libstdc++-6.dll",
               "libgcc_s_seh-1.dll", "libwinpthread-1.dll"}
    with zipfile.ZipFile(archive) as bundle:
        for name in bundle.namelist():
            if name in runtime or name.startswith("licenses/"):
                continue
            if name not in allowed or bundle.read(name) != Path(name).read_bytes():
                raise SystemExit(f"Unreviewed archive entry: {name}")


if __name__ == "__main__":
    files = verify()
    for artifact in sys.argv[1:]:
        verify_zip(artifact, files)
