use core_storage::*;
use graph_model::*;
use std::collections::BTreeMap;
use tempfile::tempdir;

fn node(id: u128) -> Node {
    Node {
        id: NodeId(id),
        labels: ["person".into()].into(),
        facts: Facts::default(),
    }
}
fn edge(id: u128, to: u128) -> Edge {
    Edge {
        id: EdgeId(id),
        from: NodeId(1),
        to: NodeId(to),
        kind: "owns".into(),
        facts: Facts {
            validity: Validity::new(Some(Instant(15)), None).unwrap(),
            evidence: vec![Evidence {
                source: "deck".into(),
                version: "3".into(),
                locator: [("slide".into(), Value::Integer(6))].into(),
                observed_at: Some(Instant(18)),
            }],
            ..Facts::default()
        },
    }
}
fn head(db: &Store, branch: &str) -> RevisionId {
    db.snapshot(branch, AsOf::Head).unwrap().revision()
}
fn apply(
    db: &Store,
    branch: &str,
    changes: impl IntoIterator<Item = Mutation>,
) -> Result<RevisionId> {
    let mut tx = db.begin(branch, head(db, branch))?;
    for change in changes {
        tx.stage(change)?;
    }
    tx.commit()
}

#[test]
fn fresh_heads_follow_external_writes_without_leaking_sibling_history() -> Result<()> {
    let dir = tempdir().unwrap();
    let path = dir.path().join("heads.graph");
    let reader = Store::create(&path)?;
    let writer = Store::open(&path)?;
    let mut expected = vec![RevisionId(0)];
    for id in 1..=100 {
        expected.push(apply(&writer, "main", [Mutation::PutNode(node(id))])?);
    }
    let pinned = reader.snapshot("main", AsOf::Head)?;
    assert_eq!(pinned.history(), expected);
    writer.fork("side", pinned.revision())?;
    let side = apply(&writer, "side", [Mutation::PutNode(node(101))])?;
    let main = apply(&writer, "main", [Mutation::PutNode(node(102))])?;
    expected.push(main);
    for _ in 0..3 {
        let current = reader.snapshot("main", AsOf::Head)?;
        assert_eq!(current.history(), expected);
        assert!(current.node(NodeId(101))?.is_none());
        assert!(current.node(NodeId(102))?.is_some());
        let other = reader.snapshot("side", AsOf::Head)?;
        assert_eq!(other.revision(), side);
        assert!(other.node(NodeId(102))?.is_none());
    }
    assert!(pinned.node(NodeId(102))?.is_none());
    assert!(matches!(
        reader.snapshot("main", AsOf::Revision(side)),
        Err(Error::UnknownRevision)
    ));
    assert_eq!(
        reader
            .snapshot("main", AsOf::Revision(expected[50]))?
            .history(),
        expected[..=50]
    );
    Ok(())
}

#[test]
fn insert_only_checks_sibling_history_at_commit() -> Result<()> {
    let dir = tempdir().unwrap();
    let db = Store::create(dir.path().join("ids.graph"))?;
    let base = apply(
        &db,
        "main",
        [Mutation::PutNode(node(1)), Mutation::PutNode(node(2))],
    )?;
    db.fork("side", base)?;
    let mut pending = db.begin_head("main")?;
    pending.insert_new(Mutation::PutNode(node(9)))?;
    pending.insert_new(Mutation::PutNode(node(10)))?;
    assert!(matches!(
        pending.insert_new(Mutation::PutNode(node(10))),
        Err(Error::Conflicts)
    ));
    apply(
        &db,
        "side",
        [Mutation::PutNode(node(9)), Mutation::PutEdge(edge(8, 2))],
    )?;
    assert!(matches!(pending.commit(), Err(Error::Conflicts)));
    apply(
        &db,
        "side",
        [
            Mutation::DeleteNode(NodeId(9)),
            Mutation::DeleteEdge(EdgeId(8)),
        ],
    )?;
    for mutation in [Mutation::PutNode(node(9)), Mutation::PutEdge(edge(8, 2))] {
        let mut tx = db.begin_head("main")?;
        tx.insert_new(mutation)?;
        assert!(matches!(tx.commit(), Err(Error::Conflicts)));
    }
    assert_eq!(head(&db, "main"), base);
    Ok(())
}

#[test]
fn copied_file_retains_fork_and_evidence() -> Result<()> {
    let dir = tempdir().unwrap();
    let path = dir.path().join("source.graph");
    let copy = dir.path().join("copy.graph");
    let db = Store::create(&path)?;
    let id = db.graph_id();
    let base = apply(
        &db,
        "main",
        [
            Mutation::PutEdge(edge(u128::MAX, 2)),
            Mutation::PutNode(node(1)),
            Mutation::PutNode(node(2)),
        ],
    )?;
    db.fork("agent", base)?;
    let pinned = db.snapshot("agent", AsOf::Head)?;
    let changed = apply(&db, "agent", [Mutation::PutEdge(edge(u128::MAX, 1))])?;
    assert_eq!(pinned.incoming(NodeId(2))?, [edge(u128::MAX, 2)]);
    drop(pinned);
    drop(db);
    std::fs::copy(path, &copy).unwrap();
    let db = Store::open(copy)?;
    assert_eq!(id, db.graph_id());
    assert_eq!(head(&db, "main"), base);
    assert_eq!(head(&db, "agent"), changed);
    assert!(matches!(
        db.snapshot("main", AsOf::Revision(changed)),
        Err(Error::UnknownRevision)
    ));
    assert_eq!(
        db.snapshot("agent", AsOf::Revision(base))?
            .incoming(NodeId(2))?,
        [edge(u128::MAX, 2)]
    );
    let view = db.snapshot("agent", AsOf::Head)?;
    assert!(view.incoming(NodeId(2))?.is_empty());
    assert_eq!(view.incoming(NodeId(1))?, [edge(u128::MAX, 1)]);
    assert_eq!(
        db.diff(base, changed)?.edges,
        [Change {
            before: Some(edge(u128::MAX, 2)),
            after: Some(edge(u128::MAX, 1))
        }]
    );
    Ok(())
}

#[test]
fn stale_and_invalid_transactions_never_publish() -> Result<()> {
    let dir = tempdir().unwrap();
    let db = Store::create(dir.path().join("db.graph"))?;
    let initial = head(&db, "main");
    let mut stale = db.begin("main", initial)?;
    stale.stage(Mutation::PutNode(node(3)))?;
    let last = apply(
        &db,
        "main",
        [
            Mutation::PutNode(node(1)),
            Mutation::PutNode(node(2)),
            Mutation::PutEdge(edge(1, 2)),
        ],
    )?;
    assert_eq!(
        stale.commit(),
        Err(Error::StaleHead {
            expected: initial,
            actual: last
        })
    );
    for id in [1, 2] {
        assert_eq!(
            apply(
                &db,
                "main",
                [Mutation::PutNode(node(4)), Mutation::DeleteNode(NodeId(id))]
            ),
            Err(Error::DanglingEdge(EdgeId(1)))
        );
    }
    let mut aborted = db.begin("main", last)?;
    aborted.stage(Mutation::DeleteEdge(EdgeId(1)))?;
    aborted.abort();
    let view = db.snapshot("main", AsOf::Head)?;
    assert_eq!(view.revision(), last);
    for id in [3, 4] {
        assert!(view.node(NodeId(id))?.is_none());
    }
    apply(
        &db,
        "main",
        [
            Mutation::DeleteNode(NodeId(2)),
            Mutation::DeleteEdge(EdgeId(1)),
        ],
    )?;
    assert_eq!(view.edge(EdgeId(1))?, Some(edge(1, 2)));
    Ok(())
}

#[test]
fn seeded_edge_edits_match_independent_maps() -> Result<()> {
    let dir = tempdir().unwrap();
    let db = Store::create(dir.path().join("db.graph"))?;
    let root = apply(&db, "main", (1..=4).map(|id| Mutation::PutNode(node(id))))?;
    db.fork("other", root)?;
    let mut maps = [BTreeMap::new(), BTreeMap::new()];
    let mut seed = 42u64;
    for _ in 0..64 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let index = (seed >> 63) as usize;
        let id = u128::from(seed >> 32) % 10;
        let branch = ["main", "other"][index];
        let op = if seed % 5 == 0 {
            maps[index].remove(&id);
            Mutation::DeleteEdge(EdgeId(id))
        } else {
            let e = edge(id, 1 + u128::from(seed >> 16) % 4);
            maps[index].insert(id, e.clone());
            Mutation::PutEdge(e)
        };
        apply(&db, branch, [op])?;
        for (name, map) in ["main", "other"].into_iter().zip(&maps) {
            let view = db.snapshot(name, AsOf::Head)?;
            for target in 1..=4 {
                assert_eq!(
                    view.incoming(NodeId(target))?,
                    map.values()
                        .filter(|e| e.to == NodeId(target))
                        .cloned()
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    Ok(())
}
