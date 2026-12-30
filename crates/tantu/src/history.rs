use super::{Edge, EdgeId, Error, Graph, Instant, Node, NodeId, Result, RevisionId, check_name};
pub use core_storage::{AsOf, Branch, Change, Diff};
use core_storage::{GraphStore, Snapshot};
use graph_model::ChangesetId;
use std::collections::BTreeSet;
pub use versioning::Conflict;

/// A read-only snapshot. Drop the view when finished to release retained pages.
pub struct View(pub(crate) core_storage::View);

impl Graph {
    /// Pin the current state of main for repeated reads.
    pub fn view(&self) -> Result<View> {
        self.snapshot("main", AsOf::Head)
    }

    /// Pin a revision on the first-parent history of main.
    pub fn at(&self, revision: RevisionId) -> Result<View> {
        self.snapshot("main", AsOf::Revision(revision))
    }

    /// Latest first-parent commit on main recorded at or before this UTC
    /// Unix microsecond. Chain order breaks ties. Use at for exact identity.
    pub fn recorded_at(&self, time: Instant) -> Result<View> {
        self.snapshot("main", AsOf::Recorded(time))
    }

    /// Pin a named branch at its head, a first-parent revision or a recorded time.
    pub fn snapshot(&self, branch: &str, when: AsOf) -> Result<View> {
        check_name(branch)?;
        Ok(View(self.0.snapshot(branch, when)?))
    }

    /// Compare any two revisions in this graph, including separate branches.
    pub fn diff(&self, before: RevisionId, after: RevisionId) -> Result<Diff> {
        Ok(self.0.diff(before, after)?)
    }

    pub fn branches(&self) -> Result<Vec<Branch>> {
        Ok(self.0.branches()?)
    }

    /// Create a branch at an existing revision. The default branch remains main.
    pub fn fork(&self, name: &str, from: RevisionId) -> Result<Branch> {
        check_name(name)?;
        Ok(self.0.fork(name, from)?)
    }

    /// Preview a three-way merge. No changes are published until apply.
    pub fn preview_merge(&self, source: &str, target: &str) -> Result<Review<'_>> {
        check_name(source)?;
        check_name(target)?;
        Ok(Review {
            graph: self,
            plan: versioning::merge(&self.0, source, target)?,
        })
    }

    /// Preview the inverse of one revision against the current branch head.
    /// The revision must be on the target's first-parent history.
    pub fn preview_revert(&self, target: &str, revision: RevisionId) -> Result<Review<'_>> {
        check_name(target)?;
        Ok(Review {
            graph: self,
            plan: versioning::revert(&self.0, target, ChangesetId(revision.0))?,
        })
    }
}

impl View {
    pub fn revision(&self) -> RevisionId {
        self.0.revision()
    }

    pub fn recorded_time(&self) -> Result<Instant> {
        Ok(self.0.recorded_time()?)
    }

    /// First-parent revisions from the initial revision through this snapshot.
    pub fn history(&self) -> Vec<RevisionId> {
        self.0.history()
    }

    pub fn get_node(&self, id: NodeId) -> Result<Option<Node>> {
        Ok(self.0.node(id)?)
    }

    pub fn get_edge(&self, id: EdgeId) -> Result<Option<Edge>> {
        Ok(self.0.edge(id)?)
    }

    /// Distinct outgoing targets sorted by node ID, across all effective dates.
    pub fn neighbors(&self, id: NodeId, kind: &str) -> Result<Vec<NodeId>> {
        check_name(kind)?;
        self.get_node(id)?.ok_or(Error::Missing(id.into()))?;
        Ok(self
            .0
            .outgoing(id)?
            .into_iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.to)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect())
    }
}

/// Immutable preview bound to its originating graph. Drop to reject.
#[must_use]
pub struct Review<'a> {
    graph: &'a Graph,
    plan: versioning::Plan,
}

impl Review<'_> {
    /// Merge source and expected head. A revert has no source branch.
    pub fn source(&self) -> Option<&Branch> {
        self.plan.source()
    }
    pub fn target(&self) -> &Branch {
        self.plan.target()
    }
    /// Common ancestor for a merge or the revision being reversed for a revert.
    pub fn base(&self) -> RevisionId {
        self.plan.base()
    }
    pub fn changes(&self) -> &Diff {
        self.plan.changes()
    }
    pub fn conflicts(&self) -> &[Conflict] {
        self.plan.conflicts()
    }

    /// Append a revision only if there are no conflicts and the reviewed
    /// heads still match. A stale plan requires a fresh preview.
    pub fn apply(self) -> Result<RevisionId> {
        Ok(self.plan.apply(&self.graph.0)?)
    }
}
