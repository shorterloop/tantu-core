//! Run with cargo run --release -p tantu-storage --example scale
use core_storage::*;
use graph_model::*;
use std::time::{Duration, Instant as Clock};

fn report(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let n = times.len();
    println!(
        "{name} (n={n}) p50 {:?}, p95 {:?}, p99 {:?}, max {:?}",
        times[n / 2 - 1],
        times[n * 95 / 100 - 1],
        times[n * 99 / 100 - 1],
        times[n - 1]
    );
}
fn main() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scale.graph");
    let db = Store::create(&path)?;
    let root = db.snapshot("main", AsOf::Head)?.revision();
    let start = Clock::now();
    let mut tx = db.begin("main", root)?;
    const N: u128 = 100_000;
    for i in 0..N {
        tx.stage(Mutation::PutNode(Node {
            id: NodeId(i),
            labels: ["person".into()].into(),
            facts: Facts::default(),
        }))?;
    }
    for i in 0..5 * N {
        tx.stage(Mutation::PutEdge(Edge {
            id: EdgeId(i),
            from: NodeId(i % N),
            to: NodeId((i + i / N + 1) % N),
            kind: "knows".into(),
            facts: Facts::default(),
        }))?;
    }
    let revision = tx.commit()?;
    println!("Seeded in {:?}", start.elapsed());
    let view = db.snapshot("main", AsOf::Head)?;
    let mut seed = 42u64;
    let mut reads = vec![];
    let mut traversal = vec![];
    for i in 0..11000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let id = NodeId(u128::from(seed >> 16) % N);
        let start = Clock::now();
        let result = view.node(id)?;
        let read = start.elapsed();
        assert_eq!(result.unwrap().id, id);
        let start = Clock::now();
        let edges = view.incoming(id)?;
        let elapsed = start.elapsed();
        assert_eq!(edges.len(), 5);
        if i >= 1000 {
            reads.push(read);
            traversal.push(elapsed);
        }
    }
    report("node", reads);
    report("incoming", traversal);
    let size = || std::fs::metadata(&path).unwrap().len();
    let initial = size();
    let mut forks = vec![];
    for i in 0..100 {
        let start = Clock::now();
        db.fork(&format!("fork-{i}"), revision)?;
        forks.push(start.elapsed());
    }
    report("fork", forks);
    println!(
        "File length before/after forks: {initial} / {} bytes",
        size()
    );
    Ok(())
}
