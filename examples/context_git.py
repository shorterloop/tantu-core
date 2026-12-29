"""Offline two-client MCP demonstration and integration check. Python 3.10+."""
import argparse
import json
import shutil
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path


def check(ok):
    if not ok:
        raise RuntimeError("Unexpected graph or protocol response")


@contextmanager
def client(binary, file, *grant):
    with subprocess.Popen([binary, "mcp", file, *grant], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf-8") as process:
        seq = 0

        def rpc(method, params, notify=False):
            nonlocal seq
            seq += 1
            msg = {"jsonrpc": "2.0", "method": method, "params": params}
            if not notify:
                msg["id"] = seq
            print(json.dumps(msg), file=process.stdin, flush=True)
            if not notify:
                response = json.loads(process.stdout.readline())
                check(response["id"] == seq)
                return response["result"]

        def call(name, denied=False, **arguments):
            result = rpc("tools/call", {"name": name, "arguments": arguments})
            check(result["isError"] == denied)
            if not denied:
                return json.loads(result["content"][0]["text"])

        try:
            rpc("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                               "clientInfo": {"name": "context-git", "version": "1"}})
            rpc("notifications/initialized", {}, notify=True)
            names = {t["name"] for t in rpc("tools/list", {})["tools"]}
            check(len(names) == (8 if grant else 5))
            yield call
        finally:
            process.stdin.close()
            process.wait(timeout=10)
            check(process.returncode == 0)


def handoff(binary, file, number, scripted):
    branch = f"agent-{number}"

    def cli(*args, stale=False):
        result = subprocess.run([binary, "merge", file, branch, "main", *args],
                                capture_output=True, text=True, check=False)
        if stale:
            check(result.returncode == 2 and not result.stdout)
        else:
            result.check_returncode()
            return json.loads(result.stdout)

    with client(binary, file, "--writer", branch) as a, client(binary, file) as b:
        base = a("create_branch")["head"]
        check(base == b("get_history")["revision"])
        b("create_branch", denied=True)
        a("approve_merge", denied=True)
        a("purge", denied=True)
        a("get_history", denied=True, branch="main")
        b("get_schema", denied=True, file="other.graph")

        def write(head, text):
            node = {"id": number, "labels": ["Decision"], "facts": {
                "properties": {"summary": {"Text": text}}, "validity": [None, None],
                "evidence": [{"source": "design-review", "version": str(number),
                              "locator": {"paragraph": {"Integer": 2}}, "observed_at": None}]}}
            return a("write_graph", expected=head, nodes=[node], edges=[])["revision"]

        draft = write(base, "Preserve the previous decision")
        old = cli()
        revised = write(draft, f"Keep decision {number} with provenance")
        check(b("get_neighbors", id=number)["data"]["node"] is None)
        b("diff_graph", denied=True, before=draft)
        b("write_graph", denied=True, expected=base, nodes=[], edges=[])
        cli("--apply", str(old["source"]), str(old["target"]), stale=True)
        print(f"A wrote {branch} at r{revised}. Main still at r{base}. Stale source rejected.")
        old = cli()
        update = file.parent / "host.json"
        update.write_text(json.dumps({"nodes": [{"id": 100 + number, "labels": ["Host"],
                           "facts": {"properties": {}, "validity": [None, None], "evidence": []}}],
                                      "edges": []}), encoding="utf-8")
        subprocess.check_output([binary, "import", file, "main", update])
        cli("--apply", str(old["source"]), str(old["target"]), stale=True)
        proposal = a("request_merge")
        review = cli()
        check(proposal["changes"] == review["changes"] and not review["conflicts"])
        check(proposal["requiresHumanReview"] and proposal["source"]["head"] == revised)
        check(b("get_neighbors", id=number)["data"]["node"] is None)
        print("Stale target rejected. Fresh offline comparison")
        print(json.dumps(review, indent=2))
        if not scripted and input("Type approve to merge this synthetic change > ") != "approve":
            raise SystemExit("Stopped before merge")
        if scripted:
            print("Fixture host approves reviewed heads (scripted)")
        merged = cli("--apply", str(review["source"]), str(review["target"]))
        observed = b("get_neighbors", id=number)
        check(observed["revision"] == merged)
        check(observed["data"]["node"] == review["changes"]["nodes"][0]["after"])
        check(b("get_provenance", id=number)["data"][0]["source"] == "design-review")
        check("Decision" in b("get_schema")["data"]["labels"])
        check(b("diff_graph", before=review["target"])["data"] == review["changes"])
        print(f"B saw main r{merged} on the next request. Exact diff verified.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scripted", action="store_true", help="simulate human review for this fixture")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        file = Path(tmp) / "context.graph"
        subprocess.check_output([binary, "init", file])
        handoff(binary, file, 1, args.scripted)
        print("Closed both clients. Copying only the graph and restarting.")
        copy = file.with_name("copy.graph")
        shutil.copyfile(file, copy)
        handoff(binary, copy, 2, args.scripted)


if __name__ == "__main__":
    main()
