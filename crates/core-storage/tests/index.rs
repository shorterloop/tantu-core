use core_storage::*;
use graph_model::*;

fn put(id: u128, due: i64) -> Mutation {
    Mutation::PutNode(Node {
        id: NodeId(id),
        labels: ["task".into()].into(),
        facts: Facts {
            properties: [
                ("state".into(), Value::Boolean(true)),
                ("due".into(), Value::Timestamp(Instant(due))),
            ]
            .into(),
            validity: Validity::new(None, Some(Instant(due))).unwrap(),
            ..Default::default()
        },
    })
}
#[test]
fn scheduled_tasks_and_unique_constraints() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tasks.graph");
    let db = Store::create(&path)?;
    let spec = IndexSpec {
        label: "task".into(),
        properties: vec!["state".into(), "due".into()],
        edges: false,
    };
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    tx.stage(put(2, 10))?;
    tx.stage(put(1, 15))?;
    let r = tx.commit()?;
    db.declare_unique(1, &spec)?;
    db.fork("other", r)?;
    drop(db);
    let db = Store::open(&path)?;
    let mut tx = db.begin("other", r)?;
    tx.stage(put(1, 10))?;
    assert_eq!(tx.commit(), Err(Error::UniqueViolation));
    let mut tx = db.begin("other", r)?;
    tx.stage(put(1, 10))?;
    tx.stage(put(2, 15))?;
    tx.commit()?;
    let v = db.snapshot("other", AsOf::Revision(r))?.index(&spec)?;
    let k = [Value::Boolean(true), Value::Timestamp(Instant(10))];
    assert_eq!(v.range(None, Some(&k), None), [Entity::Node(NodeId(2))]);
    assert_eq!(
        v.range(None, None, Some(Instant(10))),
        [Entity::Node(NodeId(1))]
    );
    assert_eq!(
        db.snapshot("other", AsOf::Head)?
            .index(&spec)?
            .equal(&k, None),
        [Entity::Node(NodeId(1))]
    );
    Ok(())
}
