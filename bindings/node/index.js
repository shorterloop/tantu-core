'use strict';
const { createHandle, call } = require('./tantu.node');

class TantuError extends Error {
  constructor(code, message) {
    super(message);
    this.name = 'TantuError';
    this.code = code;
  }
}

function integer(value) {
  if (typeof value !== 'bigint' && !Number.isSafeInteger(value))
    throw new TypeError('Expected a safe integer or bigint');
  const n = BigInt(value);
  if (BigInt.asIntN(64, n) !== n) throw new RangeError('Expected a signed 64-bit integer');
  return n;
}

class Timestamp {
  constructor(micros) { this.micros = integer(micros); }
}

function encode(value) {
  if (value instanceof Timestamp) return { Timestamp: integer(value.micros).toString() };
  if (value instanceof Uint8Array) return { Bytes: Array.from(value) };
  switch (typeof value) {
    case 'boolean': return { Boolean: value };
    case 'string': return { Text: value };
    case 'number':
    case 'bigint': return { Integer: integer(value).toString() };
    default: throw new TypeError('Expected string, boolean, integer, Uint8Array or Timestamp');
  }
}

function mapProperties(values, fn) {
  if (values === null || typeof values !== 'object' ||
      ![null, Object.prototype].includes(Object.getPrototypeOf(values)))
    throw new TypeError('Expected a property object');
  return Object.fromEntries(Object.entries(values).map(([k, v]) => [k, fn(v)]));
}

function decode(value) {
  if (value === null) return null;
  const [[type, data]] = Object.entries(value);
  switch (type) {
    case 'Integer': {
      const n = Number(data);
      return Number.isSafeInteger(n) ? n : BigInt(data);
    }
    case 'Timestamp': return new Timestamp(BigInt(data));
    case 'Bytes': return Buffer.from(data);
    default: return data;
  }
}

function record(item) {
  if (item !== null) {
    item.properties = mapProperties(item.properties, decode);
    for (const e of item.evidence) e.locator = mapProperties(e.locator, decode);
  }
  return item;
}

function prepare(item) {
  const edit = { ...item };
  if (edit.op === 'node') edit.properties = mapProperties(edit.properties ?? {}, encode);
  if (edit.op === 'set') edit.value = encode(edit.value);
  return edit;
}

class Graph {
  #handle = createHandle();

  constructor(path, { mode = 'open_or_create' } = {}) {
    this.#call('open', { path, mode });
  }

  #call(op, args) {
    const reply = JSON.parse(call(this.#handle, JSON.stringify({ op, ...args })));
    if (reply.error) throw new TantuError(reply.error, reply.message);
    return reply.value;
  }

  close() { this.#call('close'); }

  write(edits, { branch = 'main' } = {}) {
    const prepared = edits.map(prepare);
    const results = this.#call('write', { branch, edits: prepared });
    return results.map((v, i) => prepared[i].op === 'remove' ? decode(v) : v);
  }

  node(label, properties = {}) { return this.write([{ op: 'node', label, properties }])[0]; }
  connect(from, kind, to) { return this.write([{ op: 'connect', from, kind, to }])[0]; }
  set(id, key, value) { this.write([{ op: 'set', id, key, value }]); }
  remove(id, key) { return this.write([{ op: 'remove', id, key }])[0]; }
  delete(id) { this.write([{ op: 'delete', id }]); }

  #read(action, { branch = 'main', revision = null } = {}) {
    return this.#call('read', { action, branch, revision });
  }

  get(id, options) { return record(this.#read({ op: 'get', id }, options)); }
  revision(branch = 'main') { return this.#read({ op: 'revision' }, { branch }); }
  history(branch = 'main') { return this.#read({ op: 'history' }, { branch }); }
  fork(name, revision) { return this.#call('fork', { name, revision }); }
  branches() { return this.#call('branches'); }

  #changes(changes) {
    for (const list of Object.values(changes)) {
      for (const change of list) {
        record(change.before);
        record(change.after);
      }
    }
    return changes;
  }

  diff(before, after) { return this.#changes(this.#call('diff', { before, after })); }

  #review(args) {
    const data = this.#call('review', args);
    const expected = { source: data.source, target: data.target };
    return {
      base: data.base, changes: this.#changes(data.changes), conflicts: data.conflicts,
      apply: () => this.#call('review', { ...args, expected })
    };
  }

  previewMerge(source, target = 'main') { return this.#review({ source, target }); }
  previewRevert(revert, target = 'main') { return this.#review({ revert, target }); }

  query(start, kind, { result = 'neighbors', direction = 'outgoing', limit = 100,
                       hops = 1, nodes = {}, edges = {}, branch, revision } = {}) {
    if (![limit, hops].every(n => Number.isSafeInteger(n) && n >= 0))
      throw new RangeError('Expected non-negative safe integers for limit and hops');
    const page = this.#read({
      op: 'query', start, kind, result, direction, limit, hops,
      nodes: mapProperties(nodes, encode), edges: mapProperties(edges, encode)
    }, { branch, revision });
    for (const item of page.items) {
      if (result === 'edges') record(item);
      if (result === 'paths') item.edges.forEach(record);
    }
    return page;
  }
}

module.exports = { Graph, Timestamp, TantuError };
