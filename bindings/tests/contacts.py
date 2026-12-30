import json
from pathlib import Path
import sys
import unittest

from tantu import Graph, TantuError, Timestamp

test = unittest.TestCase()
graph = Path("contacts-λ.graph")
ids = Path("ids.json")
if sys.argv[1] == "seed":
    with test.assertRaises(TantuError):
        Graph(graph, mode="open")
    assert not graph.exists()
    with Graph(graph, mode="create") as db:
        a, b, edge, _ = db.write([
            {"op": "node", "label": "Person", "properties": {
                "name": "Mira 🌿", "age": 31, "active": True, "big": 2**63 - 1,
                "photo": b"\x00\xff", "when": Timestamp(-10), "__proto__": "safe"}},
            {"op": "node", "label": "Company"},
            {"op": "connect", "from": "$0", "kind": "works", "to": "$1"},
            {"op": "set", "id": "$2", "key": "primary", "value": True},
        ])
        assert db.revision() == "1"
        assert db.query(a, "works", edges={"primary": True})["items"] == [b]
        assert db.query(b, "works", direction="incoming", result="edges")["items"][0]["id"] == edge
        with test.assertRaises(TantuError):
            db.write([{"op": "node", "label": "Bad"}, {"op": "delete", "id": "$9"}])
        with test.assertRaises(ValueError):
            db.set(a, "overflow", 2**63)
        with test.assertRaises(TantuError):
            db.delete(a)
        assert db.revision() == "1"
        db.fork("draft", "1")
        db.write([{"op": "set", "id": a, "key": "name", "value": "Draft"}], branch="draft")
        assert db.get(a, branch="draft")["properties"]["name"] == "Draft"
        ids.write_text(json.dumps([a, b, edge]))
    db.close()
    with test.assertRaises(TantuError) as closed:
        db.get(a)
    assert closed.exception.code == "closed"
else:
    a, b, edge = json.loads(ids.read_text())
    with Graph(graph, mode="open") as db:
        assert db.get(a)["properties"]["name"] == "Draft"
        assert db.get(a)["properties"]["min"] == -(2**63)
        assert db.get(a)["properties"]["written"] == Timestamp(2**60)
        assert db.get(a)["properties"]["blob"] == b"\x01\x02"
        assert db.get(a, revision="1")["properties"]["name"] == "Mira 🌿"
        assert db.diff("1", db.revision())["nodes"][0]["after"] == db.get(a)
        merged = db.revision()
        undo = db.preview_revert(merged)
        assert not undo.conflicts
        undo.apply()
        assert db.get(a)["properties"]["name"] == "Mira 🌿"
        assert db.get(a, revision=merged)["properties"]["name"] == "Draft"
        db.write([{"op": "set", "id": a, "key": "name", "value": "Later"}], branch="draft")
        conflict = db.preview_merge("draft")
        assert conflict.conflicts[0]["id"] == a
        with test.assertRaises(TantuError) as err:
            conflict.apply()
        assert err.exception.code == "conflicts"
        assert db.remove(a, "active") is True
        db.delete(edge)
        db.delete(b)
        assert db.get(b) is None
        assert db.get(edge, revision="1")["properties"]["primary"]
        assert db.history()[-1] == db.revision()
