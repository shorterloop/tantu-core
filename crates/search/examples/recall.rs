//! Deterministic synthetic corpus and held-out queries. No model or network.
use core_storage::*;
use graph_model::*;
use search::*;
use std::collections::BTreeSet;
use std::time::Instant as Clock;

fn values(seed: &mut u64) -> Vec<f32> {
    (0..64)
        .map(|_| {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (*seed >> 32) as f32 / u32::MAX as f32 - 0.5
        })
        .collect()
}
fn embedding(values: &[f32]) -> Embedding<'_> {
    Embedding {
        values,
        metric: Metric::Cosine,
        model: "synthetic-64",
    }
}
fn main() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("corpus.graph"))?;
    let mut seed = 42;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for i in 0..4096 {
        let mut node = Node {
            id: NodeId(i),
            labels: ["Note".into()].into(),
            facts: Facts::default(),
        };
        node.facts.properties.insert(
            "text".into(),
            Value::Text(format!("build run {} module {}", i % 250, i % 82)),
        );
        embedding(&values(&mut seed)).attach(&mut node)?;
        tx.stage(Mutation::PutNode(node))?;
    }
    let first = tx.commit()?;
    let view = db.snapshot("main", AsOf::Head)?;
    let start = Clock::now();
    let index = Search::build(&view, None)?;
    let text = start.elapsed();
    let h = Hybrid::build(index, "synthetic-64", Metric::Cosine, 64)?;
    println!(
        "BM25 {text:?}, combined {:?}, HNSW {} bytes",
        start.elapsed(),
        h.hnsw_bytes()
    );
    let mut common = 0;
    let mut exact = std::time::Duration::ZERO;
    let mut ann = exact;
    for _ in 0..100 {
        let q = values(&mut seed);
        let start = Clock::now();
        let truth = h.nearest(embedding(&q), 10, Mode::Exact)?;
        exact += start.elapsed();
        let ids: BTreeSet<_> = truth.iter().map(|n| n.node.id).collect();
        let start = Clock::now();
        let nearest = h.nearest(embedding(&q), 10, Mode::Approximate)?;
        ann += start.elapsed();
        common += nearest.iter().filter(|n| ids.contains(&n.node.id)).count();
    }
    println!(
        "Recall@10 {common}/1000. Mean exact {:?}, approximate {:?}",
        exact / 100,
        ann / 100
    );
    let start = Clock::now();
    let mut tx = db.begin("main", first)?;
    tx.stage(Mutation::DeleteNode(NodeId(0)))?;
    tx.commit()?;
    let update = start.elapsed();
    let view = db.snapshot("main", AsOf::Head)?;
    let fresh = Hybrid::build(
        Search::build(&view, None)?,
        "synthetic-64",
        Metric::Cosine,
        64,
    )?;
    println!(
        "Single deletion {update:?}, including fresh indexes {:?}, {} bytes HNSW",
        start.elapsed(),
        fresh.hnsw_bytes()
    );
    Ok(())
}
