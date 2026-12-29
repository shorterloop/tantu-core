use core_storage::*;
use graph_model::*;

fn build(status: &str) -> Node {
    Node {
        id: NodeId(1),
        labels: ["Build".into()].into(),
        facts: Facts {
            properties: [("status".into(), Value::Text(status.into()))].into(),
            evidence: vec![Evidence {
                source: "build-log".into(),
                version: status.into(),
                locator: [("line".into(), Value::Integer(1))].into(),
                observed_at: None,
            }],
            ..Default::default()
        },
    }
}
pub fn create(path: &str) -> Result<()> {
    let db = Store::create(path)?;
    let mut tx = db.begin("main", RevisionId(0))?;
    tx.stage(Mutation::PutNode(build("Build pending")))?;
    tx.stage(Mutation::PutNode(Node {
        id: NodeId(2),
        labels: ["Module".into()].into(),
        facts: Facts::default(),
    }))?;
    tx.stage(Mutation::PutEdge(Edge {
        id: EdgeId(1),
        from: NodeId(1),
        to: NodeId(2),
        kind: "checks".into(),
        facts: Facts::default(),
    }))?;
    let r = tx.commit()?;
    db.fork("handoff", r)?;
    let mut tx = db.begin("handoff", r)?;
    tx.stage(Mutation::PutNode(build("Build passed")))?;
    tx.commit()?;
    Ok(())
}
