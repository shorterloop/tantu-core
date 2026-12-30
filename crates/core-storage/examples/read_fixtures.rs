//! Generate synthetic files in an empty working directory for bench_reads.py.
use core_storage::{GraphStore, Mutation, Result, Store, Transaction};
use graph_model::{Edge, EdgeId, Facts, Node, NodeId, Value};

fn node(id: u128, value: i64) -> Mutation {
    Mutation::PutNode(Node {
        id: NodeId(id),
        labels: ["Module".into()].into(),
        facts: Facts {
            properties: [("counter".into(), Value::Integer(value))].into(),
            ..Facts::default()
        },
    })
}

fn seed(path: &str, degree: u128) -> Result<Store> {
    let db = Store::create(path)?;
    let mut tx = db.begin_head("main")?;
    tx.stage(node(1, 1))?;
    for id in 2..=degree + 1 {
        tx.stage(node(id, 0))?;
        tx.stage(Mutation::PutEdge(Edge {
            id: EdgeId(id),
            from: NodeId(1),
            to: NodeId(id),
            kind: "uses".into(),
            facts: Facts::default(),
        }))?;
    }
    tx.commit()?;
    Ok(db)
}

fn change(db: &Store, branch: &str, value: i64) -> Result<()> {
    let mut tx = db.begin_head(branch)?;
    tx.stage(node(1, value))?;
    tx.commit()?;
    Ok(())
}

fn main() -> Result<()> {
    let mut start = 2;
    let mut db = seed("linear.graph", 1)?;
    for depth in [2, 100, 1000, 10000] {
        for n in start..=depth {
            change(&db, "main", n)?;
        }
        drop(db);
        let mut source = std::fs::File::open("linear.graph").unwrap();
        let mut copy = std::fs::File::create_new(format!("{depth}.graph")).unwrap();
        std::io::copy(&mut source, &mut copy).unwrap();
        drop((source, copy));
        println!("Saved {depth} commits");
        db = Store::open("linear.graph")?;
        start = depth + 1;
    }
    let split = seed("split.graph", 1)?;
    split.fork("side", graph_model::RevisionId(1))?;
    for n in 2..=1000 {
        change(&split, "main", n)?;
        change(&split, "side", -n)?;
    }
    seed("wide.graph", 1000)?;
    Ok(())
}
