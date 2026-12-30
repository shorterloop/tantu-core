//! Matched standalone consumers built by bench_reads.py.
#[cfg(not(feature = "public"))]
use core_storage::{AsOf, GraphStore, Result, Snapshot, Store as Graph, View};
#[cfg(not(feature = "public"))]
use graph_model::{NodeId, Value};
use std::time::Instant;
#[cfg(feature = "public")]
use tantu::{Graph, NodeId, Result, Value, View};

#[cfg(feature = "public")]
fn pin(db: &Graph) -> Result<View> {
    db.view()
}

#[cfg(not(feature = "public"))]
fn pin(db: &Graph) -> Result<View> {
    db.snapshot("main", AsOf::Head)
}

#[cfg(feature = "public")]
fn query(view: &View) -> Result<usize> {
    Ok(view.query(NodeId(1), "uses").edges(usize::MAX)?.items.len())
}

#[cfg(not(feature = "public"))]
fn query(view: &View) -> Result<usize> {
    let pattern = query::Pattern {
        kind: Some("uses".into()),
        ..Default::default()
    };
    Ok(pattern.neighbors(view, NodeId(1))?.len())
}

fn main() -> Result<()> {
    let mut cases = ["2", "100", "1000", "10000", "split", "wide"];
    if std::env::var_os("TANTU_REVERSE_CASES").is_some() {
        cases.reverse();
    }
    for case in cases {
        let path = format!("{case}.graph");
        let db = Graph::open(&path)?;
        let pinned = pin(&db)?;
        #[cfg(feature = "public")]
        let node = pinned.get_node(NodeId(1))?.unwrap();
        #[cfg(not(feature = "public"))]
        let node = pinned.node(NodeId(1))?.unwrap();
        let count = match case {
            "split" => 1000,
            "wide" => 1,
            _ => case.parse().unwrap(),
        };
        assert_eq!(node.facts.properties["counter"], Value::Integer(count));
        let degree = if case == "wide" { 1000 } else { 1 };
        let bytes = std::fs::metadata(path).unwrap().len();
        for mode in ["setup", "pinned", "fresh"] {
            let mut timings = Vec::new();
            for i in 0..110 {
                let start = Instant::now();
                let fresh;
                let view = if mode == "pinned" {
                    &pinned
                } else {
                    fresh = pin(&db)?;
                    &fresh
                };
                let found = if mode == "setup" {
                    std::hint::black_box(view.revision());
                    degree
                } else {
                    query(view)?
                };
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(found, degree);
                if i >= 10 {
                    timings.push(elapsed);
                }
            }
            timings.sort_unstable();
            println!("{case} {mode} {bytes} {} {}", timings[49], timings[94]);
        }
    }
    Ok(())
}
