use tantu::*;

fn node(db: &Graph) -> Result<NodeId> {
    db.node("Module", Properties::new())
}

#[test]
fn parallel_edges_and_loops_count_at_the_right_level() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("direct.graph"))?;
    let a = node(&db)?;
    let b = node(&db)?;
    let first = db.connect(a, "uses", b)?;
    let second = db.connect(a, "uses", b)?;
    let reverse = db.connect(b, "uses", a)?;
    let loop_id = db.connect(a, "uses", a)?;
    db.connect(a, "owns", b)?;
    let both = db.query(a, "uses").direction(Direction::Both);
    let edges = both.edges(4)?;
    let mut ids = [first, second, reverse, loop_id];
    ids.sort();
    assert_eq!(edges.items.iter().map(|e| e.id).collect::<Vec<_>>(), ids);
    assert!(!edges.truncated);
    assert!(both.edges(3)?.truncated);
    assert_eq!(both.neighbors(2)?.items.len(), 2);
    assert!(!both.neighbors(2)?.truncated);
    assert!(both.neighbors(1)?.truncated);
    assert_eq!(both.traverse(10, 1)?.items[0].nodes, [a, b]);
    assert!(!both.traverse(10, 1)?.truncated);
    let incoming = db.query(b, "uses").direction(Direction::Incoming);
    assert_eq!(
        incoming.neighbors(1)?,
        Matches {
            items: vec![a],
            truncated: false
        }
    );
    assert_eq!(incoming.edges(2)?.items.len(), 2);
    assert_eq!(db.query(b, "uses").edges(1)?.items[0].id, reverse);
    db.delete(reverse)?;
    assert!(!db.query(b, "uses").edges(0)?.truncated);
    assert_eq!(both.edges(4)?.items.len(), 3);
    Ok(())
}

#[test]
fn shortest_paths_are_repeatable_across_reopen() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deps.graph");
    let db = Graph::create(&path)?;
    let a = node(&db)?;
    let b = node(&db)?;
    let c = node(&db)?;
    let d = node(&db)?;
    let ab = db.connect(b, "uses", a)?;
    let ac = db.connect(c, "uses", a)?;
    db.connect(d, "uses", b)?;
    db.connect(d, "uses", c)?;
    db.connect(a, "uses", d)?;
    let paths = db
        .query(a, "uses")
        .direction(Direction::Incoming)
        .traverse(usize::MAX, usize::MAX)?;
    assert_eq!(paths.items.len(), 3);
    assert!(!paths.truncated);
    let via = if ab < ac { b } else { c };
    assert_eq!(paths.items[2].nodes, [a, via, d]);
    assert_eq!(paths.items[2].edges[0].from, via);
    assert_eq!(paths.items[2].edges[0].to, a);
    drop(db);
    let db = Graph::open(path)?;
    let q = db.query(a, "uses").direction(Direction::Incoming);
    assert_eq!(q.traverse(2, 3)?, paths);
    assert!(!q.traverse(1, 2)?.truncated);
    let page = q.traverse(2, 2)?;
    assert_eq!(page.items, paths.items[..2]);
    assert!(page.truncated);
    assert!(q.traverse(1, 0)?.truncated);
    assert!(!q.traverse(0, 0)?.truncated);
    assert!(q.neighbors(0)?.truncated);
    assert!(q.edges(0)?.truncated);
    Ok(())
}

#[test]
fn filters_prune_every_hop_and_require_typed_equality() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let db = Graph::create_with_key(dir.path().join("filter.graph"), &key)?;
    let root = node(&db)?;
    let mid = node(&db)?;
    let end = node(&db)?;
    let one = db.connect(root, "uses", mid)?;
    let two = db.connect(mid, "uses", end)?;
    let q = db
        .query(root, "uses")
        .node_property("live", true)
        .edge_property("weight", 1)
        .edge_property("scope", "runtime");
    for id in [one, two] {
        db.set(id, "weight", 1)?;
        db.set(id, "scope", "runtime")?;
    }
    db.set(end, "live", true)?;
    assert!(!q.traverse(3, 0)?.truncated);
    db.set(mid, "live", "true")?;
    assert!(q.neighbors(10)?.items.is_empty());
    db.set(mid, "live", true)?;
    assert_eq!(q.traverse(2, 2)?.items.len(), 2);
    db.set(two, "weight", "1")?;
    assert_eq!(q.traverse(2, 2)?.items.len(), 1);
    db.remove(one, "scope")?;
    assert!(!q.edges(0)?.truncated);
    assert!(matches!(
        db.query(root, " ").edges(1),
        Err(Error::InvalidName)
    ));
    assert!(matches!(
        db.query(root, "uses").node_property("", true).neighbors(2),
        Err(Error::InvalidName)
    ));
    db.delete(two)?;
    db.delete(end)?;
    assert!(
        matches!(db.query(end,"uses").traverse(0,0),Err(Error::Missing(Entity::Node(id))) if id==end)
    );
    Ok(())
}
