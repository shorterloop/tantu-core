use core_storage::{AsOf, GraphStore, Mutation, Snapshot, Store, Transaction};
use std::io::ErrorKind;
use tantu::*;

#[test]
fn simultaneous_first_opens_preserve_successful_writes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("race.graph");
    let start = std::sync::Barrier::new(2);
    let results = std::thread::scope(|s| {
        let open = || -> Result<_> {
            start.wait();
            let db = Graph::open_or_create(&path)?;
            Ok((db.id(), db.node("Person", Properties::new())?))
        };
        let other = s.spawn(open);
        [open(), other.join().unwrap()]
    });
    assert!(results.iter().any(Result::is_ok), "{results:?}");
    let db = Graph::open(&path)?;
    for (graph, node) in results.into_iter().flatten() {
        assert_eq!(db.id(), graph);
        assert!(db.get_node(node)?.is_some());
    }
    Ok(())
}

#[test]
fn automatic_commits_reopen_and_history() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contacts.graph");
    let db = Graph::open_or_create(&path)?;
    let identity = db.id();
    let p = db.node("Person", [("name", "Mira")])?;
    let c = db.node("Company", [("name", "Cedar")])?;
    let edge = db.connect(p, "WORKS_AT", c)?;
    let before = db.revision()?;
    assert_eq!(before, RevisionId(3));
    db.set(p, "name", "Mira Lee")?;
    db.set(edge, "current", true)?;
    db.set(edge, "since", Instant(10))?;
    db.set(p, "bytes", vec![1u8, 2])?;
    db.set(p, "count", 4)?;
    let head = db.revision()?;
    db.set(p, "count", 4)?;
    assert_eq!(db.remove(p, "absent")?, None);
    assert_eq!(db.revision()?, head);
    drop(db);
    let db = Graph::open_or_create(&path)?;
    assert_eq!(db.id(), identity);
    assert_eq!(db.neighbors(p, "WORKS_AT")?, [c]);
    assert!(db.neighbors(c, "WORKS_AT")?.is_empty());
    assert_eq!(
        db.get_node(p)?.unwrap().facts.properties["name"],
        Value::from("Mira Lee")
    );
    assert_eq!(db.remove(p, "count")?, Some(Value::Integer(4)));
    assert_eq!(
        db.remove(edge, "since")?,
        Some(Value::Timestamp(Instant(10)))
    );
    assert_eq!(
        db.get_edge(edge)?.unwrap().facts.properties["current"],
        Value::Boolean(true)
    );
    drop(db);
    let store = Store::open(&path)?;
    let old = store.snapshot("main", AsOf::Revision(before))?;
    assert_eq!(
        old.node(p)?.unwrap().facts.properties["name"],
        Value::from("Mira")
    );
    assert!(old.edge(edge)?.unwrap().facts.properties.is_empty());
    Ok(())
}

#[test]
fn batch_sees_staged_updates_and_deletes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("contacts.graph"))?;
    let (a, b, link) = db.write(|tx| {
        let a = tx.node("Person", [("name", "Mira")])?;
        let b = tx.node("Person", [("name", "Mira")])?;
        assert_ne!(a, b);
        let link = tx.connect(a, "KNOWS", b)?;
        tx.set(link, "friend", true)?;
        tx.set(a, "name", "")?;
        assert_eq!(
            tx.get_node(a)?.unwrap().facts.properties["name"],
            Value::from("")
        );
        assert_eq!(
            tx.get_edge(link)?.unwrap().facts.properties["friend"],
            Value::Boolean(true)
        );
        assert!(db.get_node(a)?.is_none());
        Ok((a, b, link))
    })?;
    assert_eq!(db.revision()?, RevisionId(1));
    let second = db.connect(a, "KNOWS", b)?;
    let self_link = db.connect(a, "KNOWS", a)?;
    let mut expected = vec![a, b];
    expected.sort();
    assert_eq!(db.neighbors(a, "KNOWS")?, expected);
    let head = db.revision()?;
    assert!(matches!(
        db.delete(b),
        Err(Error::Storage(StorageError::DanglingEdge(_)))
    ));
    assert_eq!(db.revision()?, head);
    db.write(|tx| {
        tx.delete(b)?;
        tx.delete(link)?;
        tx.delete(second)?;
        assert_eq!(tx.get_node(b)?, None);
        assert_eq!(tx.get_edge(link)?, None);
        Ok(())
    })?;
    assert_eq!(db.neighbors(a, "KNOWS")?, [a]);
    assert!(db.get_node(b)?.is_none());
    assert!(db.get_edge(link)?.is_none());
    assert!(db.get_edge(self_link)?.is_some());
    Ok(())
}

#[test]
fn invalid_or_aborted_batch_never_publishes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("a.graph"))?;
    let before = db.revision()?;
    assert_eq!(db.node(" ", Properties::new()), Err(Error::InvalidName));
    assert_eq!(
        db.node("N", [("x", 1), ("x", 2)]),
        Err(Error::DuplicateProperty)
    );
    assert_eq!(
        db.write(|tx| {
            let p = tx.node("Person", Properties::new())?;
            let _ignored = tx.connect(p, "KNOWS", NodeId(123));
            Ok(())
        }),
        Err(Error::Aborted)
    );
    assert_eq!(
        db.write::<()>(|tx| {
            tx.node("Person", Properties::new())?;
            Err(Error::Aborted)
        }),
        Err(Error::Aborted)
    );
    assert_eq!(db.revision()?, before);
    Ok(())
}

#[test]
fn stale_writer_is_never_replayed() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("a.graph"))?;
    let id = db.node("Person", [("name", "Original")])?;
    let mut calls = 0;
    let result = db.write(|tx| {
        calls += 1;
        tx.set(id, "name", "Stale")?;
        db.set(id, "name", "Winner")
    });
    assert!(matches!(
        result,
        Err(Error::Storage(StorageError::StaleHead { .. }))
    ));
    assert_eq!(calls, 1);
    assert_eq!(
        db.get_node(id)?.unwrap().facts.properties["name"],
        Value::from("Winner")
    );
    Ok(())
}

#[test]
fn never_replace_existing_files() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.graph");
    assert!(matches!(
        Graph::open(&path),
        Err(Error::File(ErrorKind::NotFound))
    ));
    assert!(!path.exists());
    for bytes in [b"".as_slice(), b"other application data"] {
        std::fs::write(&path, bytes).unwrap();
        assert!(Graph::create(&path).is_err());
        assert!(Graph::open_or_create(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    let protected = dir.path().join("protected.graph");
    let mut key = [0; 32];
    let mut other_key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    getrandom::fill(&mut other_key).unwrap();
    let graph = Graph::create_with_key(&protected, &key)?;
    let id = graph.node("Example", Properties::new())?;
    drop(graph);
    assert!(Graph::open_or_create(&protected).is_err());
    assert!(Graph::open_with_key(&protected, &other_key).is_err());
    assert!(
        Graph::open_with_key(&protected, &key)?
            .get_node(id)?
            .is_some()
    );
    Ok(())
}

#[test]
fn patch_preserves_existing_metadata() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.graph");
    let store = Store::create(&path)?;
    let mut tx = store.begin_head("main")?;
    let mut n = Node {
        id: NodeId(5),
        labels: ["Person".into(), "Staff".into()].into(),
        facts: Facts {
            properties: [("name".into(), Value::from("Mira"))].into(),
            validity: Validity::new(Some(Instant(42)), None).unwrap(),
            evidence: vec![Evidence {
                source: "fixture".into(),
                version: "1".into(),
                locator: Default::default(),
                observed_at: None,
            }],
        },
    };
    tx.stage(Mutation::PutNode(n.clone()))?;
    tx.commit()?;
    drop(store);
    let db = Graph::open(path)?;
    db.set(n.id, "active", true)?;
    n.facts
        .properties
        .insert("active".into(), Value::Boolean(true));
    assert_eq!(db.get_node(n.id)?, Some(n));
    Ok(())
}
