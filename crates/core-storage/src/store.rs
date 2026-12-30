use super::*;
pub mod feed;
pub mod imports;
pub mod index;
mod protection;
pub mod rewrite;
use protection::{Codec, Kind};
use redb::{
    ConcurrencyMode, Database, ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const META: TableDefinition<&str, u128> = TableDefinition::new("meta");
const HEADS: TableDefinition<&str, u64> = TableDefinition::new("heads");
const HISTORY: TableDefinition<u64, (u64, i64)> = TableDefinition::new("history");
type Records = TableDefinition<'static, (u128, u64), &'static [u8]>;
const NODES: Records = TableDefinition::new("nodes");
const EDGES: Records = TableDefinition::new("edges");
const CHANGED: TableDefinition<(u64, bool, u128), ()> = TableDefinition::new("changed");
const VERSION: u128 = 2;
type Adjacency = TableDefinition<'static, (u128, u64, u128), bool>;
const IN: Adjacency = TableDefinition::new("incoming");
const OUT: Adjacency = TableDefinition::new("outgoing");

fn storage(err: impl std::fmt::Display) -> Error {
    Error::Storage(err.to_string())
}
macro_rules! convert {
 ($($ty:ty),*) => { $(impl From<$ty> for Error{ fn from(e:$ty)->Self{storage(e)} })* }
}
convert!(
    redb::DatabaseError,
    redb::StorageError,
    redb::TransactionError,
    redb::TableError,
    redb::CommitError,
    serde_json::Error
);

fn now() -> Result<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(storage)?
        .as_micros()
        .try_into()
        .map_err(storage)
}
fn rev(n: u64) -> RevisionId {
    RevisionId(n.into())
}
fn number(id: RevisionId) -> Result<u64> {
    id.0.try_into().map_err(|_| Error::UnknownRevision)
}

pub struct Store {
    db: Database,
    codec: Codec,
    // One immutable ancestry per handle. Never retain a read transaction,
    // decoded records or a branch name that could stand in for a live head.
    recent: Mutex<Option<Ancestry>>,
}

#[derive(Clone)]
struct Ancestry {
    generation: u128,
    revisions: Arc<[u64]>,
}

impl Store {
    fn new(db: Database, codec: Codec) -> Self {
        Self {
            db,
            codec,
            recent: Mutex::default(),
        }
    }

    fn head_view(&self, read: ReadTransaction, head: u64) -> Result<View> {
        let generation = feed::generation(&read)?;
        // Never hold the cache lock while accessing storage. Concurrent
        // misses may replace each other, but each read uses its own head.
        let recent = self
            .recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut lineage = None;
        if let Some(last) = recent.filter(|a| a.generation == generation) {
            let previous = last.revisions[0];
            if head == previous {
                return Ok(View {
                    read,
                    codec: self.codec.clone(),
                    lineage: last.revisions,
                });
            }
            if head > previous {
                let history = read.open_table(HISTORY)?;
                let parent = history.get(head)?.ok_or(Error::UnknownRevision)?.value().0;
                // Revision numbers can interleave across branches. Only an
                // actual first-parent link allows reuse after a commit.
                if parent == previous {
                    let mut ids = Vec::with_capacity(last.revisions.len() + 1);
                    ids.push(head);
                    ids.extend_from_slice(&last.revisions);
                    lineage = Some(ids.into());
                }
            }
        }
        let view = match lineage {
            Some(lineage) => View {
                read,
                codec: self.codec.clone(),
                lineage,
            },
            None => View::resolve(read, head, AsOf::Head, self.codec.clone())?,
        };
        *self.recent.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ancestry {
            generation,
            revisions: Arc::clone(&view.lineage),
        });
        Ok(view)
    }

    /// Pin the current head once. Commit still checks it under the writer lock.
    pub fn begin_head(&self, branch: &str) -> Result<Write<'_>> {
        Ok(Write {
            fresh: BTreeSet::new(),
            import_meta: BTreeMap::new(),
            merge: None,
            checkpoint: None,
            store: self,
            branch: branch.into(),
            base: self.snapshot(branch, AsOf::Head)?,
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
        })
    }

    /// Pin a branch head without taking a write-capable handle.
    pub fn inspect(path: impl AsRef<Path>, branch: &str) -> Result<View> {
        Self::inspect_with_key(path, branch, None)
    }
    pub fn inspect_with_key(
        path: impl AsRef<Path>,
        branch: &str,
        key: Option<&[u8; 32]>,
    ) -> Result<View> {
        Self::inspect_at(path, branch, AsOf::Head, key)
    }

    pub fn inspect_at(
        path: impl AsRef<Path>,
        branch: &str,
        at: AsOf,
        key: Option<&[u8; 32]>,
    ) -> Result<View> {
        let path = path.as_ref();
        rewrite::check(path)?;
        let db = Database::builder()
            .set_concurrency_mode(ConcurrencyMode::MultiWriter)
            .open_read_only(path)?;
        rewrite::check(path)?;
        let read = db.begin_read()?;
        let codec = Codec::unlock(&read, key)?;
        let head = read
            .open_table(HEADS)?
            .get(branch)?
            .ok_or(Error::UnknownBranch)?
            .value();
        View::resolve(read, head, at, codec)
    }

    /// Initialize a new file, never replacing an existing path.
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        Self::create_with_key(path, None)
    }
    /// Protect entity contents with a host-supplied key. Metadata remains visible.
    pub fn create_with_key(path: impl AsRef<Path>, key: Option<&[u8; 32]>) -> Result<Self> {
        let path = path.as_ref();
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(storage)?;
        let id = GraphId(u128::from_le_bytes(bytes));
        rewrite::check(path)?;
        std::fs::File::create_new(path).map_err(storage)?;
        let db = Database::builder()
            .set_concurrency_mode(ConcurrencyMode::MultiWriter)
            .create(path)?;
        let codec = Codec::new(id, key);
        let tx = db.begin_write()?;
        codec.write_header(&tx)?;
        {
            let mut meta = tx.open_table(META)?;
            meta.insert("version", VERSION)?;
            meta.insert("graph", id.0)?;
            meta.insert("latest", 0)?;
            tx.open_table(HEADS)?.insert("main", 0)?;
            tx.open_table(HISTORY)?.insert(0, (0, now()?))?;
            tx.open_table(CHANGED)?;
            tx.open_table(NODES)?;
            tx.open_table(EDGES)?;
            tx.open_table(IN)?;
            tx.open_table(OUT)?;
        }
        tx.commit()?;
        Ok(Self::new(db, codec))
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_key(path, None)
    }
    pub fn open_with_key(path: impl AsRef<Path>, key: Option<&[u8; 32]>) -> Result<Self> {
        let path = path.as_ref();
        rewrite::check(path)?;
        let db = Database::builder()
            .set_concurrency_mode(ConcurrencyMode::MultiWriter)
            .open(path)?;
        rewrite::check(path)?;
        let codec = Codec::unlock(&db.begin_read()?, key)?;
        Ok(Self::new(db, codec))
    }
}

/// Immutable revision deltas, newest first. An empty value is a tombstone.
pub struct View {
    codec: Codec,
    read: ReadTransaction,
    lineage: Arc<[u64]>,
}
impl View {
    pub fn branches(&self) -> Result<Vec<Branch>> {
        branches(&self.read)
    }
    /// UTC Unix microseconds recorded for this revision, including revision zero.
    pub fn recorded_time(&self) -> Result<Instant> {
        let history = self.read.open_table(HISTORY)?;
        let entry = history
            .get(self.lineage[0])?
            .ok_or(Error::UnknownRevision)?;
        Ok(Instant(entry.value().1))
    }
    pub fn history(&self) -> Vec<RevisionId> {
        self.lineage.iter().rev().map(|r| rev(*r)).collect()
    }
    pub fn graph_id(&self) -> GraphId {
        self.codec.id
    }
    pub fn outgoing(&self, source: NodeId) -> Result<Vec<Edge>> {
        self.outgoing_ids(source)?
            .into_iter()
            .map(|id| self.indexed_edge(id))
            .collect()
    }
    /// Live outgoing edge IDs in ascending order, without decoding payloads.
    pub fn outgoing_ids(&self, source: NodeId) -> Result<Vec<EdgeId>> {
        self.adjacent(OUT, source)
    }
    /// Live incoming edge IDs in ascending order, without decoding payloads.
    pub fn incoming_ids(&self, target: NodeId) -> Result<Vec<EdgeId>> {
        self.adjacent(IN, target)
    }
    /// Resolve an adjacency entry from this snapshot. A missing edge is an error.
    pub fn indexed_edge(&self, id: EdgeId) -> Result<Edge> {
        self.edge(id)?
            .ok_or_else(|| storage("inconsistent adjacency"))
    }
    fn resolve(read: ReadTransaction, mut current: u64, as_of: AsOf, codec: Codec) -> Result<Self> {
        let history = read.open_table(HISTORY)?;
        let mut lineage = Vec::new();
        loop {
            let (parent, stamp) = history.get(current)?.ok_or(Error::UnknownRevision)?.value();
            if !lineage.is_empty()
                || match as_of {
                    AsOf::Head => true,
                    AsOf::Revision(id) => rev(current) == id,
                    AsOf::Recorded(time) => stamp <= time.0,
                }
            {
                lineage.push(current);
            }
            if current == 0 {
                break;
            }
            if parent >= current {
                return Err(storage("invalid parent"));
            }
            current = parent;
        }
        if lineage.is_empty() {
            return Err(Error::UnknownRevision);
        }
        Ok(Self {
            read,
            lineage: lineage.into(),
            codec,
        })
    }
    fn lookup(&self, table: Records, kind: Kind, id: u128) -> Result<Option<Vec<u8>>> {
        let records = self.read.open_table(table)?;
        for row in records.range((id, 0)..=(id, self.lineage[0]))?.rev() {
            let (key, record) = row?;
            if self.includes(key.value().1) {
                let data = self.codec.decode(kind, id, key.value().1, record.value())?;
                return Ok((!data.is_empty()).then_some(data));
            }
        }
        Ok(None)
    }
    fn includes(&self, r: u64) -> bool {
        self.lineage.binary_search_by(|probe| r.cmp(probe)).is_ok()
    }
    fn adjacent(&self, table: Adjacency, id: NodeId) -> Result<Vec<EdgeId>> {
        let index = self.read.open_table(table)?;
        let mut found = BTreeMap::new();
        for row in index
            .range((id.0, 0, 0)..=(id.0, self.lineage[0], u128::MAX))?
            .rev()
        {
            let (key, value) = row?;
            if self.includes(key.value().1) {
                found.entry(EdgeId(key.value().2)).or_insert(value.value());
            }
        }
        Ok(found
            .into_iter()
            .filter_map(|(id, live)| live.then_some(id))
            .collect())
    }
}
impl Snapshot for View {
    fn revision(&self) -> RevisionId {
        rev(self.lineage[0])
    }
    fn node(&self, id: NodeId) -> Result<Option<Node>> {
        Ok(self
            .lookup(NODES, Kind::Node, id.0)?
            .map(|v| serde_json::from_slice(&v))
            .transpose()?)
    }
    fn edge(&self, id: EdgeId) -> Result<Option<Edge>> {
        Ok(self
            .lookup(EDGES, Kind::Edge, id.0)?
            .map(|v| serde_json::from_slice(&v))
            .transpose()?)
    }
    fn incoming(&self, target: NodeId) -> Result<Vec<Edge>> {
        self.incoming_ids(target)?
            .into_iter()
            .map(|id| self.indexed_edge(id))
            .collect()
    }
}

pub struct Write<'a> {
    fresh: BTreeSet<Entity>,
    import_meta: BTreeMap<String, u128>,
    merge: Option<(Branch, bool)>,
    checkpoint: Option<feed::Checkpoint>,
    store: &'a Store,
    branch: String,
    base: View,
    nodes: BTreeMap<NodeId, Option<Node>>,
    edges: BTreeMap<EdgeId, Option<Edge>>,
}

impl Write<'_> {
    /// Include staged changes and deletions when reading a node.
    pub fn node(&self, id: NodeId) -> Result<Option<Node>> {
        match self.nodes.get(&id) {
            Some(value) => Ok(value.clone()),
            None => self.base.node(id),
        }
    }

    /// Include staged changes and deletions when reading an edge.
    pub fn edge(&self, id: EdgeId) -> Result<Option<Edge>> {
        match self.edges.get(&id) {
            Some(value) => Ok(value.clone()),
            None => self.base.edge(id),
        }
    }

    /// Reserve an insert-only identity through commit, including subsequent
    /// patches or deletes within this batch. Ordinary stage remains an upsert.
    pub fn insert_new(&mut self, mutation: Mutation) -> Result<()> {
        let entity = match &mutation {
            Mutation::PutNode(n) if !self.nodes.contains_key(&n.id) => Entity::Node(n.id),
            Mutation::PutEdge(e) if !self.edges.contains_key(&e.id) => Entity::Edge(e.id),
            Mutation::PutNode(_) | Mutation::PutEdge(_) => return Err(Error::Conflicts),
            _ => return Err(Error::InvalidSelection),
        };
        self.fresh.insert(entity);
        self.stage(mutation)
    }

    fn check_fresh(&self, tx: &redb::WriteTransaction) -> Result<()> {
        if self.fresh.is_empty() {
            return Ok(());
        }
        // A head check alone misses a concurrent insert on a sibling branch.
        // Check all stored revisions under the same writer lock as publication.
        let nodes = tx.open_table(NODES)?;
        let edges = tx.open_table(EDGES)?;
        let meta = tx.open_table(META)?;
        for entity in &self.fresh {
            let (records, id) = match entity {
                Entity::Node(id) => {
                    if meta.get(format!("blocked/{}", id.0).as_str())?.is_some() {
                        return Err(Error::ForgottenSource);
                    }
                    (&nodes, id.0)
                }
                Entity::Edge(id) => (&edges, id.0),
            };
            if records
                .range((id, 0)..=(id, u64::MAX))?
                .next()
                .transpose()?
                .is_some()
            {
                return Err(Error::Conflicts);
            }
        }
        Ok(())
    }

    /// Guard a reviewed source under the same lock as the target head check.
    pub fn guard_source(&mut self, source: Branch, full: bool) {
        self.merge = Some((source, full));
    }

    pub fn validate_preview(&self) -> Result<()> {
        self.validate()?;
        let tx = self.store.db.begin_write()?;
        self.check_fresh(&tx)?;
        self.store
            .check_constraints(&tx, self.base.lineage[0], Some(self))
    }
    fn validate(&self) -> Result<()> {
        // Only changed edges and the incident edges of deleted nodes can become invalid.
        for (id, node) in &self.nodes {
            if node.is_none() {
                for table in [IN, OUT] {
                    for edge in self.base.adjacent(table, *id)? {
                        if !self.edges.contains_key(&edge) {
                            return Err(Error::DanglingEdge(edge));
                        }
                    }
                }
            }
        }
        for edge in self.edges.values().flatten() {
            for id in [edge.from, edge.to] {
                let exists = match self.nodes.get(&id) {
                    Some(node) => node.is_some(),
                    None => self.base.node(id)?.is_some(),
                };
                if !exists {
                    return Err(Error::DanglingEdge(edge.id));
                }
            }
        }
        Ok(())
    }
}

impl Transaction for Write<'_> {
    fn stage(&mut self, mutation: Mutation) -> Result<()> {
        match mutation {
            Mutation::PutNode(n) => {
                self.nodes.insert(n.id, Some(n));
            }
            Mutation::PutEdge(e) => {
                self.edges.insert(e.id, Some(e));
            }
            Mutation::DeleteNode(id) => {
                self.nodes.insert(id, None);
            }
            Mutation::DeleteEdge(id) => {
                self.edges.insert(id, None);
            }
        }
        Ok(())
    }
    fn commit(self) -> Result<RevisionId> {
        self.validate()?;
        let tx = self.store.db.begin_write()?;
        let r;
        {
            let mut heads = tx.open_table(HEADS)?;
            if let Some((source, _)) = &self.merge {
                let actual = rev(heads
                    .get(source.name.as_str())?
                    .ok_or(Error::UnknownBranch)?
                    .value());
                if actual != source.head {
                    return Err(Error::StaleHead {
                        expected: source.head,
                        actual,
                    });
                }
            }
            let parent = heads
                .get(self.branch.as_str())?
                .ok_or(Error::UnknownBranch)?
                .value();
            if rev(parent) != self.base.revision() {
                return Err(Error::StaleHead {
                    expected: self.base.revision(),
                    actual: rev(parent),
                });
            }
            self.check_fresh(&tx)?;
            self.store.check_constraints(&tx, parent, Some(&self))?;
            let mut meta = tx.open_table(META)?;
            if let Some(checkpoint) = self.checkpoint {
                checkpoint.save(&mut meta)?;
                if self.nodes.is_empty() && self.edges.is_empty() {
                    drop(meta);
                    drop(heads);
                    tx.commit()?;
                    return Ok(rev(parent));
                }
            }
            let last = meta
                .get("latest")?
                .ok_or_else(|| storage("missing counter"))?
                .value();
            r = number(RevisionId(last))?
                .checked_add(1)
                .ok_or_else(|| storage("revision overflow"))?;
            meta.insert("latest", u128::from(r))?;
            for (prefix, value) in self.import_meta {
                meta.insert(format!("{prefix}/{r:020}").as_str(), value)?;
            }
            if let Some((source, true)) = self.merge {
                meta.insert(format!("merge/{r}").as_str(), source.head.0)?;
            }
            let mut changes = tx.open_table(CHANGED)?;
            let mut nodes = tx.open_table(NODES)?;
            for (id, node) in self.nodes {
                let bytes = node
                    .as_ref()
                    .map(serde_json::to_vec)
                    .transpose()?
                    .unwrap_or_default();
                let bytes = self.store.codec.encode(Kind::Node, id.0, r, bytes)?;
                changes.insert((r, false, id.0), ())?;
                nodes.insert((id.0, r), bytes.as_slice())?;
            }
            let mut edges = tx.open_table(EDGES)?;
            let mut incoming = tx.open_table(IN)?;
            let mut outgoing = tx.open_table(OUT)?;
            for (id, edge) in self.edges {
                let bytes = edge
                    .as_ref()
                    .map(serde_json::to_vec)
                    .transpose()?
                    .unwrap_or_default();
                let bytes = self.store.codec.encode(Kind::Edge, id.0, r, bytes)?;
                changes.insert((r, true, id.0), ())?;
                edges.insert((id.0, r), bytes.as_slice())?;
                if let Some(old) = self.base.edge(id)? {
                    incoming.insert((old.to.0, r, id.0), false)?;
                    outgoing.insert((old.from.0, r, id.0), false)?;
                }
                if let Some(new) = edge {
                    incoming.insert((new.to.0, r, id.0), true)?;
                    outgoing.insert((new.from.0, r, id.0), true)?;
                }
            }
            heads.insert(self.branch.as_str(), r)?;
            tx.open_table(HISTORY)?.insert(r, (parent, now()?))?;
        }
        tx.commit()?;
        Ok(rev(r))
    }
}

impl GraphStore for Store {
    type Read<'a> = View;
    type Write<'a> = Write<'a>;
    fn graph_id(&self) -> GraphId {
        self.codec.id
    }
    fn fork(&self, name: &str, from: RevisionId) -> Result<Branch> {
        let tx = self.db.begin_write()?;
        let r = number(from)?;
        if tx.open_table(HISTORY)?.get(r)?.is_none() {
            return Err(Error::UnknownRevision);
        }
        self.check_constraints(&tx, r, None)?;
        if tx.open_table(HEADS)?.insert(name, r)?.is_some() {
            return Err(Error::BranchExists);
        }
        tx.commit()?;
        Ok(Branch {
            name: name.into(),
            head: from,
        })
    }
    fn snapshot(&self, branch: &str, as_of: AsOf) -> Result<View> {
        let read = self.db.begin_read()?;
        let head = read
            .open_table(HEADS)?
            .get(branch)?
            .ok_or(Error::UnknownBranch)?
            .value();
        if as_of == AsOf::Head {
            self.head_view(read, head)
        } else {
            View::resolve(read, head, as_of, self.codec.clone())
        }
    }
    fn begin(&self, branch: &str, expected: RevisionId) -> Result<Write<'_>> {
        let write = self.begin_head(branch)?;
        if write.base.revision() != expected {
            return Err(Error::StaleHead {
                expected,
                actual: write.base.revision(),
            });
        }
        Ok(write)
    }
    fn diff(&self, before: RevisionId, after: RevisionId) -> Result<Diff> {
        let a = View::resolve(
            self.db.begin_read()?,
            number(before)?,
            AsOf::Head,
            self.codec.clone(),
        )?;
        let b = View::resolve(
            self.db.begin_read()?,
            number(after)?,
            AsOf::Head,
            self.codec.clone(),
        )?;
        b.diff_from(&a)
    }
}
impl View {
    /// Compare two authorized snapshots of the same graph.
    pub fn diff_from(&self, a: &View) -> Result<Diff> {
        let b = self;
        if a.graph_id() != b.graph_id() || feed::generation(&a.read)? != feed::generation(&b.read)?
        {
            return Err(Error::RescanRequired);
        }
        let common = a
            .lineage
            .iter()
            .rev()
            .zip(b.lineage.iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        let changed = |is_edge: bool| -> Result<BTreeSet<u128>> {
            let mut ids = BTreeSet::new();
            for view in [a, b] {
                let records = view.read.open_table(CHANGED)?;
                for &r in &view.lineage[..view.lineage.len() - common] {
                    for row in records.range((r, is_edge, 0)..=(r, is_edge, u128::MAX))? {
                        ids.insert(row?.0.value().2);
                    }
                }
            }
            Ok(ids)
        };
        let mut diff = Diff {
            nodes: vec![],
            edges: vec![],
        };
        for id in changed(false)? {
            let before = a.node(NodeId(id))?;
            let after = b.node(NodeId(id))?;
            if before != after {
                diff.nodes.push(Change { before, after });
            }
        }
        for id in changed(true)? {
            let before = a.edge(EdgeId(id))?;
            let after = b.edge(EdgeId(id))?;
            if before != after {
                diff.edges.push(Change { before, after });
            }
        }
        Ok(diff)
    }
}
impl Store {
    pub fn generation(&self) -> Result<u128> {
        Ok(self
            .db
            .begin_read()?
            .open_table(META)?
            .get("generation")?
            .map_or(0, |v| v.value()))
    }
    pub fn parents(&self, id: RevisionId) -> Result<Vec<RevisionId>> {
        parents(&self.db.begin_read()?, id)
    }
    pub fn merge_base(&self, left: RevisionId, right: RevisionId) -> Result<RevisionId> {
        common(&self.db.begin_read()?, left, right)
    }
}
impl View {
    pub fn common_base(self, other: &View) -> Result<View> {
        if self.graph_id() != other.graph_id() {
            return Err(Error::UnknownRevision);
        }
        let base = common(&self.read, self.revision(), other.revision())?;
        View::resolve(self.read, number(base)?, AsOf::Head, self.codec)
    }
}
fn parents(read: &ReadTransaction, id: RevisionId) -> Result<Vec<RevisionId>> {
    let r = number(id)?;
    let parent = read
        .open_table(HISTORY)?
        .get(r)?
        .ok_or(Error::UnknownRevision)?
        .value()
        .0;
    if r == 0 {
        return Ok(vec![]);
    }
    let mut parents = vec![rev(parent)];
    if let Some(other) = read.open_table(META)?.get(format!("merge/{r}").as_str())? {
        if other.value() >= id.0 {
            return Err(storage("invalid merge parent"));
        }
        parents.push(RevisionId(other.value()));
    }
    Ok(parents)
}
fn common(read: &ReadTransaction, left: RevisionId, right: RevisionId) -> Result<RevisionId> {
    // Propagate reachability from both heads in descending topological order.
    let mut pending = BTreeMap::from([(left, 1u8)]);
    *pending.entry(right).or_default() |= 2;
    let mut base = None;
    while let Some((id, mut flags)) = pending.pop_last() {
        if flags == 3 {
            if base.is_some() {
                return Err(Error::AmbiguousBase);
            }
            base = Some(id);
            flags |= 4;
        }
        for parent in parents(read, id)? {
            *pending.entry(parent).or_default() |= flags;
        }
    }
    base.ok_or(Error::UnknownRevision)
}
impl Store {
    pub fn branches(&self) -> Result<Vec<Branch>> {
        branches(&self.db.begin_read()?)
    }
}
fn branches(read: &ReadTransaction) -> Result<Vec<Branch>> {
    read.open_table(HEADS)?
        .iter()?
        .map(|entry| {
            let (name, id) = entry?;
            Ok(Branch {
                name: name.value().into(),
                head: rev(id.value()),
            })
        })
        .collect()
}
