use core_storage::*;
use graph_model::*;

fn person(id: u128, label: &str) -> Node {
    Node {
        id: NodeId(id),
        labels: [label.to_owned()].into(),
        facts: Facts::default(),
    }
}

#[test]
fn offline_rewrite_preserves_unrelated_history_and_rotates_key() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.graph");
    let old = &[11; 32];
    let new = &[22; 32];
    let marker = "private-unique-record-77213";
    let db = Store::create_with_key(&path, Some(old))?;
    let id = db.graph_id();
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    tx.stage(Mutation::PutNode(person(1, marker)))?;
    tx.stage(Mutation::PutNode(person(2, "keep")))?;
    let edge = Edge {
        id: EdgeId(7),
        from: NodeId(1),
        to: NodeId(2),
        kind: marker.into(),
        facts: Facts::default(),
    };
    tx.stage(Mutation::PutEdge(edge.clone()))?;
    let shared = tx.commit()?;
    db.fork("alternate", shared)?;
    let pinned = Store::inspect_with_key(&path, "alternate", Some(old))?;
    let other = Store::open_with_key(&path, Some(old))?;
    let mut tx = other.begin("alternate", shared)?;
    tx.stage(Mutation::PutNode(person(2, "later")))?;
    tx.stage(Mutation::PutNode(person(1, "private edit")))?;
    tx.stage(Mutation::PutEdge(Edge {
        from: NodeId(2),
        ..edge.clone()
    }))?;
    let later = tx.commit()?;
    assert_eq!(pinned.incoming(NodeId(2))?, [edge]);
    let forget = [NodeId(1)].into();
    assert!(Store::rewrite_protected(&path, old, new, &forget).is_err());
    drop(pinned);
    drop(other);
    drop(db);
    assert!(
        !std::fs::read(&path)
            .unwrap()
            .windows(marker.len())
            .any(|s| s == marker.as_bytes())
    );
    assert!(Store::open(&path).is_err());
    assert!(Store::inspect(&path, "main").is_err());
    assert!(Store::rewrite_protected(&path, new, old, &forget).is_err());
    assert_eq!(
        Store::rewrite_protected(&path, old, new, &forget)?,
        [EdgeId(7)].into()
    );
    assert!(Store::open_with_key(&path, Some(old)).is_err());
    let db = Store::open_with_key(&path, Some(new))?;
    assert_eq!(id, db.graph_id());
    for (branch, revision, label) in [
        ("main", shared, "keep"),
        ("alternate", shared, "keep"),
        ("alternate", later, "later"),
    ] {
        let view = db.snapshot(branch, AsOf::Revision(revision))?;
        assert_eq!(view.node(NodeId(2))?, Some(person(2, label)));
        assert!(view.node(NodeId(1))?.is_none());
        assert!(view.edge(EdgeId(7))?.is_none());
        assert!(view.incoming(NodeId(2))?.is_empty());
    }
    let diff = db.diff(shared, later)?;
    assert_eq!(diff.nodes.len(), 1);
    assert!(diff.edges.is_empty());
    Ok(())
}

#[test]
fn interrupted_publication_blocks_reopen() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blocked.graph");
    let key = &[32; 32];
    drop(Store::create_with_key(&path, Some(key))?);
    std::fs::write(dir.path().join("blocked.graph.maintenance"), "").unwrap();
    assert!(Store::open_with_key(&path, Some(key)).is_err());
    assert!(Store::inspect_with_key(&path, "main", Some(key)).is_err());
    assert!(Store::rewrite_protected(&path, key, key, &Default::default()).is_err());
    Ok(())
}

#[test]
fn late_correction_survives_reopen() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ownership.graph");
    let key = Some(&[21; 32]);
    let db = Store::create_with_key(&path, key)?;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for (id, name) in [(1, "East"), (2, "West"), (3, "metric")] {
        tx.stage(Mutation::PutNode(person(id, name)))?;
    }
    let owns = |id, validity| {
        Mutation::PutEdge(Edge {
            id: EdgeId(id),
            from: NodeId(id),
            to: NodeId(3),
            kind: "owns".into(),
            facts: Facts {
                validity,
                ..Facts::default()
            },
        })
    };
    tx.stage(owns(1, Validity::default()))?;
    let original = tx.commit()?;
    let mut tx = db.begin("main", original)?;
    tx.stage(owns(1, Validity::new(None, Some(Instant(15))).unwrap()))?;
    tx.stage(owns(2, Validity::new(Some(Instant(15)), None).unwrap()))?;
    tx.commit()?;
    drop(db);
    let db = Store::open_with_key(&path, key)?;
    for (at, owner) in [(AsOf::Revision(original), 1), (AsOf::Head, 2)] {
        let edges = db.snapshot("main", at)?.incoming(NodeId(3))?;
        let result = incoming_at(&edges, NodeId(3), "owns", Instant(16));
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].from, NodeId(owner));
    }
    Ok(())
}
