//! First storage contract. Each handle is scoped to one graph file.
use graph_model::*;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Branch {
    pub name: String,
    pub head: RevisionId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsOf {
    Head,
    /// Must be reachable from the selected branch.
    Revision(RevisionId),
    /// Latest first-parent commit at or before this time, breaking ties by chain order.
    Recorded(Instant),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    BranchExists,
    UnknownBranch,
    UnknownRevision,
    RescanRequired,
    StaleCheckpoint,
    UniqueViolation,
    InvalidIndex,
    InvalidSelection,
    ImportConflict,
    ForgottenSource,
    AmbiguousBase,
    Conflicts,
    DanglingEdge(EdgeId),
    StaleHead {
        expected: RevisionId,
        actual: RevisionId,
    },
    Storage(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Snapshot {
    fn revision(&self) -> RevisionId;
    fn node(&self, id: NodeId) -> Result<Option<Node>>;
    fn edge(&self, id: EdgeId) -> Result<Option<Edge>>;
    /// Return all incoming edges in ascending ID order, including past effective intervals.
    fn incoming(&self, target: NodeId) -> Result<Vec<Edge>>;
}

pub enum Mutation {
    PutNode(Node),
    PutEdge(Edge),
    DeleteNode(NodeId),
    DeleteEdge(EdgeId),
}

pub trait Transaction: Sized {
    fn stage(&mut self, mutation: Mutation) -> Result<()>;
    /// Recheck the expected head and validate all endpoints in the final state.
    /// Publish all changes durably or none. Dropping before commit aborts.
    fn commit(self) -> Result<RevisionId>;
    fn abort(self) {
        drop(self);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Change<T> {
    pub before: Option<T>,
    pub after: Option<T>,
}

/// One entry per changed ID in ascending order. None on a side denotes absence.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Diff {
    pub nodes: Vec<Change<Node>>,
    pub edges: Vec<Change<Edge>>,
}

pub trait GraphStore {
    type Read<'a>: Snapshot
    where
        Self: 'a;
    type Write<'a>: Transaction
    where
        Self: 'a;
    fn graph_id(&self) -> GraphId;
    fn fork(&self, name: &str, from: RevisionId) -> Result<Branch>;
    /// Resolve once. Later commits must not affect the returned snapshot.
    fn snapshot(&self, branch: &str, as_of: AsOf) -> Result<Self::Read<'_>>;
    fn begin(&self, branch: &str, expected: RevisionId) -> Result<Self::Write<'_>>;
    fn diff(&self, before: RevisionId, after: RevisionId) -> Result<Diff>;
}

mod store;
pub use store::index::*;
pub use store::rewrite::PurgePlan;
pub use store::{Store, View, Write, feed::*, imports::*};
