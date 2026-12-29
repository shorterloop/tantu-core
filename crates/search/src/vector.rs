//! Model-scoped vector search and deterministic reciprocal rank fusion.
use super::*;
use query::{Direction, Path, Pattern};
use std::collections::BTreeMap;
use usearch::{Index as Hnsw, IndexOptions, MetricKind, ScalarKind};

const MODEL: &str = "_tantu.model";
const METRIC: &str = "_tantu.metric";
const VECTOR: &str = "_tantu.embedding";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Cosine,
    SquaredL2,
}
impl Metric {
    fn name(self) -> &'static str {
        match self {
            Self::Cosine => "cosine",
            Self::SquaredL2 => "squared_l2",
        }
    }
    fn native(self) -> MetricKind {
        match self {
            Self::Cosine => MetricKind::Cos,
            Self::SquaredL2 => MetricKind::L2sq,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Embedding<'a> {
    pub model: &'a str,
    pub metric: Metric,
    pub values: &'a [f32],
}
impl Embedding<'_> {
    fn validate(&self) -> Result<()> {
        if self.model.trim().is_empty()
            || self.values.is_empty()
            || self.values.len() > 65536
            || self.values.iter().any(|v| !v.is_finite())
        {
            return Err(Error::InvalidIndex);
        }
        let norm = self
            .values
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>();
        if (self.metric == Metric::Cosine && norm < f64::from(f32::MIN_POSITIVE))
            || norm > f64::from(f32::MAX) / 8.0
        {
            return Err(Error::InvalidIndex);
        }
        Ok(())
    }
    /// Store the caller's vector and its identity in the same versioned node.
    pub fn attach(self, node: &mut Node) -> Result<()> {
        self.validate()?;
        let props = &mut node.facts.properties;
        props.insert(MODEL.into(), Value::Text(self.model.into()));
        props.insert(METRIC.into(), Value::Text(self.metric.name().into()));
        props.insert(
            VECTOR.into(),
            Value::Bytes(self.values.iter().flat_map(|x| x.to_le_bytes()).collect()),
        );
        Ok(())
    }
}

pub struct Hybrid<'a> {
    search: Search<'a>,
    index: Hnsw,
    model: String,
    metric: Metric,
    dimensions: usize,
    vectors: BTreeMap<usize, Vec<f32>>,
}
pub struct Ranked<'a> {
    pub node: &'a Node,
    pub score: f64,
    pub bm25: Option<f32>,
    pub distance: Option<f64>,
    pub paths: Vec<Path>,
}
pub struct Distance<'a> {
    pub node: &'a Node,
    pub distance: f64,
}
#[derive(Clone, Copy, Debug)]
pub enum Mode {
    Exact,
    Approximate,
}

impl<'a> Hybrid<'a> {
    pub fn build(
        search: Search<'a>,
        model: &str,
        metric: Metric,
        dimensions: usize,
    ) -> Result<Self> {
        if model.trim().is_empty() || !(1..=65536).contains(&dimensions) {
            return Err(Error::InvalidIndex);
        }
        let index = Hnsw::new(&IndexOptions {
            dimensions,
            metric: metric.native(),
            quantization: ScalarKind::F32,
            expansion_search: 128,
            ..Default::default()
        })
        .map_err(|_| Error::InvalidIndex)?;
        let mut vectors = BTreeMap::new();
        for (slot, node) in search.nodes.iter().enumerate() {
            let props = &node.facts.properties;
            if !matches!(props.get(MODEL),Some(Value::Text(name)) if name==model) {
                continue;
            }
            if !matches!(props.get(METRIC),Some(Value::Text(m)) if m==metric.name()) {
                return Err(Error::InvalidIndex);
            }
            let Some(Value::Bytes(bytes)) = props.get(VECTOR) else {
                return Err(Error::InvalidIndex);
            };
            if bytes.len() != dimensions * 4 {
                return Err(Error::InvalidIndex);
            }
            let values: Vec<_> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|v| f32::from_le_bytes(*v))
                .collect();
            Embedding {
                model,
                metric,
                values: &values,
            }
            .validate()?;
            vectors.insert(slot, values);
        }
        if !vectors.is_empty() {
            index
                .reserve(vectors.len())
                .map_err(|_| Error::InvalidIndex)?;
            for (slot, v) in &vectors {
                index
                    .add(*slot as u64, v)
                    .map_err(|_| Error::InvalidIndex)?;
            }
        }
        Ok(Self {
            search,
            index,
            model: model.into(),
            metric,
            dimensions,
            vectors,
        })
    }
    pub fn hnsw_bytes(&self) -> usize {
        self.index.memory_usage()
    }
    pub fn nearest(&self, q: Embedding<'_>, k: usize, mode: Mode) -> Result<Vec<Distance<'_>>> {
        q.validate()?;
        if q.metric != self.metric || q.model != self.model || q.values.len() != self.dimensions {
            return Err(Error::InvalidIndex);
        }
        if k == 0 || self.vectors.is_empty() {
            return Ok(vec![]);
        }
        let slots: Vec<_> = match mode {
            Mode::Exact => self.vectors.keys().copied().collect(),
            Mode::Approximate => self
                .index
                .search(q.values, k.saturating_mul(2).min(self.vectors.len()))
                .map_err(|_| Error::InvalidIndex)?
                .keys
                .into_iter()
                .map(|v| v as usize)
                .collect(),
        };
        let mut hits = Vec::with_capacity(slots.len());
        for slot in slots {
            let v = self.vectors.get(&slot).ok_or(Error::InvalidIndex)?;
            let (mut aa, mut bb, mut ab, mut squared) = (0.0, 0.0, 0.0, 0.0);
            for (&a, &b) in v.iter().zip(q.values) {
                let (a, b) = (a as f64, b as f64);
                aa += a * a;
                bb += b * b;
                ab += a * b;
                squared += (a - b).powi(2);
            }
            let distance = match self.metric {
                Metric::SquaredL2 => squared,
                Metric::Cosine => 1.0 - (ab / (aa * bb).sqrt()).clamp(-1.0, 1.0),
            };
            hits.push(Distance {
                node: &self.search.nodes[slot],
                distance,
            });
        }
        hits.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.node.id.cmp(&b.node.id))
        });
        hits.truncate(k);
        Ok(hits)
    }
    /// Rank the union, then traverse at most two hops and 32 paths per result.
    pub fn retrieve(
        &self,
        text: &str,
        q: Embedding<'_>,
        k: usize,
        mode: Mode,
    ) -> Result<Vec<Ranked<'_>>> {
        let depth = k.saturating_mul(4).max(64).min(self.search.nodes.len());
        let mut scores = BTreeMap::<NodeId, Ranked<'_>>::new();
        let empty = |node| Ranked {
            node,
            score: 0.,
            bm25: None,
            distance: None,
            paths: vec![],
        };
        for (i, h) in self.search.keywords(text, depth)?.into_iter().enumerate() {
            let item = scores.entry(h.node.id).or_insert_with(|| empty(h.node));
            item.bm25 = Some(h.score);
            item.score += 1.0 / (61 + i) as f64;
        }
        for (i, h) in self.nearest(q, depth, mode)?.into_iter().enumerate() {
            let item = scores.entry(h.node.id).or_insert_with(|| empty(h.node));
            item.distance = Some(h.distance);
            item.score += 1.0 / (61 + i) as f64;
        }
        let mut results: Vec<_> = scores.into_values().collect();
        results.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.node.id.cmp(&b.node.id)));
        results.truncate(k);
        let pattern = Pattern {
            effective: self.search.at,
            direction: Direction::Both,
            ..Default::default()
        };
        for r in &mut results {
            r.paths = pattern.traverse(self.search.view, r.node.id, 2, 32)?;
        }
        Ok(results)
    }
}
