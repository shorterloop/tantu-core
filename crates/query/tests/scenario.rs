use core_storage::*;
use graph_model::*;
use query::*;
#[test]
fn paths_are_bounded_and_keep_original_direction() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("paths.graph"))?;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for id in 1..=4 {
        tx.stage(Mutation::PutNode(Node {
            id: NodeId(id),
            labels: Default::default(),
            facts: Default::default(),
        }))?;
    }
    for (id, a, b) in [(1, 1, 2), (2, 2, 3), (3, 3, 1), (4, 4, 2), (5, 1, 2)] {
        tx.stage(Mutation::PutEdge(Edge {
            id: EdgeId(id),
            from: NodeId(a),
            to: NodeId(b),
            kind: "works-with".into(),
            facts: Facts {
                validity: Validity::new(None, Some(Instant(15))).unwrap(),
                ..Default::default()
            },
        }))?;
    }
    tx.commit()?;
    let v = db.snapshot("main", AsOf::Head)?;
    let mut p = Pattern::default();
    let a = NodeId(1);
    let b = NodeId(3);
    assert_eq!(p.traverse(&v, a, 10, 10)?.len(), 2);
    assert_eq!(p.traverse(&v, a, 10, 1)?.len(), 1);
    assert!(p.shortest_path(&v, a, b, 1)?.is_none());
    assert_eq!(
        p.shortest_path(&v, a, b, 2)?.unwrap().edges[0].id,
        EdgeId(1)
    );
    assert_eq!(p.common_neighbors(&v, a, NodeId(4))?, [NodeId(2)].into());
    p.direction = Direction::Both;
    assert_eq!(p.shortest_path(&v, a, b, 1)?.unwrap().edges[0].from, b);
    p.effective = Some(Instant(15));
    assert!(p.neighbors(&v, a)?.is_empty());
    Ok(())
}
