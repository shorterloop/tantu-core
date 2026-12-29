//! Reviewed graph changes. Plans are immutable and always recheck both heads.
use core_storage::*;
use graph_model::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub entity: Entity,
    pub field: String,
}
pub struct Plan {
    graph: GraphId,
    generation: u128,
    full: bool,
    source: Option<Branch>,
    target: Branch,
    base: RevisionId,
    changes: Diff,
    conflicts: Vec<Conflict>,
}
impl Plan {
    pub fn source(&self) -> Option<&Branch> {
        self.source.as_ref()
    }
    pub fn target(&self) -> &Branch {
        &self.target
    }
    pub fn base(&self) -> RevisionId {
        self.base
    }
    pub fn changes(&self) -> &Diff {
        &self.changes
    }
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }
    fn prepare<'a>(&self, db: &'a Store) -> Result<Write<'a>> {
        if self.graph != db.graph_id() || self.generation != db.generation()? {
            return Err(Error::RescanRequired);
        }
        let mut tx = db.begin(&self.target.name, self.target.head)?;
        if let Some(source) = &self.source {
            tx.guard_source(source.clone(), self.full);
        }
        for change in &self.changes.nodes {
            tx.stage(match &change.after {
                Some(n) => Mutation::PutNode(n.clone()),
                None => Mutation::DeleteNode(change.before.as_ref().unwrap().id),
            })?;
        }
        for change in &self.changes.edges {
            tx.stage(match &change.after {
                Some(e) => Mutation::PutEdge(e.clone()),
                None => Mutation::DeleteEdge(change.before.as_ref().unwrap().id),
            })?;
        }
        Ok(tx)
    }
    pub fn apply(&self, db: &Store) -> Result<RevisionId> {
        if !self.conflicts.is_empty() {
            return Err(Error::Conflicts);
        }
        self.prepare(db)?.commit()
    }
}

/// Carry one field through a three-way comparison. Conflicts preserve the target in preview.
fn pick<T: Clone + Eq>(
    base: &T,
    source: &T,
    target: &T,
    entity: Entity,
    field: &str,
    errors: &mut Vec<Conflict>,
) -> T {
    if target == base {
        return source.clone();
    }
    if source != base && source != target {
        errors.push(Conflict {
            entity,
            field: field.into(),
        });
    }
    target.clone()
}
fn facts(b: &Facts, s: &Facts, t: &Facts, id: Entity, errors: &mut Vec<Conflict>) -> Facts {
    let mut properties = BTreeMap::new();
    for k in b
        .properties
        .keys()
        .chain(s.properties.keys())
        .chain(t.properties.keys())
        .collect::<BTreeSet<_>>()
    {
        if let Some(v) = pick(
            &b.properties.get(k),
            &s.properties.get(k),
            &t.properties.get(k),
            id,
            &format!("property/{k}"),
            errors,
        ) {
            properties.insert(k.clone(), v.clone());
        }
    }
    Facts {
        properties,
        validity: pick(
            &b.validity,
            &s.validity,
            &t.validity,
            id,
            "validity",
            errors,
        ),
        evidence: pick(
            &b.evidence,
            &s.evidence,
            &t.evidence,
            id,
            "evidence",
            errors,
        ),
    }
}
trait Record: Clone + Eq {
    fn entity(&self) -> Entity;
    fn combine(b: &Self, s: &Self, t: &Self, errors: &mut Vec<Conflict>) -> Self;
}
impl Record for Node {
    fn entity(&self) -> Entity {
        Entity::Node(self.id)
    }
    fn combine(b: &Self, s: &Self, t: &Self, errors: &mut Vec<Conflict>) -> Self {
        let id = b.entity();
        let mut labels = t.labels.clone();
        for name in b.labels.symmetric_difference(&s.labels) {
            if s.labels.contains(name) {
                labels.insert(name.clone());
            } else {
                labels.remove(name);
            }
        }
        Node {
            id: b.id,
            labels,
            facts: facts(&b.facts, &s.facts, &t.facts, id, errors),
        }
    }
}
impl Record for Edge {
    fn entity(&self) -> Entity {
        Entity::Edge(self.id)
    }
    fn combine(b: &Self, s: &Self, t: &Self, errors: &mut Vec<Conflict>) -> Self {
        let id = b.entity();
        Edge {
            id: b.id,
            from: pick(&b.from, &s.from, &t.from, id, "from", errors),
            to: pick(&b.to, &s.to, &t.to, id, "to", errors),
            kind: pick(&b.kind, &s.kind, &t.kind, id, "kind", errors),
            facts: facts(&b.facts, &s.facts, &t.facts, id, errors),
        }
    }
}
fn entity<T: Record>(change: &Change<T>) -> Entity {
    change
        .before
        .as_ref()
        .or(change.after.as_ref())
        .unwrap()
        .entity()
}
fn reconcile<T: Record>(
    source: Vec<Change<T>>,
    target: Vec<Change<T>>,
    errors: &mut Vec<Conflict>,
) -> Vec<Change<T>> {
    let mut other: BTreeMap<_, _> = target.into_iter().map(|c| (entity(&c), c.after)).collect();
    source
        .into_iter()
        .filter_map(|change| {
            let id = entity(&change);
            let Some(current) = other.remove(&id) else {
                return Some(change);
            };
            if change.after == current {
                return None;
            }
            let after = match (&change.before, &change.after, &current) {
                (Some(b), Some(s), Some(t)) => Some(T::combine(b, s, t, errors)),
                _ => {
                    errors.push(Conflict {
                        entity: id,
                        field: if change.before.is_none() {
                            "concurrent-create"
                        } else {
                            "delete-edit"
                        }
                        .into(),
                    });
                    return None;
                }
            };
            (current != after).then_some(Change {
                before: current,
                after,
            })
        })
        .collect()
}
fn branch(db: &Store, name: &str) -> Result<Branch> {
    Ok(Branch {
        name: name.into(),
        head: db.snapshot(name, AsOf::Head)?.revision(),
    })
}
pub fn merge(db: &Store, source: &str, target: &str) -> Result<Plan> {
    if source == target {
        return Err(Error::Conflicts);
    }
    let source = branch(db, source)?;
    let target = branch(db, target)?;
    let base = db.merge_base(source.head, target.head)?;
    let diff = db.diff(base, source.head)?;
    review(db, Some(source), target, base, diff, None)
}
fn review(
    db: &Store,
    source: Option<Branch>,
    target: Branch,
    base: RevisionId,
    mut diff: Diff,
    selection: Option<&BTreeSet<Entity>>,
) -> Result<Plan> {
    if let Some(ids) = selection {
        diff.nodes.retain(|c| ids.contains(&entity(c)));
        diff.edges.retain(|c| ids.contains(&entity(c)));
        if ids.is_empty() || diff.nodes.len() + diff.edges.len() != ids.len() {
            return Err(Error::InvalidSelection);
        }
    }
    let current = db.diff(base, target.head)?;
    let mut conflicts = vec![];
    let changes = Diff {
        nodes: reconcile(diff.nodes, current.nodes, &mut conflicts),
        edges: reconcile(diff.edges, current.edges, &mut conflicts),
    };
    let mut plan = Plan {
        graph: db.graph_id(),
        generation: db.generation()?,
        full: selection.is_none(),
        source,
        target,
        base,
        changes,
        conflicts,
    };
    if plan.conflicts.is_empty() {
        match plan.prepare(db)?.validate_preview() {
            Ok(()) => {}
            Err(Error::DanglingEdge(id)) => plan.conflicts.push(Conflict {
                entity: Entity::Edge(id),
                field: "endpoint".into(),
            }),
            Err(e) => return Err(e),
        }
    }
    Ok(plan)
}
/// Undo one logical changeset relative to its first parent, retaining later
/// non-overlapping edits. The target must contain it on its first-parent line.
pub fn revert(db: &Store, target: &str, changeset: ChangesetId) -> Result<Plan> {
    let target = branch(db, target)?;
    let base = RevisionId(changeset.0);
    db.snapshot(&target.name, AsOf::Revision(base))?;
    let parent = *db.parents(base)?.first().ok_or(Error::UnknownRevision)?;
    let inverse = db.diff(base, parent)?;
    review(db, None, target, base, inverse, None)
}

/// Leave omitted changes available for a later full merge.
pub fn merge_selected(
    db: &Store,
    source: &str,
    target: &str,
    selection: &BTreeSet<Entity>,
) -> Result<Plan> {
    if source == target {
        return Err(Error::Conflicts);
    }
    let source = branch(db, source)?;
    let target = branch(db, target)?;
    let base = db.merge_base(source.head, target.head)?;
    let diff = db.diff(base, source.head)?;
    review(db, Some(source), target, base, diff, Some(selection))
}
pub fn revert_selected(
    db: &Store,
    target: &str,
    changeset: ChangesetId,
    selection: &BTreeSet<Entity>,
) -> Result<Plan> {
    let target = branch(db, target)?;
    let base = RevisionId(changeset.0);
    db.snapshot(&target.name, AsOf::Revision(base))?;
    let parent = *db.parents(base)?.first().ok_or(Error::UnknownRevision)?;
    review(
        db,
        None,
        target,
        base,
        db.diff(base, parent)?,
        Some(selection),
    )
}
/// Compare visible records without opening a write handle.
pub fn field_conflicts(
    base: &View,
    source: &View,
    target: &View,
    ids: &BTreeSet<Entity>,
) -> Result<Vec<Conflict>> {
    let mut errors = vec![];
    fn compare<T: Record>(b: Option<T>, s: Option<T>, t: Option<T>, errors: &mut Vec<Conflict>) {
        if b != s && b != t {
            reconcile(
                vec![Change {
                    before: b.clone(),
                    after: s,
                }],
                vec![Change {
                    before: b,
                    after: t,
                }],
                errors,
            );
        }
    }
    for id in ids {
        match *id {
            Entity::Node(n) => {
                compare(base.node(n)?, source.node(n)?, target.node(n)?, &mut errors)
            }
            Entity::Edge(e) => {
                compare(base.edge(e)?, source.edge(e)?, target.edge(e)?, &mut errors)
            }
        }
    }
    Ok(errors)
}
