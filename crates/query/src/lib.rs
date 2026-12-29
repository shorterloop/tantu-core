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
    fn adjacent(&self, view: &View, id: NodeId) -> Result<Vec<(NodeId, Edge)>> {
        let mut edges = match self.direction {
            Direction::Outgoing => view.outgoing(id)?,
            Direction::Incoming => view.incoming(id)?,
            Direction::Both => {
                let mut all = view.incoming(id)?;
                all.extend(view.outgoing(id)?);
                all.sort_by_key(|e| e.id);
                all.dedup_by_key(|e| e.id);
                all
            }
        };
        edges.retain(|e| {
            self.eligible(&e.facts)
                && self.kind.as_ref().is_none_or(|k| k == &e.kind)
                && self
                    .properties
                    .iter()
                    .all(|(k, v)| e.facts.properties.get(k) == Some(v))
        });
        let mut result = vec![];
        for edge in edges {
            let next = if edge.from == id { edge.to } else { edge.from };
            if self.visible(view, next)? {
                result.push((next, edge));
            }
        }
        Ok(result)
    }
    pub fn neighbors(&self, view: &View, id: NodeId) -> Result<Vec<(NodeId, Edge)>> {
        if !self.visible(view, id)? {
            return Ok(vec![]);
        }
        self.adjacent(view, id)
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
        self.walk(view, start, hops, limit, None)
    }
    pub fn shortest_path(
        &self,
        view: &View,
        start: NodeId,
        end: NodeId,
        hops: usize,
    ) -> Result<Option<Path>> {
        Ok(self.walk(view, start, hops, 1, Some(end))?.pop())
    }
    fn walk(
        &self,
        view: &View,
        start: NodeId,
        hops: usize,
        limit: usize,
        end: Option<NodeId>,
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
            for (id, edge) in self.adjacent(view, *path.nodes.last().unwrap())? {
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
