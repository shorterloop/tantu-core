//! Private transport shared by the two in-process extensions.
#![forbid(unsafe_code)]

use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use tantu::{
    AsOf, Batch, Direction, Edge, EdgeId, Entity, Error, Facts, Graph, Instant, Node, NodeId,
    Result, RevisionId, StorageError, Value,
};

#[derive(Default)]
pub struct Session(Option<Graph>);

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Open {
        path: String,
        mode: String,
    },
    Close,
    Write {
        branch: String,
        edits: Vec<Edit>,
    },
    Read {
        branch: String,
        revision: Option<String>,
        action: Read,
    },
    Fork {
        name: String,
        revision: String,
    },
    Branches,
    Diff {
        before: String,
        after: String,
    },
    Review {
        target: String,
        source: Option<String>,
        revert: Option<String>,
        expected: Option<Heads>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Heads {
    source: Option<String>,
    target: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    Node {
        label: String,
        #[serde(default)]
        properties: BTreeMap<String, Wire>,
    },
    Connect {
        from: String,
        kind: String,
        to: String,
    },
    Set {
        id: String,
        key: String,
        value: Wire,
    },
    Remove {
        id: String,
        key: String,
    },
    Delete {
        id: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Read {
    Revision,
    History,
    Get {
        id: String,
    },
    Query {
        start: String,
        kind: String,
        direction: String,
        result: String,
        limit: usize,
        hops: usize,
        nodes: BTreeMap<String, Wire>,
        edges: BTreeMap<String, Wire>,
    },
}

#[derive(Deserialize)]
enum Wire {
    Text(String),
    Integer(String),
    Boolean(bool),
    Timestamp(String),
    Bytes(Vec<u8>),
}

fn invalid() -> Error {
    StorageError::InvalidSelection.into()
}

impl Wire {
    fn value(self) -> Result<Value> {
        Ok(match self {
            Self::Text(v) => Value::Text(v),
            Self::Integer(v) => Value::Integer(v.parse().map_err(|_| invalid())?),
            Self::Boolean(v) => Value::Boolean(v),
            Self::Timestamp(v) => Value::Timestamp(Instant(v.parse().map_err(|_| invalid())?)),
            Self::Bytes(v) => Value::Bytes(v),
        })
    }
}

fn encode(v: &Value) -> Json {
    match v {
        Value::Integer(n) => json!({"Integer":n.to_string()}),
        Value::Timestamp(t) => json!({"Timestamp":t.0.to_string()}),
        other => json!(other),
    }
}

fn properties(values: &BTreeMap<String, Value>) -> Json {
    Json::Object(values.iter().map(|(k, v)| (k.clone(), encode(v))).collect())
}

fn record(mut fields: Json, facts: Facts) -> Json {
    let (start, end) = facts.validity.bounds();
    let time = |t: Instant| t.0.to_string();
    fields["properties"] = properties(&facts.properties);
    fields["validity"] = json!([start.map(time), end.map(time)]);
    fields["evidence"]=json!(facts.evidence.into_iter().map(|e|json!({
        "source":e.source,"version":e.version,"locator":properties(&e.locator),"observed_at":e.observed_at.map(time)
    })).collect::<Vec<_>>());
    fields
}

fn node_id(id: NodeId) -> String {
    format!("n:{}", id.0)
}
fn edge_id(id: EdgeId) -> String {
    format!("e:{}", id.0)
}

fn node(n: Node) -> Json {
    record(json!({"id":node_id(n.id), "labels":n.labels}), n.facts)
}

fn edge(e: Edge) -> Json {
    record(
        json!({"id":edge_id(e.id), "from":node_id(e.from), "to":node_id(e.to),
        "kind":e.kind}),
        e.facts,
    )
}

fn revision(s: &str) -> Result<RevisionId> {
    Ok(RevisionId(s.parse().map_err(|_| invalid())?))
}

fn entity(s: &str) -> Result<Entity> {
    let (prefix, number) = s.split_once(':').ok_or_else(invalid)?;
    let id = number.parse().map_err(|_| invalid())?;
    match prefix {
        "n" => Ok(NodeId(id).into()),
        "e" => Ok(EdgeId(id).into()),
        _ => Err(invalid()),
    }
}

fn endpoint(id: Entity) -> Result<NodeId> {
    match id {
        Entity::Node(n) => Ok(n),
        _ => Err(invalid()),
    }
}

// $0, $1, ... refer to earlier creation results in this single transaction.
fn resolve(id: &str, results: &[Json]) -> Result<Entity> {
    if let Some(index) = id.strip_prefix('$') {
        let i: usize = index.parse().map_err(|_| invalid())?;
        entity(results.get(i).and_then(Json::as_str).ok_or_else(invalid)?)
    } else {
        entity(id)
    }
}

fn write(tx: &mut Batch<'_>, edits: Vec<Edit>) -> Result<Json> {
    let mut results = Vec::new();
    for edit in edits {
        let result = match edit {
            Edit::Node { label, properties } => {
                let values = properties
                    .into_iter()
                    .map(|(k, v)| Ok((k, v.value()?)))
                    .collect::<Result<Vec<_>>>()?;
                json!(node_id(tx.node(&label, values)?))
            }
            Edit::Connect { from, kind, to } => {
                let from = endpoint(resolve(&from, &results)?)?;
                let to = endpoint(resolve(&to, &results)?)?;
                json!(edge_id(tx.connect(from, &kind, to)?))
            }
            Edit::Set { id, key, value } => {
                tx.set(resolve(&id, &results)?, &key, value.value()?)?;
                Json::Null
            }
            Edit::Remove { id, key } => tx
                .remove(resolve(&id, &results)?, &key)?
                .as_ref()
                .map(encode)
                .unwrap_or(Json::Null),
            Edit::Delete { id } => {
                tx.delete(resolve(&id, &results)?)?;
                Json::Null
            }
        };
        results.push(result);
    }
    Ok(Json::Array(results))
}

fn read(view: tantu::View, action: Read) -> Result<Json> {
    Ok(match action {
        Read::Revision => json!(view.revision().0.to_string()),
        Read::History => json!(
            view.history()
                .iter()
                .map(|r| r.0.to_string())
                .collect::<Vec<_>>()
        ),
        Read::Get { id } => match entity(&id)? {
            Entity::Node(n) => view.get_node(n)?.map(node).unwrap_or(Json::Null),
            Entity::Edge(e) => view.get_edge(e)?.map(edge).unwrap_or(Json::Null),
        },
        Read::Query {
            start,
            kind,
            direction,
            result,
            limit,
            hops,
            nodes,
            edges,
        } => {
            let dir = match direction.as_str() {
                "incoming" => Direction::Incoming,
                "outgoing" => Direction::Outgoing,
                "both" => Direction::Both,
                _ => return Err(invalid()),
            };
            let mut query = view.query(endpoint(entity(&start)?)?, &kind).direction(dir);
            for (k, v) in nodes {
                query = query.node_property(&k, v.value()?);
            }
            for (k, v) in edges {
                query = query.edge_property(&k, v.value()?);
            }
            match result.as_str() {
                "neighbors" => {
                    let m = query.neighbors(limit)?;
                    json!({"items":m.items.into_iter().map(node_id).collect::<Vec<_>>(),"truncated":m.truncated})
                }
                "edges" => {
                    let m = query.edges(limit)?;
                    json!({"items":m.items.into_iter().map(edge).collect::<Vec<_>>(),"truncated":m.truncated})
                }
                "paths" => {
                    let m = query.traverse(hops, limit)?;
                    let paths = m
                        .items
                        .into_iter()
                        .map(|p| {
                            json!({
                                "nodes":p.nodes.into_iter().map(node_id).collect::<Vec<_>>(),
                                "edges":p.edges.into_iter().map(edge).collect::<Vec<_>>()
                            })
                        })
                        .collect::<Vec<_>>();
                    json!({"items":paths,"truncated":m.truncated})
                }
                _ => return Err(invalid()),
            }
        }
    })
}

fn changes(d: tantu::Diff) -> Json {
    let nodes = d
        .nodes
        .into_iter()
        .map(|c| json!({"before":c.before.map(node),"after":c.after.map(node)}))
        .collect::<Vec<_>>();
    let edges = d
        .edges
        .into_iter()
        .map(|c| json!({"before":c.before.map(edge),"after":c.after.map(edge)}))
        .collect::<Vec<_>>();
    json!({"nodes":nodes,"edges":edges})
}

fn check_head(current: RevisionId, saved: &str) -> Result<()> {
    let expected = revision(saved)?;
    if expected != current {
        return Err(StorageError::StaleHead {
            expected,
            actual: current,
        }
        .into());
    }
    Ok(())
}

// Rust reviews borrow Graph. Rebuild under exactly the reviewed heads rather
// than keeping a self-referential native handle across language calls.
fn review(
    graph: &Graph,
    target: &str,
    source: Option<String>,
    revert: Option<String>,
    expected: Option<Heads>,
) -> Result<Json> {
    let plan = match (source, revert) {
        (Some(branch), None) => graph.preview_merge(&branch, target)?,
        (None, Some(r)) => graph.preview_revert(target, revision(&r)?)?,
        _ => return Err(invalid()),
    };
    if let Some(saved) = expected {
        check_head(plan.target().head, &saved.target)?;
        match (plan.source(), saved.source) {
            (Some(branch), Some(head)) => check_head(branch.head, &head)?,
            (None, None) => {}
            _ => return Err(invalid()),
        }
        return Ok(json!(plan.apply()?.0.to_string()));
    }
    let conflicts = plan
        .conflicts()
        .iter()
        .map(|c| {
            let id = match c.entity {
                Entity::Node(n) => node_id(n),
                Entity::Edge(e) => edge_id(e),
            };
            json!({"id":id,"field":c.field})
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"base":plan.base().0.to_string(),"target":plan.target().head.0.to_string(),
        "source":plan.source().map(|b|b.head.0.to_string()),
        "changes":changes(plan.changes().clone()),"conflicts":conflicts}),
    )
}

fn error_code(error: &Error) -> &'static str {
    match error {
        Error::Missing(_) => "missing",
        Error::File(_) => "file",
        Error::Storage(StorageError::UnknownRevision) => "unknown_revision",
        Error::Storage(StorageError::UnknownBranch) => "unknown_branch",
        Error::Storage(StorageError::BranchExists) => "branch_exists",
        Error::Storage(StorageError::Conflicts) => "conflicts",
        Error::Storage(StorageError::DanglingEdge(_)) => "dangling_edge",
        Error::Storage(StorageError::StaleHead { .. }) => "stale_head",
        Error::Storage(StorageError::InvalidSelection) | Error::InvalidName => "invalid_argument",
        Error::Aborted => "closed",
        _ => "storage",
    }
}

impl Session {
    pub fn call(&mut self, input: &str) -> String {
        let response = serde_json::from_str(input)
            .map_err(|_| invalid())
            .and_then(|req| self.execute(req));
        match response {
            Ok(value) => json!({"value":value}),
            Err(err) => json!({"error":error_code(&err),"message": match err {
                Error::Aborted => "Graph is closed".to_owned(),
                Error::Storage(StorageError::InvalidSelection) => "Invalid graph argument or reference".to_owned(),
                _ => err.to_string(),
            }}),
        }.to_string()
    }

    fn execute(&mut self, req: Request) -> Result<Json> {
        let graph = || self.0.as_ref().ok_or(Error::Aborted);
        Ok(match req {
            Request::Open { path, mode } => {
                if self.0.is_some() {
                    return Err(invalid());
                }
                self.0 = Some(match mode.as_str() {
                    "create" => Graph::create(path)?,
                    "open" => Graph::open(path)?,
                    "open_or_create" => Graph::open_or_create(path)?,
                    _ => return Err(invalid()),
                });
                Json::Null
            }
            Request::Close => {
                self.0 = None;
                Json::Null
            }
            Request::Write { branch, edits } => {
                graph()?.write_on(&branch, |tx| write(tx, edits))?
            }
            Request::Read {
                branch,
                revision: at,
                action,
            } => {
                let when = at
                    .map(|s| revision(&s).map(AsOf::Revision))
                    .transpose()?
                    .unwrap_or(AsOf::Head);
                read(graph()?.snapshot(&branch, when)?, action)?
            }
            Request::Fork { name, revision: r } => {
                json!(graph()?.fork(&name, revision(&r)?)?.head.0.to_string())
            }
            Request::Branches => json!(
                graph()?
                    .branches()?
                    .into_iter()
                    .map(|b| json!({"name":b.name,"head":b.head.0.to_string()}))
                    .collect::<Vec<_>>()
            ),
            Request::Diff { before, after } => {
                changes(graph()?.diff(revision(&before)?, revision(&after)?)?)
            }
            Request::Review {
                target,
                source,
                revert,
                expected,
            } => review(graph()?, &target, source, revert, expected)?,
        })
    }
}
