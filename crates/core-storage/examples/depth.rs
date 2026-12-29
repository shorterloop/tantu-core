//! Synthetic deep-history, hub and first-open workload.
use core_storage::*;
use graph_model::*;
use std::time::Instant as Clock;

fn main() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("depth.graph");
    let db = Store::create(&path)?;
    let mut rev = db.snapshot("main", AsOf::Head)?.revision();
    let mut seed = db.begin("main", rev)?;
    let node = |i| Node {
        id: NodeId(i),
        labels: ["person".into()].into(),
        facts: Facts::default(),
    };
    let edge = |i, t| Edge {
        id: EdgeId(i),
        from: NodeId(i),
        to: NodeId(t),
        kind: "owns".into(),
        facts: Facts::default(),
    };
    for i in 0..=1024 {
        seed.stage(Mutation::PutNode(node(i)))?;
    }
    for i in 1..=1024 {
        seed.stage(Mutation::PutEdge(edge(i, 0)))?;
    }
    rev = seed.commit()?;
    let initial = std::fs::metadata(&path).unwrap().len();
    let start = Clock::now();
    let mut branch = "main".to_owned();
    for i in 1..=2048 {
        if i % 64 == 0 {
            branch = format!("child-{i}");
            db.fork(&branch, rev)?;
        }
        let mut tx = db.begin(&branch, rev)?;
        tx.stage(Mutation::PutEdge(edge(1, i % 2)))?;
        rev = tx.commit()?;
    }
    println!(
        "2048 edits across 32 forks {:?}, growth {} bytes",
        start.elapsed(),
        std::fs::metadata(&path).unwrap().len() - initial
    );
    drop(db);
    let start = Clock::now();
    let db = Store::open(&path)?;
    let view = db.snapshot(&branch, AsOf::Head)?;
    assert!(view.node(NodeId(7))?.is_some());
    println!("reopen + snapshot + first read {:?}", start.elapsed());
    let mut times = Vec::new();
    for i in 0..100 {
        let start = Clock::now();
        assert!(view.node(NodeId(i))?.is_some());
        times.push(start.elapsed());
    }
    times.sort();
    println!("unchanged node p95 {:?}", times[94]);
    let start = Clock::now();
    assert_eq!(view.incoming(NodeId(0))?.len(), 1024);
    println!("1024 incoming {:?}", start.elapsed());
    let start = Clock::now();
    let old = db.snapshot(&branch, AsOf::Revision(RevisionId(2)))?;
    assert_eq!(old.incoming(NodeId(0))?.len(), 1023);
    println!("old snapshot + 1023 incoming {:?}", start.elapsed());
    Ok(())
}
