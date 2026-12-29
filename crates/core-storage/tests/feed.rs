use core_storage::*;
use graph_model::*;
use std::time::Duration;

fn put(id: u128) -> Mutation {
    Mutation::PutNode(Node {
        id: NodeId(id),
        labels: ["task".into()].into(),
        facts: Facts {
            properties: [("owner".into(), Value::Integer(1))].into(),
            ..Default::default()
        },
    })
}
fn edit(db: &Store, branch: &str, change: Mutation) -> Result<RevisionId> {
    let mut tx = db.begin(branch, db.snapshot(branch, AsOf::Head)?.revision())?;
    tx.stage(change)?;
    tx.commit()
}
#[test]
fn replay_then_tail_and_commit_findings_once() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("feed.graph");
    let db = Store::create(&path)?;
    let root = db.checkpoint("main", 42)?;
    db.fork("draft", root.revision())?;
    edit(&db, "draft", put(5))?;
    let rev = edit(&db, "main", put(1))?;
    let batch = db.changes_since(&root, &Filter::default())?.unwrap();
    assert_eq!(batch.events[0].entity, Entity::Node(NodeId(1)));
    let mut tx = db.begin("main", rev)?;
    tx.acknowledge(42, &batch)?;
    tx.stage(put(2))?;
    tx.abort();
    drop(db);
    let db = Store::open(&path)?;
    let mut live = db.subscribe(
        db.checkpoint("main", 42)?,
        Filter {
            property: Some("owner".into()),
            label: Some("task".into()),
            ..Default::default()
        },
    );
    let replay = live.poll(Duration::ZERO)?.unwrap();
    assert_eq!(replay.events, batch.events);
    assert!(live.poll(Duration::ZERO)?.is_none());
    let mut tx = db.begin("main", rev)?;
    tx.acknowledge(42, &replay)?;
    tx.stage(put(2))?;
    let head = tx.commit()?;
    let mut duplicate = db.begin("main", head)?;
    duplicate.acknowledge(42, &batch)?;
    duplicate.stage(put(3))?;
    assert_eq!(duplicate.commit(), Err(Error::StaleCheckpoint));
    assert!(db.snapshot("main", AsOf::Head)?.node(NodeId(3))?.is_none());
    let next = live.poll(Duration::ZERO)?.unwrap();
    let mut ack = db.begin("main", head)?;
    ack.acknowledge(42, &next)?;
    assert_eq!(ack.commit()?, head);
    edit(&db, "main", Mutation::DeleteNode(NodeId(1)))?;
    let last = live.poll(Duration::ZERO)?.unwrap();
    assert_eq!(last.events[0].operation, Operation::Delete);
    drop(db);
    assert_eq!(Store::open(path)?.checkpoint("main", 42)?.revision(), head);
    Ok(())
}
#[test]
fn protected_rewrite_invalidates_cursor() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("protected.graph");
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    let key = &bytes;
    let db = Store::create_with_key(&path, Some(key))?;
    let cursor = db.checkpoint("main", 1)?;
    edit(&db, "main", put(1))?;
    drop(db);
    Store::rewrite_protected(&path, key, key, &[NodeId(1)].into())?;
    let db = Store::open_with_key(path, Some(key))?;
    assert!(matches!(
        db.changes_since(&cursor, &Filter::default()),
        Err(Error::RescanRequired)
    ));
    Ok(())
}
