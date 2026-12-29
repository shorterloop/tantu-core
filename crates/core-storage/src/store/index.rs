//! Typed, ordered snapshot indexes. Derived keys stay in memory, including on protected stores.
use super::*;
use feed::Entity;
use std::ops::Bound::{Included, Unbounded};

pub(super) const UNIQUE: TableDefinition<u128, &[u8]> = TableDefinition::new("unique");

#[derive(Clone, Debug)]
pub struct IndexSpec {
    pub label: String,
    pub properties: Vec<String>,
    pub edges: bool,
}
impl IndexSpec {
    fn validate(&self) -> Result<()> {
        if self.properties.is_empty()
            || self.properties.iter().collect::<BTreeSet<_>>().len() != self.properties.len()
        {
            return Err(Error::InvalidIndex);
        }
        Ok(())
    }
    fn key(&self, facts: &Facts) -> Option<Vec<Value>> {
        self.properties
            .iter()
            .map(|p| facts.properties.get(p).cloned())
            .collect()
    }
}

pub struct PropertyIndex {
    revision: RevisionId,
    keys: BTreeMap<Vec<Value>, Vec<(Entity, Validity)>>,
}
impl PropertyIndex {
    pub fn revision(&self) -> RevisionId {
        self.revision
    }
    /// Inclusive lexicographic bounds, ordered by typed key then ID.
    pub fn range(
        &self,
        low: Option<&[Value]>,
        high: Option<&[Value]>,
        at: Option<Instant>,
    ) -> Vec<Entity> {
        if matches!((low,high),(Some(a),Some(b)) if a>b) {
            return vec![];
        }
        self.keys
            .range::<[Value], _>((
                low.map_or(Unbounded, Included),
                high.map_or(Unbounded, Included),
            ))
            .flat_map(|(_, entries)| entries)
            .filter_map(|(id, valid)| at.is_none_or(|t| valid.contains(t)).then_some(*id))
            .collect()
    }
    pub fn equal(&self, key: &[Value], at: Option<Instant>) -> Vec<Entity> {
        self.range(Some(key), Some(key), at)
    }
}

impl View {
    fn visible_ids(&self, table: Records) -> Result<BTreeSet<u128>> {
        let mut ids = BTreeSet::new();
        for row in self.read.open_table(table)?.iter()? {
            let (id, r) = row?.0.value();
            if self.includes(r) {
                ids.insert(id);
            }
        }
        Ok(ids)
    }
    pub fn node_ids(&self) -> Result<BTreeSet<NodeId>> {
        let mut live = BTreeSet::new();
        for row in self.read.open_table(NODES)?.iter()? {
            let (key, value) = row?;
            let (id, r) = key.value();
            if self.includes(r) {
                if self
                    .codec
                    .decode(Kind::Node, id, r, value.value())?
                    .is_empty()
                {
                    live.remove(&NodeId(id));
                } else {
                    live.insert(NodeId(id));
                }
            }
        }
        Ok(live)
    }
    pub fn nodes(&self) -> Result<Vec<Node>> {
        self.visible_ids(NODES)?
            .into_iter()
            .filter_map(|id| self.node(NodeId(id)).transpose())
            .collect()
    }
    pub fn edges(&self) -> Result<Vec<Edge>> {
        self.visible_ids(EDGES)?
            .into_iter()
            .filter_map(|id| self.edge(EdgeId(id)).transpose())
            .collect()
    }
    pub fn index(&self, spec: &IndexSpec) -> Result<PropertyIndex> {
        self.build_index(spec, None)
    }
    fn build_index(&self, spec: &IndexSpec, write: Option<&Write<'_>>) -> Result<PropertyIndex> {
        spec.validate()?;
        let mut index = PropertyIndex {
            revision: self.revision(),
            keys: BTreeMap::new(),
        };
        let mut add = |id, f: &Facts| {
            if let Some(key) = spec.key(f) {
                index.keys.entry(key).or_default().push((id, f.validity));
            }
        };
        if spec.edges {
            let mut ids = self.visible_ids(EDGES)?;
            if let Some(w) = write {
                ids.extend(w.edges.keys().map(|id| id.0));
            }
            for raw in ids {
                let id = EdgeId(raw);
                let value = match write.and_then(|w| w.edges.get(&id)) {
                    Some(e) => e.clone(),
                    None => self.edge(id)?,
                };
                if let Some(e) = value
                    && e.kind == spec.label
                {
                    add(Entity::Edge(id), &e.facts);
                }
            }
        } else {
            let mut ids = self.visible_ids(NODES)?;
            if let Some(w) = write {
                ids.extend(w.nodes.keys().map(|id| id.0));
            }
            for raw in ids {
                let id = NodeId(raw);
                let value = match write.and_then(|w| w.nodes.get(&id)) {
                    Some(n) => n.clone(),
                    None => self.node(id)?,
                };
                if let Some(n) = value
                    && n.labels.contains(&spec.label)
                {
                    add(Entity::Node(id), &n.facts);
                }
            }
        }
        Ok(index)
    }
    fn unique(&self, spec: &IndexSpec, write: Option<&Write<'_>>) -> Result<()> {
        if self
            .build_index(spec, write)?
            .keys
            .values()
            .any(|items| items.len() > 1)
        {
            return Err(Error::UniqueViolation);
        }
        Ok(())
    }
}

impl Store {
    /// Declare a graph-wide unique key. Existing branch heads must already comply.
    pub fn declare_unique(&self, id: u128, spec: &IndexSpec) -> Result<()> {
        spec.validate()?;
        let tx = self.db.begin_write()?;
        for row in tx.open_table(HEADS)?.iter()? {
            let head = row?.1.value();
            View::resolve(self.db.begin_read()?, head, AsOf::Head, self.codec.clone())?
                .unique(spec, None)?;
        }
        let encoded = self.codec.encode(
            Kind::Index,
            id,
            0,
            serde_json::to_vec(&(&spec.label, &spec.properties, spec.edges))?,
        )?;
        if tx
            .open_table(UNIQUE)?
            .insert(id, encoded.as_slice())?
            .is_some()
        {
            return Err(Error::InvalidIndex);
        }
        tx.commit()?;
        Ok(())
    }
    pub(super) fn check_constraints(
        &self,
        tx: &redb::WriteTransaction,
        revision: u64,
        write: Option<&Write<'_>>,
    ) -> Result<()> {
        for row in tx.open_table(UNIQUE)?.iter()? {
            let (id, encoded) = row?;
            let data = self
                .codec
                .decode(Kind::Index, id.value(), 0, encoded.value())?;
            let (label, properties, edges) = serde_json::from_slice(&data)?;
            let spec = IndexSpec {
                label,
                properties,
                edges,
            };
            match write {
                Some(w) => w.base.unique(&spec, Some(w))?,
                None => View::resolve(
                    self.db.begin_read()?,
                    revision,
                    AsOf::Head,
                    self.codec.clone(),
                )?
                .unique(&spec, None)?,
            }
        }
        Ok(())
    }
}
