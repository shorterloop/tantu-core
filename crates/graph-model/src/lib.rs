//! Storage-independent graph values. Timestamps are UTC Unix microseconds.
use std::collections::{BTreeMap, BTreeSet};

macro_rules! id {
    ($name:ident) => {
        #[derive(
            serde::Serialize,
            serde::Deserialize,
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
        )]
        pub struct $name(pub u128);
    };
}
id!(GraphId);
id!(NodeId);
id!(EdgeId);
id!(RevisionId);
id!(ChangesetId);

#[derive(
    serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
pub struct Instant(pub i64);

/// Select the last visible snapshot in oldest-to-newest first-parent order.
/// A clock rollback does not change the order of commits.
pub fn recorded_at<T>(history: &[(Instant, T)], at: Instant) -> Option<&T> {
    history
        .iter()
        .rev()
        .find(|(when, _)| *when <= at)
        .map(|(_, value)| value)
}

/// Half-open effective interval. Missing bounds extend indefinitely.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(
    try_from = "(Option<Instant>, Option<Instant>)",
    into = "(Option<Instant>, Option<Instant>)"
)]
pub struct Validity {
    start: Option<Instant>,
    end: Option<Instant>,
}

impl Validity {
    /// Reject empty or reversed intervals.
    pub fn new(start: Option<Instant>, end: Option<Instant>) -> Option<Self> {
        if matches!((start,end), (Some(a),Some(b)) if a >= b) {
            return None;
        }
        Some(Self { start, end })
    }
    pub fn bounds(self) -> (Option<Instant>, Option<Instant>) {
        (self.start, self.end)
    }
    pub fn contains(self, at: Instant) -> bool {
        self.start.is_none_or(|s| s <= at) && self.end.is_none_or(|e| at < e)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Text(String),
    Integer(i64),
    Boolean(bool),
    Timestamp(Instant),
    Bytes(Vec<u8>),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

macro_rules! value_from {
    ($ty:ty, $variant:ident) => {
        impl From<$ty> for Value {
            fn from(value: $ty) -> Self {
                Self::$variant(value)
            }
        }
    };
}
value_from!(String, Text);
value_from!(i64, Integer);
value_from!(bool, Boolean);
value_from!(Instant, Timestamp);
value_from!(Vec<u8>, Bytes);

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub source: String,
    pub version: String,
    pub locator: BTreeMap<String, Value>,
    pub observed_at: Option<Instant>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub properties: BTreeMap<String, Value>,
    pub validity: Validity,
    pub evidence: Vec<Evidence>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: NodeId,
    pub labels: BTreeSet<String>,
    pub facts: Facts,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub kind: String,
    pub facts: Facts,
}

/// Resolve incoming relationships in a single pinned snapshot. Preserve parallel edges.
pub fn incoming_at<'a>(
    edges: impl IntoIterator<Item = &'a Edge>,
    target: NodeId,
    kind: &str,
    at: Instant,
) -> Vec<&'a Edge> {
    let mut result: Vec<_> = edges
        .into_iter()
        .filter(|edge| edge.to == target && edge.kind == kind && edge.facts.validity.contains(at))
        .collect();
    result.sort_unstable_by_key(|edge| edge.id);
    result
}

type Bounds = (Option<Instant>, Option<Instant>);
impl TryFrom<Bounds> for Validity {
    type Error = &'static str;
    fn try_from((start, end): Bounds) -> Result<Self, Self::Error> {
        Self::new(start, end).ok_or("invalid interval")
    }
}
impl From<Validity> for Bounds {
    fn from(value: Validity) -> Bounds {
        value.bounds()
    }
}
