//! Pull subscriptions replay one complete commit at a time, then tail the same log.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    graph: GraphId,
    branch: String,
    generation: u128,
    revision: RevisionId,
}
impl Cursor {
    pub fn revision(&self) -> RevisionId {
        self.revision
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entity {
    Node(NodeId),
    Edge(EdgeId),
}

impl From<NodeId> for Entity {
    fn from(id: NodeId) -> Self {
        Self::Node(id)
    }
}

impl From<EdgeId> for Entity {
    fn from(id: EdgeId) -> Self {
        Self::Edge(id)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Create,
    Update,
    Delete,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub graph: GraphId,
    pub revision: RevisionId,
    pub changeset: ChangesetId,
    pub entity: Entity,
    pub operation: Operation,
    pub properties: BTreeSet<String>,
}
#[derive(Default, Clone, Debug)]
pub struct Filter {
    /// Match the old or the new label (relationship kind for edges).
    pub label: Option<String>,
    pub property: Option<String>,
    pub operation: Option<Operation>,
    pub edges: Option<bool>,
}
#[derive(Clone, Debug)]
pub struct Batch {
    pub events: Vec<Event>,
    start: Cursor,
    end: Cursor,
}
impl Batch {
    pub fn cursor(&self) -> &Cursor {
        &self.end
    }
}

pub(super) fn generation(read: &ReadTransaction) -> Result<u128> {
    Ok(read
        .open_table(META)?
        .get("generation")?
        .map_or(0, |v| v.value()))
}
fn checkpoint_key(branch: &str, consumer: u128) -> String {
    format!("checkpoint/{consumer}/{branch}")
}
pub(super) struct Checkpoint {
    key: String,
    from: u128,
    to: u128,
}
impl Checkpoint {
    pub(super) fn save(self, table: &mut redb::Table<'_, &str, u128>) -> Result<()> {
        if table.get(self.key.as_str())?.map_or(0, |v| v.value()) != self.from {
            return Err(Error::StaleCheckpoint);
        }
        table.insert(self.key.as_str(), self.to)?;
        Ok(())
    }
}
impl Write<'_> {
    /// Atomically advance this consumer with staged findings. Use a distinct consumer per filter.
    pub fn acknowledge(&mut self, consumer: u128, batch: &Batch) -> Result<()> {
        if self.checkpoint.is_some() {
            return Err(Error::StaleCheckpoint);
        }
        let cursor = batch.cursor();
        if self.branch != cursor.branch
            || self.store.graph_id() != cursor.graph
            || generation(&self.base.read)? != cursor.generation
            || !self.base.includes(number(cursor.revision)?)
        {
            return Err(Error::RescanRequired);
        }
        self.checkpoint = Some(Checkpoint {
            key: checkpoint_key(&self.branch, consumer),
            from: batch.start.revision.0,
            to: cursor.revision.0,
        });
        Ok(())
    }
}
impl Store {
    /// Consumer IDs are host-assigned. After offline rewrite a new consumer starts at genesis.
    pub fn checkpoint(&self, branch: &str, consumer: u128) -> Result<Cursor> {
        let view = self.snapshot(branch, AsOf::Head)?;
        let key = checkpoint_key(branch, consumer);
        let revision = RevisionId(
            view.read
                .open_table(META)?
                .get(key.as_str())?
                .map_or(0, |v| v.value()),
        );
        Ok(Cursor {
            graph: self.graph_id(),
            branch: branch.into(),
            generation: generation(&view.read)?,
            revision,
        })
    }

    /// A missing batch means caught up. A batch with no matches still advances replay.
    pub fn changes_since(&self, start: &Cursor, filter: &Filter) -> Result<Option<Batch>> {
        if start.graph != self.graph_id() {
            return Err(Error::RescanRequired);
        }
        let view = self.snapshot(&start.branch, AsOf::Head)?;
        if generation(&view.read)? != start.generation {
            return Err(Error::RescanRequired);
        }
        let index = view
            .lineage
            .iter()
            .position(|&n| rev(n) == start.revision)
            .ok_or(Error::RescanRequired)?;
        if index == 0 {
            return Ok(None);
        }
        let revision = rev(view.lineage[index - 1]);
        let diff = self.diff(start.revision, revision)?;
        let mut events = vec![];
        let mut collect =
            |entity: Entity, old: Option<&Facts>, new: Option<&Facts>, label_matches: bool| {
                let operation = match (old, new) {
                    (None, Some(_)) => Operation::Create,
                    (Some(_), None) => Operation::Delete,
                    _ => Operation::Update,
                };
                if !label_matches
                    || filter
                        .edges
                        .is_some_and(|e| e != matches!(entity, Entity::Edge(_)))
                    || filter.operation.is_some_and(|op| op != operation)
                {
                    return;
                }
                let properties: BTreeSet<_> = old
                    .into_iter()
                    .chain(new)
                    .flat_map(|f| f.properties.keys())
                    .filter(|key| {
                        old.and_then(|f| f.properties.get(*key))
                            != new.and_then(|f| f.properties.get(*key))
                    })
                    .cloned()
                    .collect();
                if filter
                    .property
                    .as_ref()
                    .is_some_and(|name| !properties.contains(name))
                {
                    return;
                }
                events.push(Event {
                    graph: start.graph,
                    revision,
                    changeset: ChangesetId(revision.0),
                    entity,
                    operation,
                    properties,
                });
            };
        for Change { before, after } in &diff.nodes {
            let node = before.as_ref().or(after.as_ref()).expect("nonempty change");
            collect(
                Entity::Node(node.id),
                before.as_ref().map(|n| &n.facts),
                after.as_ref().map(|n| &n.facts),
                filter
                    .label
                    .as_ref()
                    .is_none_or(|l| before.iter().chain(after).any(|n| n.labels.contains(l))),
            );
        }
        for Change { before, after } in &diff.edges {
            let edge = before.as_ref().or(after.as_ref()).expect("nonempty change");
            collect(
                Entity::Edge(edge.id),
                before.as_ref().map(|n| &n.facts),
                after.as_ref().map(|n| &n.facts),
                filter
                    .label
                    .as_ref()
                    .is_none_or(|l| before.iter().chain(after).any(|n| &n.kind == l)),
            );
        }
        Ok(Some(Batch {
            start: start.clone(),
            end: Cursor {
                revision,
                ..start.clone()
            },
            events,
        }))
    }

    pub fn subscribe(&self, cursor: Cursor, filter: Filter) -> Subscription<'_> {
        Subscription {
            store: self,
            cursor,
            filter,
        }
    }
}

pub struct Subscription<'a> {
    store: &'a Store,
    cursor: Cursor,
    filter: Filter,
}
impl Subscription<'_> {
    /// Tail across processes without a background service. Resume a durable consumer
    /// from Store::checkpoint after restart or processing failure.
    pub fn poll(&mut self, timeout: std::time::Duration) -> Result<Option<Batch>> {
        let start = std::time::Instant::now();
        loop {
            if let Some(batch) = self.store.changes_since(&self.cursor, &self.filter)? {
                self.cursor = batch.end.clone();
                return Ok(Some(batch));
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(None);
            }
            std::thread::sleep(left.min(std::time::Duration::from_millis(25)));
        }
    }
}
