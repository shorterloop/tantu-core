//! A disposable example with two main revisions and a proposed routing change.
use core_storage::{GraphStore, Mutation, Result, Store, Transaction};
use graph_model::{Edge, EdgeId, Evidence, Facts, Node, NodeId, Value};

fn component(id: u128, name: &str, label: &str, owner: &str, version: &str) -> Mutation {
    Mutation::PutNode(Node {
        id: NodeId(id),
        labels: [label.into()].into(),
        facts: Facts {
            properties: [
                ("name".into(), Value::from(name)),
                ("owner".into(), Value::from(owner)),
                ("version".into(), Value::from(version)),
            ]
            .into(),
            evidence: vec![Evidence {
                source: "services.yaml".into(),
                version: version.into(),
                locator: [("line".into(), Value::Integer(id as i64 * 8))].into(),
                observed_at: None,
            }],
            ..Facts::default()
        },
    })
}

fn link(id: u128, from: u128, kind: &str, to: u128) -> Mutation {
    Mutation::PutEdge(Edge {
        id: EdgeId(id),
        from: NodeId(from),
        to: NodeId(to),
        kind: kind.into(),
        facts: Facts::default(),
    })
}

pub(super) fn create(path: &str) -> Result<()> {
    let store = Store::create(path)?;
    let mut tx = store.begin_head("main")?;
    for (id, name, label, owner) in [
        (1, "Checkout API", "Service", "Commerce"),
        (2, "Storefront", "Client", "Web"),
        (3, "Mobile app", "Client", "Mobile"),
        (4, "Catalog", "Service", "Discovery"),
        (5, "Payments", "Service", "Billing"),
        (6, "Orders", "Service", "Commerce"),
        (7, "Inventory", "Service", "Operations"),
        (8, "Identity", "Service", "Platform"),
        (9, "Orders DB", "Database", "Commerce"),
        (10, "Card gateway", "External", "Billing"),
        (11, "Order events", "Queue", "Platform"),
    ] {
        tx.stage(component(id, name, label, owner, "1.0"))?;
    }
    for (id, a, kind, b) in [
        (1, 2, "calls", 1),
        (2, 3, "calls", 1),
        (3, 2, "authenticates", 8),
        (4, 3, "authenticates", 8),
        (5, 2, "browses", 4),
        (6, 3, "checks", 7),
        (7, 1, "calls", 5),
        (8, 1, "creates", 6),
        (9, 5, "charges", 10),
        (10, 6, "writes", 9),
        (11, 6, "publishes", 11),
        (12, 6, "reserves", 7),
        (13, 1, "prices", 4),
        (14, 1, "reads", 9),
    ] {
        tx.stage(link(id, a, kind, b))?;
    }
    tx.commit()?;
    let mut tx = store.begin_head("main")?;
    tx.stage(component(1, "Checkout API", "Service", "Commerce", "2.0"))?;
    tx.stage(Mutation::DeleteEdge(EdgeId(14)))?;
    tx.stage(link(15, 1, "checks", 7))?;
    let base = tx.commit()?;
    store.fork("fraud-check", base)?;
    let mut draft = store.begin_head("fraud-check")?;
    draft.stage(component(5, "Payments", "Service", "Billing", "1.1"))?;
    draft.stage(component(12, "Risk engine", "Service", "Trust", "1.0"))?;
    draft.stage(link(16, 5, "screens", 12))?;
    draft.commit()?;
    Ok(())
}
