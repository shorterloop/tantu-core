"""In-process Tantu bindings. IDs and revisions are opaque strings."""
import json
import os
from dataclasses import dataclass

from ._native import Handle

__all__ = ["Graph", "Timestamp", "TantuError", "Review"]


@dataclass(frozen=True)
class Timestamp:
    """UTC microseconds since the Unix epoch."""

    micros: int


class TantuError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def _integer(value):
    if type(value) is not int or not -(2**63) <= value < 2**63:
        raise ValueError("Expected a signed 64-bit integer")
    return str(value)


def _encode(value):
    if isinstance(value, Timestamp):
        return {"Timestamp": _integer(value.micros)}
    if isinstance(value, bytes):
        return {"Bytes": list(value)}
    if isinstance(value, bool):
        return {"Boolean": value}
    if isinstance(value, str):
        return {"Text": value}
    if isinstance(value, int):
        return {"Integer": _integer(value)}
    raise TypeError("Expected str, bool, int, bytes or Timestamp")


def _properties(values):
    if values is None:
        return {}
    if not isinstance(values, dict) or not all(isinstance(k, str) for k in values):
        raise TypeError("Expected a dictionary with string keys")
    return {k: _encode(v) for k, v in values.items()}


def _decode(value):
    if value is None:
        return None
    kind, data = next(iter(value.items()))
    if kind == "Integer":
        return int(data)
    if kind == "Timestamp":
        return Timestamp(int(data))
    if kind == "Bytes":
        return bytes(data)
    return data


def _record(record):
    if record is not None:
        record["properties"] = {k: _decode(v) for k, v in record["properties"].items()}
        for evidence in record["evidence"]:
            evidence["locator"] = {k: _decode(v) for k, v in evidence["locator"].items()}
    return record


def _edit(edit):
    item = dict(edit)
    if item["op"] == "node":
        item["properties"] = _properties(item.get("properties"))
    if item["op"] == "set":
        item["value"] = _encode(item["value"])
    return item


def _changes(result):
    for changes in result.values():
        for change in changes:
            _record(change["before"])
            _record(change["after"])
    return result


class Review:
    def __init__(self, graph, **args):
        data = graph._call("review", **args)
        self.base = data["base"]
        self.changes = _changes(data["changes"])
        self.conflicts = data["conflicts"]
        self._graph = graph
        self._args = dict(args, expected={"source": data["source"], "target": data["target"]})

    def apply(self):
        return self._graph._call("review", **self._args)


class Graph:
    """Open one local graph. Use as a context manager or call close()."""

    def __init__(self, path, *, mode="open_or_create"):
        self._handle = Handle()
        self._call("open", path=os.fspath(path), mode=mode)

    def _call(self, op, **args):
        reply = json.loads(self._handle.call(json.dumps({"op": op, **args}, allow_nan=False)))
        if "error" in reply:
            raise TantuError(reply["error"], reply["message"])
        return reply["value"]

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def close(self):
        self._call("close")

    def write(self, edits, *, branch="main"):
        """Commit a list of operations atomically. $0 references the first new ID."""
        prepared = [_edit(item) for item in edits]
        results = self._call("write", edits=prepared, branch=branch)
        return [_decode(v) if e["op"] == "remove" else v for e, v in zip(prepared, results)]

    def node(self, label, properties=None):
        return self.write([{"op": "node", "label": label, "properties": properties}])[0]

    def connect(self, source, kind, target):
        return self.write([{"op": "connect", "from": source, "kind": kind, "to": target}])[0]

    def set(self, entity, key, value):
        self.write([{"op": "set", "id": entity, "key": key, "value": value}])

    def remove(self, entity, key):
        return self.write([{"op": "remove", "id": entity, "key": key}])[0]

    def delete(self, entity):
        self.write([{"op": "delete", "id": entity}])

    def _read(self, action, branch, revision=None):
        return self._call("read", action=action, branch=branch, revision=revision)

    def get(self, entity, *, branch="main", revision=None):
        return _record(self._read({"op": "get", "id": entity}, branch, revision))

    def revision(self, branch="main"):
        return self._read({"op": "revision"}, branch)

    def history(self, branch="main"):
        return self._read({"op": "history"}, branch)

    def fork(self, name, revision):
        return self._call("fork", name=name, revision=revision)

    def branches(self):
        return self._call("branches")

    def diff(self, before, after):
        return _changes(self._call("diff", before=before, after=after))

    def preview_merge(self, source, target="main"):
        return Review(self, source=source, target=target)

    def preview_revert(self, revision, target="main"):
        return Review(self, revert=revision, target=target)

    def query(self, start, kind, *, result="neighbors", direction="outgoing", limit=100,
              hops=1, nodes=None, edges=None, branch="main", revision=None):
        """Return items and a truncation flag. Use result='paths' for multi-hop queries."""
        action = dict(op="query", start=start, kind=kind, direction=direction, result=result,
                      limit=limit, hops=hops, nodes=_properties(nodes), edges=_properties(edges))
        page = self._read(action, branch, revision)
        for item in page["items"]:
            if result == "edges":
                _record(item)
            elif result == "paths":
                for edge in item["edges"]:
                    _record(edge)
        return page
