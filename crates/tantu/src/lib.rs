//! Local, versioned graphs for Rust. Each standalone edit commits to main.
//! Use [Graph::write] to publish multiple changes together.
//!
//! ```
//! use tantu::{Graph, Result};
//! # fn main() -> Result<()> {
//! let path = "contacts.graph";
//! # let dir = tempfile::tempdir().unwrap();
//! # let path = dir.path().join(path);
//! let db = Graph::open_or_create(path)?;
//! let (person, company) = db.write(|tx| {
//!     let p = tx.node("Person", [("name", "Mira")])?;
//!     let c = tx.node("Company", [("name", "Cedar")])?;
//!     tx.connect(p, "WORKS_AT", c)?;
//!     Ok((p, c))
//! })?;
//! assert_eq!(db.neighbors(person, "WORKS_AT")?, vec![company]);
//! # Ok(())
//! # }
//! ```
mod history;
mod traversal;
pub use core_storage::{Entity, Error as StorageError};
use core_storage::{GraphStore, Mutation, Store, Transaction, Write};
pub use graph_model::{
    Edge, EdgeId, Evidence, Facts, GraphId, Instant, Node, NodeId, RevisionId, Validity, Value,
};
pub use history::{AsOf, Branch, Change, Conflict, Diff, Review, View};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;
pub use traversal::{Direction, GraphPath, Matches, Query};

/// Use an empty map for a node without properties.
pub type Properties = BTreeMap<String, Value>;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    Missing(Entity),
    InvalidName,
    DuplicateProperty,
    File(ErrorKind),
    Storage(StorageError),
    IdGeneration,
    Aborted,
}

impl From<StorageError> for Error {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(id) => write!(f, "Missing {id:?}"),
            Self::InvalidName => {
                f.write_str("A branch, label, relationship type or property name cannot be blank")
            }
            Self::DuplicateProperty => f.write_str("Duplicate property key"),
            Self::File(kind) => write!(f, "Graph file error ({kind})"),
            Self::Storage(StorageError::Storage(_)) => {
                f.write_str("Graph storage operation failed")
            }
            Self::Storage(error) => write!(f, "Graph operation failed ({error:?})"),
            Self::IdGeneration => f.write_str("Cannot generate an identifier"),
            Self::Aborted => f.write_str("A previous operation failed in this transaction"),
        }
    }
}

impl std::error::Error for Error {}

/// One local graph. Reads use the latest committed state of main.
pub struct Graph(Store);

impl Graph {
    /// Create a new graph exclusively. Existing files are never replaced.
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if exists(path)? {
            return Err(Error::File(ErrorKind::AlreadyExists));
        }
        Ok(Self(Store::create(path)?))
    }

    /// Open an existing graph without creating a missing file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !exists(path)? {
            return Err(Error::File(ErrorKind::NotFound));
        }
        Ok(Self(Store::open(path)?))
    }

    /// Only create on a confirmed missing path. A racing creator may return
    /// an error while the winning process is initializing the file.
    pub fn open_or_create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if exists(path)? {
            Ok(Self(Store::open(path)?))
        } else {
            Ok(Self(Store::create(path)?))
        }
    }

    /// Create a protected graph using an application-supplied key.
    /// Protection covers record contents. Topology and metadata remain visible.
    pub fn create_with_key(path: impl AsRef<Path>, key: &[u8; 32]) -> Result<Self> {
        Ok(Self(Store::create_with_key(path, Some(key))?))
    }

    /// Open a graph created with the same key.
    pub fn open_with_key(path: impl AsRef<Path>, key: &[u8; 32]) -> Result<Self> {
        Ok(Self(Store::open_with_key(path, Some(key))?))
    }

    pub fn id(&self) -> GraphId {
        self.0.graph_id()
    }

    pub fn revision(&self) -> Result<RevisionId> {
        Ok(self.view()?.revision())
    }

    pub fn get_node(&self, id: NodeId) -> Result<Option<Node>> {
        self.view()?.get_node(id)
    }

    pub fn get_edge(&self, id: EdgeId) -> Result<Option<Edge>> {
        self.view()?.get_edge(id)
    }

    /// Distinct outgoing targets sorted by ID. Includes all effective intervals.
    /// An absent start node is an error. Collects the full outgoing adjacency.
    pub fn neighbors(&self, id: NodeId, kind: &str) -> Result<Vec<NodeId>> {
        self.view()?.neighbors(id, kind)
    }

    /// Execute once against a pinned head. Errors abort all staged operations.
    /// A concurrent commit returns StorageError::StaleHead without replaying the closure.
    pub fn write<T>(&self, edit: impl FnOnce(&mut Batch<'_>) -> Result<T>) -> Result<T> {
        self.write_on("main", edit)
    }

    /// Commit once to a named branch. Return a stale-head error if it moves.
    pub fn write_on<T>(
        &self,
        branch: &str,
        edit: impl FnOnce(&mut Batch<'_>) -> Result<T>,
    ) -> Result<T> {
        check_name(branch)?;
        let mut batch = Batch {
            inner: self.0.begin_head(branch)?,
            dirty: false,
            failed: false,
        };
        let result = edit(&mut batch)?;
        if batch.failed {
            return Err(Error::Aborted);
        }
        if batch.dirty {
            batch.inner.commit()?;
        }
        Ok(result)
    }

    /// Create a new node. Equal labels or names do not imply shared identity.
    pub fn node<K: Into<String>, V: Into<Value>>(
        &self,
        label: &str,
        properties: impl IntoIterator<Item = (K, V)>,
    ) -> Result<NodeId> {
        self.write(|tx| tx.node(label, properties))
    }

    pub fn connect(&self, from: NodeId, kind: &str, to: NodeId) -> Result<EdgeId> {
        self.write(|tx| tx.connect(from, kind, to))
    }

    /// Patch one property on a node or edge, preserving other facts.
    pub fn set(&self, id: impl Into<Entity>, key: &str, value: impl Into<Value>) -> Result<()> {
        self.write(|tx| tx.set(id, key, value))
    }

    /// Set the half-open effective interval without changing other facts.
    pub fn set_validity(&self, id: impl Into<Entity>, validity: Validity) -> Result<()> {
        self.write(|tx| tx.set_validity(id, validity))
    }

    /// Return the old value, or None without a commit if the key was absent.
    pub fn remove(&self, id: impl Into<Entity>, key: &str) -> Result<Option<Value>> {
        self.write(|tx| tx.remove(id, key))
    }

    /// Delete one node or edge. Remove incident edges in the same batch first.
    pub fn delete(&self, id: impl Into<Entity>) -> Result<()> {
        self.write(|tx| tx.delete(id))
    }
}

fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::File(e.kind())),
    }
}

fn check_name(s: &str) -> Result<()> {
    if s.trim().is_empty() {
        return Err(Error::InvalidName);
    }
    Ok(())
}

fn next_id() -> Result<u128> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::IdGeneration)?;
    Ok(u128::from_le_bytes(bytes))
}

/// A write batch owned by [Graph::write]. Staged reads include edits and deletions.
pub struct Batch<'a> {
    inner: Write<'a>,
    dirty: bool,
    failed: bool,
}

impl Batch<'_> {
    // Poison on any error, even if a caller discards the operation's Result.
    fn run<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.failed {
            return Err(Error::Aborted);
        }
        self.failed = true;
        let result = f(self)?;
        self.failed = false;
        Ok(result)
    }

    pub fn get_node(&mut self, id: NodeId) -> Result<Option<Node>> {
        self.run(|tx| Ok(tx.inner.node(id)?))
    }

    pub fn get_edge(&mut self, id: EdgeId) -> Result<Option<Edge>> {
        self.run(|tx| Ok(tx.inner.edge(id)?))
    }

    pub fn node<K: Into<String>, V: Into<Value>>(
        &mut self,
        label: &str,
        properties: impl IntoIterator<Item = (K, V)>,
    ) -> Result<NodeId> {
        self.run(|tx| {
            check_name(label)?;
            let mut facts = Facts::default();
            for (key, value) in properties {
                let key = key.into();
                check_name(&key)?;
                if facts.properties.insert(key, value.into()).is_some() {
                    return Err(Error::DuplicateProperty);
                }
            }
            let id = NodeId(next_id()?);
            tx.inner.insert_new(Mutation::PutNode(Node {
                id,
                labels: [label.to_owned()].into(),
                facts,
            }))?;
            tx.dirty = true;
            Ok(id)
        })
    }

    pub fn connect(&mut self, from: NodeId, kind: &str, to: NodeId) -> Result<EdgeId> {
        self.run(|tx| {
            check_name(kind)?;
            for id in [from, to] {
                tx.inner.node(id)?.ok_or(Error::Missing(id.into()))?;
            }
            let id = EdgeId(next_id()?);
            tx.inner.insert_new(Mutation::PutEdge(Edge {
                id,
                from,
                to,
                kind: kind.into(),
                facts: Facts::default(),
            }))?;
            tx.dirty = true;
            Ok(id)
        })
    }

    pub fn set(&mut self, id: impl Into<Entity>, key: &str, value: impl Into<Value>) -> Result<()> {
        self.patch(id.into(), key, Some(value.into()))?;
        Ok(())
    }

    pub fn remove(&mut self, id: impl Into<Entity>, key: &str) -> Result<Option<Value>> {
        self.patch(id.into(), key, None)
    }

    pub fn set_validity(&mut self, id: impl Into<Entity>, validity: Validity) -> Result<()> {
        self.edit_facts(id.into(), |facts| {
            let changed = facts.validity != validity;
            facts.validity = validity;
            Ok(((), changed))
        })
    }

    fn patch(&mut self, id: Entity, key: &str, value: Option<Value>) -> Result<Option<Value>> {
        self.edit_facts(id, |facts| {
            check_name(key)?;
            let properties = &mut facts.properties;
            if properties.get(key) == value.as_ref() {
                return Ok((value, false));
            }
            let old = match value {
                Some(v) => properties.insert(key.to_owned(), v),
                None => properties.remove(key),
            };
            Ok((old, true))
        })
    }

    fn edit_facts<T>(
        &mut self,
        id: Entity,
        edit: impl FnOnce(&mut Facts) -> Result<(T, bool)>,
    ) -> Result<T> {
        self.run(|tx| {
            let mut mutation = match id {
                Entity::Node(n) => Mutation::PutNode(tx.inner.node(n)?.ok_or(Error::Missing(id))?),
                Entity::Edge(e) => Mutation::PutEdge(tx.inner.edge(e)?.ok_or(Error::Missing(id))?),
            };
            let facts = match &mut mutation {
                Mutation::PutNode(n) => &mut n.facts,
                Mutation::PutEdge(e) => &mut e.facts,
                _ => unreachable!(),
            };
            let (result, changed) = edit(facts)?;
            if changed {
                tx.inner.stage(mutation)?;
                tx.dirty = true;
            }
            Ok(result)
        })
    }

    pub fn delete(&mut self, id: impl Into<Entity>) -> Result<()> {
        self.run(|tx| {
            let id = id.into();
            let delete = match id {
                Entity::Node(n) => {
                    tx.inner.node(n)?.ok_or(Error::Missing(id))?;
                    Mutation::DeleteNode(n)
                }
                Entity::Edge(e) => {
                    tx.inner.edge(e)?.ok_or(Error::Missing(id))?;
                    Mutation::DeleteEdge(e)
                }
            };
            tx.inner.stage(delete)?;
            tx.dirty = true;
            Ok(())
        })
    }
}
