//! Bounded breadth-first traversal over one immutable Tantu snapshot.
use core_storage::{Result, Snapshot, View};
use graph_model::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, Default)]
pub enum Direction {
    Incoming,
    #[default]
    Outgoing,
    Both,
}

#[derive(Default, Debug)]
pub struct Pattern {
    pub direction: Direction,
    pub kind: Option<String>,
    pub properties: BTreeMap<String, Value>,
    pub effective: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub nodes: Vec<NodeId>,
    /// Retain the original direction and evidence even for reversed walks.
    pub edges: Vec<Edge>,
}

impl Pattern {
    fn eligible(&self, facts: &Facts) -> bool {
        self.effective.is_none_or(|t| facts.validity.contains(t))
    }
    fn visible(&self, view: &View, id: NodeId) -> Result<bool> {
        Ok(view.node(id)?.is_some_and(|n| self.eligible(&n.facts)))
    }
    /// Match each edge and its opposite endpoint. The caller checks the start
    /// node. Resolve IDs first, then decode only as far as the caller consumes.
    pub fn matching<'a>(
        &'a self,
        view: &'a View,
        id: NodeId,
        nodes: &'a BTreeMap<String, Value>,
    ) -> Result<impl Iterator<Item = Result<(NodeId, Edge)>> + 'a> {
        let ids = match self.direction {
            Direction::Outgoing => view.outgoing_ids(id)?,
            Direction::Incoming => view.incoming_ids(id)?,
            Direction::Both => {
                let mut all = view.incoming_ids(id)?;
                all.extend(view.outgoing_ids(id)?);
                all.sort_unstable();
                all.dedup();
                all
            }
        };
        let resolve = move |key| -> Result<Option<(NodeId, Edge)>> {
            let edge = view.indexed_edge(key)?;
            if !self.eligible(&edge.facts)
                || self.kind.as_ref().is_some_and(|k| k != &edge.kind)
                || !matches_properties(&edge.facts, &self.properties)
            {
                return Ok(None);
            }
            let next = if edge.from == id { edge.to } else { edge.from };
            let matches = view
                .node(next)?
                .is_some_and(|n| self.eligible(&n.facts) && matches_properties(&n.facts, nodes));
            Ok(matches.then_some((next, edge)))
        };
        Ok(ids
            .into_iter()
            .filter_map(move |key| resolve(key).transpose()))
    }
    pub fn neighbors(&self, view: &View, id: NodeId) -> Result<Vec<(NodeId, Edge)>> {
        if !self.visible(view, id)? {
            return Ok(vec![]);
        }
        self.matching(view, id, &BTreeMap::new())?.collect()
    }
    pub fn common_neighbors(&self, view: &View, a: NodeId, b: NodeId) -> Result<BTreeSet<NodeId>> {
        let left: BTreeSet<_> = self
            .neighbors(view, a)?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        Ok(self
            .neighbors(view, b)?
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| left.contains(id))
            .collect())
    }
    /// One shortest path per reachable node, never revisiting the start.
    pub fn traverse(
        &self,
        view: &View,
        start: NodeId,
        hops: usize,
        limit: usize,
    ) -> Result<Vec<Path>> {
        self.traverse_filtered(view, start, hops, limit, &BTreeMap::new())
    }
    /// Every reached node must satisfy all equalities to be returned or expanded.
    pub fn traverse_filtered(
        &self,
        view: &View,
        start: NodeId,
        hops: usize,
        limit: usize,
        nodes: &BTreeMap<String, Value>,
    ) -> Result<Vec<Path>> {
        self.walk(view, start, hops, limit, None, nodes)
    }
    pub fn shortest_path(
        &self,
        view: &View,
        start: NodeId,
        end: NodeId,
        hops: usize,
    ) -> Result<Option<Path>> {
        Ok(self
            .walk(view, start, hops, 1, Some(end), &BTreeMap::new())?
            .pop())
    }
    fn walk(
        &self,
        view: &View,
        start: NodeId,
        hops: usize,
        limit: usize,
        end: Option<NodeId>,
        nodes: &BTreeMap<String, Value>,
    ) -> Result<Vec<Path>> {
        if limit == 0 || !self.visible(view, start)? {
            return Ok(vec![]);
        }
        let initial = Path {
            nodes: vec![start],
            edges: vec![],
        };
        if end == Some(start) {
            return Ok(vec![initial]);
        }
        let mut queue = VecDeque::from([initial]);
        let mut seen = BTreeSet::from([start]);
        let mut results = vec![];
        while let Some(path) = queue.pop_front() {
            if path.edges.len() >= hops {
                continue;
            }
            for entry in self.matching(view, *path.nodes.last().unwrap(), nodes)? {
                let (id, edge) = entry?;
                if !seen.insert(id) {
                    continue;
                }
                let mut next = path.clone();
                next.nodes.push(id);
                next.edges.push(edge);
                if end.is_none_or(|target| id == target) {
                    results.push(next.clone());
                    if results.len() == limit {
                        return Ok(results);
                    }
                }
                if next.edges.len() < hops {
                    queue.push_back(next);
                }
            }
        }
        Ok(results)
    }
}

fn matches_properties(facts: &Facts, filters: &BTreeMap<String, Value>) -> bool {
    filters
        .iter()
        .all(|(key, value)| facts.properties.get(key) == Some(value))
}
