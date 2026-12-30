//! Read-only, loopback-only browser session. No external resources.
mod sample;
use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use core_storage::*;
use graph_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Session {
    sample: bool,
    path: String,
    token: String,
    graph: GraphId,
    host: String,
}
#[derive(serde::Deserialize)]
struct Request {
    branch: Option<String>,
    revision: Option<u64>,
    compare: Option<String>,
    before: Option<u64>,
    focus: Option<String>,
    page: Option<usize>,
    at: Option<i64>,
}
fn snapshot(session: &Session, name: &str, r: Option<u64>) -> Result<View> {
    let view = Store::inspect_at(
        &session.path,
        name,
        r.map_or(AsOf::Head, |id| AsOf::Revision(RevisionId(id.into()))),
        None,
    )?;
    if view.graph_id() != session.graph {
        return Err(Error::RescanRequired);
    }
    Ok(view)
}
fn visible(facts: &Facts, at: Option<i64>) -> bool {
    at.is_none_or(|t| facts.validity.contains(Instant(t)))
}

fn data(view: &View, ids: &BTreeSet<NodeId>, at: Option<i64>) -> Result<Value> {
    let mut nodes = BTreeMap::new();
    let mut edges = BTreeMap::new();
    for &id in ids {
        if let Some(node) = view.node(id)?
            && visible(&node.facts, at)
        {
            nodes.insert(
                id.0.to_string(),
                json!({"labels":node.labels,"facts":node.facts}),
            );
        }
    }
    let mut truncated = false;
    'outer: for id in ids {
        for edge in view.outgoing(*id)? {
            if edges.len() >= 5000 {
                truncated = true;
                break 'outer;
            }
            let from = edge.from.0.to_string();
            let to = edge.to.0.to_string();
            if nodes.contains_key(&from) && nodes.contains_key(&to) && visible(&edge.facts, at) {
                edges.insert(
                    edge.id.0.to_string(),
                    json!({"from":from,"to":to,"kind":edge.kind,"facts":edge.facts}),
                );
            }
        }
    }
    Ok(
        json!({"nodes":nodes,"edges":edges,"revision":view.revision().0.to_string(),"truncated":truncated}),
    )
}
fn load(session: Session, req: Request) -> Result<Value> {
    let Some(branch) = req.branch else {
        let view = snapshot(&session, "main", None)?;
        let mut catalog = vec![];
        for b in view.branches()? {
            let head = snapshot(&session, &b.name, Some(b.head.0 as u64))?;
            catalog.push(json!({"name":b.name,"history":head.history().iter().map(|r|r.0.to_string()).collect::<Vec<_>>()}));
        }
        let file = std::path::Path::new(&session.path)
            .file_name()
            .and_then(|n| n.to_str());
        return Ok(json!({"branches":catalog,"file":file,"sample":session.sample}));
    };
    let right = snapshot(&session, &branch, req.revision)?;
    let left = req
        .compare
        .map(|name| snapshot(&session, &name, req.before))
        .transpose()?;
    let focus = req
        .focus
        .map(|s| {
            s.parse::<u128>()
                .map(NodeId)
                .map_err(|_| Error::InvalidSelection)
        })
        .transpose()?;
    let mut ids = BTreeSet::new();
    for view in std::iter::once(&right).chain(left.iter()) {
        if let Some(id) = focus {
            for e in view.incoming(id)?.into_iter().chain(view.outgoing(id)?) {
                ids.insert(e.from);
                ids.insert(e.to);
            }
            ids.remove(&id);
        } else {
            ids.extend(view.node_ids()?);
        }
    }
    let total = ids.len();
    let size = if focus.is_some() { 999 } else { 1000 };
    let mut page: BTreeSet<_> = ids
        .into_iter()
        .skip(req.page.unwrap_or(0).saturating_mul(size))
        .take(size)
        .collect();
    page.extend(focus);
    let current = data(&right, &page, req.at)?;
    let before = left.as_ref().map(|v| data(v, &page, req.at)).transpose()?;
    let mut conflicts = BTreeMap::<String, Vec<String>>::new();
    if let Some(earlier) = left {
        let base =
            snapshot(&session, &branch, Some(right.revision().0 as u64))?.common_base(&earlier)?;
        let mut entities: BTreeSet<_> = page.into_iter().map(Entity::Node).collect();
        for value in std::iter::once(&current).chain(before.iter()) {
            for key in value["edges"].as_object().unwrap().keys() {
                entities.insert(Entity::Edge(EdgeId(
                    key.parse().map_err(|_| Error::InvalidSelection)?,
                )));
            }
        }
        for conflict in versioning::field_conflicts(&base, &right, &earlier, &entities)? {
            let key = match conflict.entity {
                Entity::Node(n) => format!("n{}", n.0),
                Entity::Edge(e) => format!("e{}", e.0),
            };
            conflicts.entry(key).or_default().push(conflict.field);
        }
    }
    Ok(json!({"current":current,"before":before,"total":total,"size":size,"conflicts":conflicts}))
}

async fn api(State(s): State<Session>, headers: HeaderMap, Query(req): Query<Request>) -> Response {
    if headers.get("x-tantu").and_then(|v| v.to_str().ok()) != Some(s.token.as_str())
        || headers.get("host").and_then(|v| v.to_str().ok()) != Some(s.host.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match tokio::task::spawn_blocking(move || load(s, req)).await {
        Ok(Ok(v)) => axum::Json(v).into_response(),
        _ => (
            StatusCode::BAD_REQUEST,
            "View unavailable. Refresh branches and try again.",
        )
            .into_response(),
    }
}

fn app(state: Session) -> Router {
    Router::new()
 .route("/",get(||async{axum::response::Html(include_str!("../assets/index.html"))}))
 .route("/canvas.js",get(||async{([(header::CONTENT_TYPE,"text/javascript")],include_str!("../assets/dist/cytoscape.min.js"))}))
 .route("/app.js",get(||async{([(header::CONTENT_TYPE,"text/javascript")],include_str!("../assets/app.js"))}))
 .route("/style.css",get(||async{([(header::CONTENT_TYPE,"text/css")],include_str!("../assets/style.css"))}))
 .route("/data",get(api))
 .layer(axum::middleware::map_response(|mut res:Response|async{
 let headers=res.headers_mut();
 headers.insert(header::CACHE_CONTROL,"no-store".parse().unwrap());
 headers.insert(header::CONTENT_SECURITY_POLICY,"default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; object-src 'none'".parse().unwrap());
 headers.insert(header::REFERRER_POLICY,"no-referrer".parse().unwrap());
 res
 }))
 .with_state(state)
}

fn fault(e: impl std::fmt::Display) -> Error {
    Error::Storage(e.to_string())
}
pub fn serve(path: &str) -> Result<()> {
    explore(Some(path), false)
}

pub fn explore(input: Option<&str>, open: bool) -> Result<()> {
    let temp;
    let file;
    let path = if let Some(path) = input {
        path
    } else {
        temp = tempfile::tempdir().map_err(fault)?;
        file = temp.path().join("commerce.graph");
        let path = file.to_str().ok_or(Error::InvalidSelection)?;
        sample::create(path)?;
        path
    };
    let graph = Store::inspect(path, "main")?.graph_id();
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(fault)?;
    let token = bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("");
    tokio::runtime::Runtime::new()
        .map_err(fault)?
        .block_on(async {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(fault)?;
            let host = socket.local_addr().map_err(fault)?.to_string();
            let url = format!("http://{host}/#{token}");
            println!("{url}");
            if open {
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let mut browser = {
                        let mut cmd = std::process::Command::new("rundll32.exe");
                        cmd.arg("url.dll,FileProtocolHandler");
                        cmd
                    };
                    #[cfg(target_os = "macos")]
                    let mut browser = std::process::Command::new("open");
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    let mut browser = std::process::Command::new("xdg-open");
                    if !browser.arg(url).status().is_ok_and(|s| s.success()) {
                        eprintln!("Open the local URL above in your browser.");
                    }
                });
            }
            axum::serve(
                socket,
                app(Session {
                    sample: input.is_none(),
                    graph,
                    host,
                    token,
                    path: path.into(),
                }),
            )
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(fault)
        })
}
