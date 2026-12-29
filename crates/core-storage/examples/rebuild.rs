//! Synthetic document workload. A lower bound for derived index rebuilds.
use core_storage::*;
use graph_model::*;
use std::collections::BTreeMap;
use std::time::Instant as Clock;

fn main() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corpus.graph");
    let key = Some(&[17; 32]);
    let db = Store::create_with_key(&path, key)?;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    const COUNT: u128 = 4096;
    let mut seed = 42u64;
    let topics = [
        "compiler report linking diagnostics",
        "release build archive metadata",
        "bulk import experiment outcomes",
        "engineering meeting release dependencies",
    ];
    for id in 0..COUNT {
        let mut text = String::new();
        for j in 0..40 {
            let topic = topics[((id + j / 10) % 4) as usize];
            text.push_str(&format!(
                "{topic} customer{} feature{} team{} ",
                id % 512,
                (id + j) % 128,
                id % 32
            ));
        }
        let vector: Vec<u8> = (0..384)
            .flat_map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((seed >> 32) as f32 / u32::MAX as f32).to_le_bytes()
            })
            .collect();
        tx.stage(Mutation::PutNode(Node {
            id: NodeId(id),
            labels: ["document".into()].into(),
            facts: Facts {
                properties: [
                    ("text".into(), Value::Text(text)),
                    ("embedding".into(), Value::Bytes(vector)),
                ]
                .into(),
                ..Facts::default()
            },
        }))?;
    }
    tx.commit()?;
    drop(db);
    let start = Clock::now();
    let view = Store::inspect_with_key(&path, "main", key)?;
    let mut postings = BTreeMap::<String, Vec<u128>>::new();
    let mut vectors = Vec::new();
    for id in 0..COUNT {
        let doc = view.node(NodeId(id))?.unwrap();
        let Value::Text(text) = &doc.facts.properties["text"] else {
            panic!()
        };
        for word in text.split_ascii_whitespace() {
            let ids = postings.entry(word.to_owned()).or_default();
            if ids.last() != Some(&id) {
                ids.push(id);
            }
        }
        let Value::Bytes(bytes) = &doc.facts.properties["embedding"] else {
            panic!()
        };
        vectors.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|v| f32::from_le_bytes(*v)),
        );
    }
    assert_eq!(vectors.len(), COUNT as usize * 384);
    assert_eq!(postings["linking"].len(), COUNT as usize);
    println!(
        "{COUNT} documents, {} terms, {} floats in {:?}, {} bytes on disk",
        postings.len(),
        vectors.len(),
        start.elapsed(),
        std::fs::metadata(path).unwrap().len()
    );
    Ok(())
}
