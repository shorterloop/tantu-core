use core_storage::*;
use graph_model::*;
use versioning::*;
fn edit(db: &Store, name: &str, key: &str, v: i64) -> Result<RevisionId> {
    let view = db.snapshot(name, AsOf::Head)?;
    let mut n = view.node(NodeId(1))?.unwrap_or(Node {
        id: NodeId(1),
        labels: Default::default(),
        facts: Facts::default(),
    });
    n.facts.properties.insert(key.into(), Value::Integer(v));
    let mut tx = db.begin(name, view.revision())?;
    tx.stage(Mutation::PutNode(n))?;
    tx.commit()
}
#[test]
fn merge_guards_review_and_remembers_second_parent() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("merge.graph"))?;
    let base = edit(&db, "main", "a", 0)?;
    db.fork("draft", base)?;
    edit(&db, "draft", "a", 1)?;
    let target = edit(&db, "main", "b", 2)?;
    let stale = merge(&db, "draft", "main")?;
    let source = edit(&db, "draft", "a", 3)?;
    assert!(matches!(stale.apply(&db), Err(Error::StaleHead { .. })));
    let r = merge(&db, "draft", "main")?.apply(&db)?;
    assert_eq!(db.parents(r)?, [target, source]);
    let n = db.snapshot("main", AsOf::Head)?.node(NodeId(1))?.unwrap();
    assert_eq!(n.facts.properties.len(), 2);
    assert_eq!(n.facts.properties["a"], Value::Integer(3));
    edit(&db, "draft", "a", 4)?;
    let next = merge(&db, "draft", "main")?;
    assert_eq!(next.base(), source);
    assert!(next.conflicts().is_empty());
    let head = edit(&db, "main", "a", 5)?;
    assert!(matches!(next.apply(&db), Err(Error::StaleHead { .. })));
    let clash = merge(&db, "draft", "main")?;
    assert_eq!(clash.conflicts()[0].field, "property/a");
    assert_eq!(clash.apply(&db), Err(Error::Conflicts));
    assert_eq!(db.snapshot("main", AsOf::Head)?.revision(), head);
    Ok(())
}
#[test]
fn selective_merge_and_compensation_preserve_unrelated_changes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("undo.graph"))?;
    let base = edit(&db, "main", "a", 0)?;
    db.fork("agent", base)?;
    edit(&db, "agent", "a", 1)?;
    let mut tx = db.begin("agent", db.snapshot("agent", AsOf::Head)?.revision())?;
    tx.stage(Mutation::PutNode(Node {
        id: NodeId(2),
        labels: Default::default(),
        facts: Default::default(),
    }))?;
    tx.commit()?;
    let ids = [Entity::Node(NodeId(1))].into();
    let partial = merge_selected(&db, "agent", "main", &ids)?.apply(&db)?;
    assert_eq!(db.parents(partial)?, [base]);
    let pending = merge(&db, "agent", "main")?;
    assert_eq!(pending.changes().nodes.len(), 1);
    pending.apply(&db)?;
    edit(&db, "main", "b", 3)?;
    revert_selected(&db, "main", ChangesetId(partial.0), &ids)?.apply(&db)?;
    let view = db.snapshot("main", AsOf::Head)?;
    let n = view.node(NodeId(1))?.unwrap();
    assert_eq!(n.facts.properties["a"], Value::Integer(0));
    assert_eq!(n.facts.properties["b"], Value::Integer(3));
    assert!(view.node(NodeId(2))?.is_some());
    edit(&db, "main", "a", 42)?;
    assert_eq!(
        revert(&db, "main", ChangesetId(partial.0))?.apply(&db),
        Err(Error::Conflicts)
    );
    Ok(())
}
