//! Local MCP over newline-delimited JSON-RPC. Grants come only from the host.
use core_storage::*;
use graph_model::{GraphId, NodeId, RevisionId};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, Read, Write as _};

const VERSION: &str = "2025-11-25";
const MAX: u64 = 1024 * 1024;
struct Session<'a> {
    path: &'a str,
    graph: GraphId,
    writer: Option<&'a str>,
}
fn tools(writer: bool) -> Vec<Value> {
    let mut list = vec![];
    let mut add = |name: &str, description: &str, properties: Value, required: &[&str]| {
        list.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}));
    };
    let id = json!({"id":{"type":"integer","minimum":0}});
    add(
        "get_schema",
        "List visible labels and edge kinds.",
        json!({}),
        &[],
    );
    add(
        "get_neighbors",
        "Read a node and its incident edges.",
        id.clone(),
        &["id"],
    );
    add(
        "get_history",
        "List reachable first-parent revisions.",
        json!({}),
        &[],
    );
    add("get_provenance", "Read a node's citations.", id, &["id"]);
    add(
        "diff_graph",
        "Compare an ancestor with the current branch head.",
        json!({"before":{"type":"integer","minimum":0}}),
        &["before"],
    );
    if writer {
        add(
            "create_branch",
            "Fork main into the assigned branch.",
            json!({}),
            &[],
        );
        add(
            "write_graph",
            "Upsert whole nodes and edges at the expected assigned head. Facts use properties, validity and evidence.",
            json!({"expected":{"type":"integer","minimum":0},"nodes":{"type":"array","items":{"type":"object"}},"edges":{"type":"array","items":{"type":"object"}}}),
            &["expected", "nodes", "edges"],
        );
        add(
            "request_merge",
            "Return a review proposal against main for the host. Never applies it.",
            json!({}),
            &[],
        );
    }
    list
}

impl Session<'_> {
    fn call(&self, name: &str, args: &Value) -> Result<Value> {
        let invalid = Error::InvalidSelection;
        let spec = tools(self.writer.is_some())
            .into_iter()
            .find(|t| t["name"] == name)
            .ok_or(invalid.clone())?;
        let props = &spec["inputSchema"]["properties"];
        let map = args.as_object().ok_or(invalid.clone())?;
        if map.len() != props.as_object().unwrap().len()
            || map.keys().any(|k| props.get(k).is_none())
        {
            return Err(invalid);
        }
        let branch = self.writer.unwrap_or("main");
        if matches!(name, "create_branch" | "write_graph" | "request_merge") {
            let assigned = self.writer.ok_or(invalid.clone())?;
            let db = Store::open(self.path)?;
            if db.graph_id() != self.graph {
                return Err(invalid);
            }
            match name {
                "create_branch" => {
                    return Ok(json!(
                        db.fork(assigned, db.snapshot("main", AsOf::Head)?.revision())?
                    ));
                }
                "write_graph" => {
                    let mut tx =
                        db.begin(assigned, serde_json::from_value(args["expected"].clone())?)?;
                    let nodes = args["nodes"].as_array().ok_or(invalid.clone())?;
                    let edges = args["edges"].as_array().ok_or(invalid.clone())?;
                    if nodes.is_empty() && edges.is_empty() {
                        return Err(invalid);
                    }
                    for node in nodes {
                        tx.stage(Mutation::PutNode(serde_json::from_value(node.clone())?))?
                    }
                    for edge in edges {
                        tx.stage(Mutation::PutEdge(serde_json::from_value(edge.clone())?))?
                    }
                    return Ok(json!({"revision":tx.commit()?}));
                }
                _ => {
                    let plan = versioning::merge(&db, assigned, "main")?;
                    return Ok(
                        json!({"source":plan.source(),"target":plan.target(),"changes":plan.changes(),"conflicts":plan.conflicts().len(),"requiresHumanReview":true}),
                    );
                }
            }
        }
        let v = Store::inspect(self.path, branch)?;
        if v.graph_id() != self.graph {
            return Err(invalid);
        }
        let id = || serde_json::from_value::<NodeId>(args["id"].clone());
        let data = match name {
            "get_schema" => {
                json!({"labels":v.nodes()?.into_iter().flat_map(|n|n.labels).collect::<BTreeSet<_>>(),"kinds":v.edges()?.into_iter().map(|e|e.kind).collect::<BTreeSet<_>>()})
            }
            "get_neighbors" => {
                json!({"node":v.node(id()?)?,"incoming":v.incoming(id()?)?,"outgoing":v.outgoing(id()?)?})
            }
            "get_history" => json!(v.history()),
            "get_provenance" => json!(v.node(id()?)?.map(|n| n.facts.evidence)),
            "diff_graph" => {
                let before: RevisionId = serde_json::from_value(args["before"].clone())?;
                if !v.history().contains(&before) {
                    return Err(invalid);
                }
                let a = Store::inspect_at(self.path, branch, AsOf::Revision(before), None)?;
                json!(v.diff_from(&a)?)
            }
            _ => return Err(invalid),
        };
        Ok(json!({"branch":branch,"revision":v.revision(),"data":data}))
    }
}

#[derive(PartialEq)]
enum State {
    New,
    Starting,
    Ready,
}
fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn dispatch(session: &Session<'_>, state: &mut State, msg: Value) -> Option<Value> {
    let method = msg["method"].as_str()?;
    if msg["jsonrpc"] != "2.0" {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    let Some(id) = msg.get("id") else {
        if method == "notifications/initialized" && *state == State::Starting {
            *state = State::Ready
        }
        return None;
    };
    if !id.is_string() && !id.is_number() {
        return Some(error(&Value::Null, -32600, "Invalid id"));
    }
    let params = &msg["params"];
    let result = match method {
        "initialize" if *state == State::New => {
            let requested = params["protocolVersion"].as_str().unwrap_or(VERSION);
            let version = match requested {
                "2025-06-18" | "2025-03-26" | "2024-11-05" => requested,
                _ => VERSION,
            };
            *state = State::Starting;
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"tantu","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        _ if *state != State::Ready => return Some(error(id, -32600, "Initialize first")),
        "tools/list" => json!({"tools":tools(session.writer.is_some())}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (failed, text) = match session.call(name, &args) {
                Ok(v) => {
                    let text = v.to_string();
                    if text.len() > MAX as usize {
                        (true, "Result exceeds limit".into())
                    } else {
                        (false, text)
                    }
                }
                Err(Error::StaleHead { .. }) => (true, "Head changed. Read again.".into()),
                Err(_) => (true, "Invalid or unavailable operation".into()),
            };
            json!({"content":[{"type":"text","text":text}],"isError":failed})
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn serve(path: &str, writer: Option<&str>) -> Result<()> {
    if writer.is_some_and(|s| s.trim().is_empty() || s == "main") {
        return Err(Error::InvalidSelection);
    }
    let graph = Store::inspect(path, "main")
        .map_err(|_| Error::InvalidSelection)?
        .graph_id();
    let session = Session {
        path,
        graph,
        writer,
    };
    let mut state = State::New;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = Vec::new();
        let n = input
            .by_ref()
            .take(MAX + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| Error::InvalidSelection)?;
        if n == 0 {
            return Ok(());
        }
        if n as u64 > MAX {
            return Err(Error::InvalidSelection);
        }
        let reply = match serde_json::from_slice::<Value>(&line) {
            Ok(v) if v["method"].is_string() => dispatch(&session, &mut state, v),
            Ok(_) => Some(error(&Value::Null, -32600, "Invalid request")),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        if let Some(msg) = reply {
            writeln!(out, "{msg}")
                .and_then(|_| out.flush())
                .map_err(|_| Error::InvalidSelection)?;
        }
    }
}
