use super::{Edge, Error, Graph, NodeId, Properties, Result, Value, check_name};
use super::{Instant, View};
use query::Pattern;
pub use query::{Direction, Path as GraphPath};
use std::collections::BTreeSet;

/// Results in deterministic discovery order. The hop count defines the
/// search radius. Only an extra match inside that radius sets `truncated`.
#[derive(Debug, PartialEq, Eq)]
pub struct Matches<T> {
    pub items: Vec<T>,
    pub truncated: bool,
}

impl Graph {
    /// Follow outgoing edges of this type by default. Each execution reads
    /// one snapshot of main, even when another handle writes concurrently.
    ///
    /// ```
    /// use tantu::{Direction, Graph, Properties, Result};
    /// # fn main() -> Result<()> {
    /// # let dir = tempfile::tempdir().unwrap();
    /// # let db = Graph::create(dir.path().join("deps.graph"))?;
    /// let lib = db.node("Library", Properties::new())?;
    /// let api = db.node("Service", [("active", true)])?;
    /// let web = db.node("Service", [("active", true)])?;
    /// db.connect(api, "DEPENDS_ON", lib)?;
    /// db.connect(web, "DEPENDS_ON", api)?;
    /// let affected = db.query(lib, "DEPENDS_ON")
    ///     .direction(Direction::Incoming)
    ///     .node_property("active", true)
    ///     .traverse(2, 100)?;
    /// assert_eq!(affected.items[1].nodes, [lib, api, web]);
    /// assert!(!affected.truncated);
    /// # Ok(())
    /// # }
    /// ```
    pub fn query(&self, start: NodeId, kind: &str) -> Query<'_> {
        Query::new(Source::Live(self), start, kind)
    }
}

impl View {
    /// Run every execution against this pinned revision.
    pub fn query(&self, start: NodeId, kind: &str) -> Query<'_> {
        Query::new(Source::Pinned(self), start, kind)
    }
}

enum Source<'a> {
    Live(&'a Graph),
    Pinned(&'a View),
}

impl<'a> Query<'a> {
    fn new(source: Source<'a>, start: NodeId, kind: &str) -> Self {
        Query {
            source,
            start,
            pattern: Pattern {
                kind: Some(kind.to_owned()),
                ..Pattern::default()
            },
            nodes: Properties::new(),
        }
    }
}

/// All filters must match at each hop. Repeating a key replaces its value.
/// Equality includes the value type. Missing properties never match.
#[must_use]
pub struct Query<'a> {
    source: Source<'a>,
    start: NodeId,
    pattern: Pattern,
    nodes: Properties,
}

impl Query<'_> {
    /// Filter the start, every edge and every endpoint by their half-open
    /// validity intervals within the selected revision.
    pub fn effective_at(mut self, time: Instant) -> Self {
        self.pattern.effective = Some(time);
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.pattern.direction = direction;
        self
    }

    /// Require this property on every edge followed.
    pub fn edge_property(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.pattern.properties.insert(key.into(), value.into());
        self
    }

    /// Require this property on each reached node. A mismatch prunes the
    /// path. The starting node itself need not satisfy the filter.
    pub fn node_property(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.nodes.insert(key.into(), value.into());
        self
    }

    fn execute<T>(
        &self,
        read: impl FnOnce(&core_storage::View) -> Result<Matches<T>>,
    ) -> Result<Matches<T>> {
        if let Some(kind) = &self.pattern.kind {
            check_name(kind)?;
        }
        for key in self.nodes.keys().chain(self.pattern.properties.keys()) {
            check_name(key)?;
        }
        let current;
        let view = match self.source {
            Source::Live(graph) => {
                current = graph.view()?;
                &current
            }
            Source::Pinned(view) => view,
        };
        let start = view
            .get_node(self.start)?
            .ok_or(Error::Missing(self.start.into()))?;
        if self
            .pattern
            .effective
            .is_some_and(|time| !start.facts.validity.contains(time))
        {
            return Ok(Matches {
                items: Vec::new(),
                truncated: false,
            });
        }
        read(&view.0)
    }

    /// Direct edges in ascending edge ID order. Preserve parallel edges
    /// and stored orientation. A self-loop appears once even in Both mode.
    pub fn edges(&self, limit: usize) -> Result<Matches<Edge>> {
        self.direct(limit, |_, edge| Some(edge))
    }

    /// Distinct one-hop endpoints in first matching edge ID order.
    /// A self-loop includes the starting node once.
    pub fn neighbors(&self, limit: usize) -> Result<Matches<NodeId>> {
        let mut seen = BTreeSet::new();
        self.direct(limit, |id, _| seen.insert(id).then_some(id))
    }

    fn direct<T>(
        &self,
        limit: usize,
        mut select: impl FnMut(NodeId, Edge) -> Option<T>,
    ) -> Result<Matches<T>> {
        self.execute(|view| {
            let mut items = Vec::new();
            for entry in self.pattern.matching(view, self.start, &self.nodes)? {
                let (id, edge) = entry?;
                if let Some(item) = select(id, edge) {
                    if items.len() == limit {
                        return Ok(Matches {
                            items,
                            truncated: true,
                        });
                    }
                    items.push(item);
                }
            }
            Ok(Matches {
                items,
                truncated: false,
            })
        })
    }

    /// Breadth-first, one shortest path per destination excluding the start.
    /// Ties follow edge ID order at each expansion. Zero hops yields no paths.
    /// Limits bound results, not the index scan for each expanded node.
    pub fn traverse(&self, hops: usize, limit: usize) -> Result<Matches<GraphPath>> {
        self.execute(|view| {
            let mut items = self.pattern.traverse_filtered(
                view,
                self.start,
                hops,
                limit.saturating_add(1),
                &self.nodes,
            )?;
            let truncated = items.len() > limit;
            items.truncate(limit);
            Ok(Matches { items, truncated })
        })
    }
}
