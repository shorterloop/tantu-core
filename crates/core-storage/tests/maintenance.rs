use core_storage::*;
use graph_model::*;

fn key() -> [u8; 32] {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}
#[test]
fn reviewed_replacement_and_backup() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unit");
    let fence = dir.path().join("unit.maintenance");
    let backup = dir.path().join("backup");
    let (old, new, archive) = (key(), key(), key());
    let db = Store::create_with_key(&path, Some(&old))?;
    let forget = [NodeId(1)].into();
    let stale = db.preview_purge(&forget)?;
    let mut tx = db.begin("main", RevisionId(0))?;
    let cite = |source: &str| Evidence {
        source: source.into(),
        version: "1".into(),
        locator: Default::default(),
        observed_at: None,
    };
    for i in [1, 2] {
        tx.stage(Mutation::PutNode(Node {
            id: NodeId(i),
            labels: [if i == 1 { "Document" } else { "record" }.to_owned()].into(),
            facts: Facts {
                properties: [("_tantu.embedding".into(), Value::Bytes(vec![1, 2]))].into(),
                evidence: if i == 1 {
                    vec![cite("private")]
                } else {
                    vec![cite("private"), cite("independent")]
                },
                ..Default::default()
            },
        }))?;
    }
    tx.stage(Mutation::PutEdge(Edge {
        id: EdgeId(8),
        from: NodeId(1),
        to: NodeId(2),
        kind: "link".into(),
        facts: Facts::default(),
    }))?;
    let r = tx.commit()?;
    db.fork("alternate", r)?;
    let plan = db.preview_purge(&forget)?;
    assert_eq!(plan.edges, [EdgeId(8)].into());
    assert_eq!(plan.heads.len(), 2);
    assert_eq!(plan.cited_by_nodes, [NodeId(2)].into());
    let cursor = db.checkpoint("main", 1)?;
    drop(db);
    assert_eq!(
        Store::apply_purge(&path, &old, &new, &stale),
        Err(Error::StaleCheckpoint)
    );
    Store::protected_backup(&path, &backup, &old, &archive)?;
    assert!(Store::protected_backup(&path, &backup, &old, &new).is_err());
    assert!(Store::open_with_key(&backup, Some(&old)).is_err());
    assert!(
        Store::inspect_with_key(&backup, "main", Some(&archive))?
            .node(NodeId(1))?
            .is_some()
    );
    // Simulate interruption on each side of the atomic replacement.
    std::fs::File::create_new(&fence).unwrap();
    assert!(Store::inspect_with_key(&path, "main", Some(&old)).is_err());
    assert!(Store::apply_purge(&path, &archive, &new, &plan).is_err());
    assert!(fence.exists());
    assert_eq!(Store::apply_purge(&path, &old, &new, &plan)?, plan.edges);
    std::fs::File::create_new(&fence).unwrap();
    assert_eq!(Store::apply_purge(&path, &old, &new, &plan)?, plan.edges);
    assert!(!fence.exists());
    assert!(Store::open_with_key(&path, Some(&old)).is_err());
    let db = Store::open_with_key(&path, Some(&new))?;
    assert!(matches!(
        db.changes_since(&cursor, &Filter::default()),
        Err(Error::RescanRequired)
    ));
    for branch in ["main", "alternate"] {
        let v = db.snapshot(branch, AsOf::Revision(r))?;
        assert_eq!(v.node(NodeId(1))?, None);
        assert!(v.node(NodeId(2))?.unwrap().facts.properties.is_empty());
        assert_eq!(
            v.node(NodeId(2))?.unwrap().facts.evidence,
            [cite("independent")]
        );
        assert!(v.edges()?.is_empty());
    }
    drop(db);
    let clean = dir.path().join("clean");
    Store::protected_backup(&path, &clean, &new, &archive)?;
    assert_eq!(
        Store::inspect_with_key(&clean, "alternate", Some(&archive))?.node(NodeId(1))?,
        None
    );
    Ok(())
}
