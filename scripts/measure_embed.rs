//! Standalone address-book fixture for measure_embed.py. Run in an empty directory.
use core_storage::{AsOf, GraphStore, Mutation, Result, Snapshot, Store, Transaction};
use graph_model::{Edge, EdgeId, Facts, Node, NodeId, Value};
use query::Pattern;
use std::time::Instant;

fn main() -> Result<()> {
    let path = "contacts.graph";
    let db = Store::create(path)?;
    let person = NodeId(1);
    let company = NodeId(2);
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for (id, label, name) in [(person, "Person", "Mira"), (company, "Company", "Cedar")] {
        let mut facts = Facts::default();
        facts
            .properties
            .insert("name".into(), Value::Text(name.into()));
        tx.stage(Mutation::PutNode(Node {
            id,
            labels: [label.into()].into(),
            facts,
        }))?;
    }
    tx.stage(Mutation::PutEdge(Edge {
        id: EdgeId(1),
        from: person,
        to: company,
        kind: "WORKS_AT".into(),
        facts: Facts::default(),
    }))?;
    let first = tx.commit()?;
    drop(db);

    let db = Store::open(path)?;
    let view = db.snapshot("main", AsOf::Head)?;
    let pattern = Pattern {
        kind: Some("WORKS_AT".into()),
        ..Default::default()
    };
    let neighbors = pattern.neighbors(&view, person)?;
    assert_eq!(neighbors.len(), 1);
    assert_eq!(neighbors[0].0, company);
    assert_eq!(view.incoming(company)?.len(), 1);
    let mut contact = view.node(person)?.unwrap();
    contact
        .facts
        .properties
        .insert("name".into(), Value::Text("Mira Lee".into()));
    let mut tx = db.begin("main", first)?;
    tx.stage(Mutation::PutNode(contact))?;
    let second = tx.commit()?;
    let old = db.snapshot("main", AsOf::Revision(first))?;
    let current = db.snapshot("main", AsOf::Head)?;
    assert_eq!(
        old.node(person)?.unwrap().facts.properties["name"],
        Value::Text("Mira".into())
    );
    assert_eq!(
        current.node(person)?.unwrap().facts.properties["name"],
        Value::Text("Mira Lee".into())
    );
    assert_eq!(db.diff(first, second)?.nodes.len(), 1);
    drop((old, current, view));

    let mut previous = 2;
    for depth in [2, 100, 1000] {
        let mut head = db.snapshot("main", AsOf::Head)?.revision();
        for counter in previous..depth {
            let mut node = db.snapshot("main", AsOf::Head)?.node(person)?.unwrap();
            node.facts
                .properties
                .insert("counter".into(), Value::Integer(counter));
            let mut tx = db.begin("main", head)?;
            tx.stage(Mutation::PutNode(node))?;
            head = tx.commit()?;
        }
        previous = depth;
        let pinned = db.snapshot("main", AsOf::Head)?;
        for fresh in [false, true] {
            let mut ns = Vec::new();
            for i in 0..110 {
                let start = Instant::now();
                let snapshot;
                let read = if fresh {
                    snapshot = db.snapshot("main", AsOf::Head)?;
                    &snapshot
                } else {
                    &pinned
                };
                let result = pattern.neighbors(read, person)?;
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(result[0].0, company);
                if i >= 10 {
                    ns.push(elapsed);
                }
            }
            ns.sort_unstable();
            println!(
                "depth={depth} fresh={fresh} p50_ns={} p95_ns={}",
                ns[49], ns[94]
            );
        }
        println!("file_bytes={}", std::fs::metadata(path).unwrap().len());
    }
    Ok(())
}
