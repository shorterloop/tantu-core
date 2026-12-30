use tantu::*;

#[test]
fn pinned_reads_survive_new_commits_and_exact_history_reopens() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tasks.graph");
    let db = Graph::create(&file)?;
    let (task, alice, bob, old) = db.write(|tx| {
        let task = tx.node("Task", [("status", "open")])?;
        let alice = tx.node("Person", Properties::new())?;
        let bob = tx.node("Person", Properties::new())?;
        Ok((task, alice, bob, tx.connect(task, "owner", alice)?))
    })?;
    let pinned = db.view()?;
    let before = pinned.revision();
    let time = pinned.recorded_time()?;
    assert_eq!(db.recorded_at(time)?.revision(), before);
    assert!(matches!(
        db.recorded_at(Instant(i64::MIN)),
        Err(Error::Storage(StorageError::UnknownRevision))
    ));
    let live = db.query(task, "owner");
    let saved = pinned.query(task, "owner");
    db.write(|tx| {
        tx.delete(old)?;
        tx.connect(task, "owner", bob)?;
        tx.set(task, "status", "assigned")
    })?;
    let after = db.revision()?;
    assert_eq!(live.neighbors(10)?.items, [bob]);
    assert_eq!(saved.traverse(1, 10)?.items[0].nodes, [task, alice]);
    assert_eq!(pinned.neighbors(task, "owner")?, [alice]);
    assert_eq!(pinned.get_edge(old)?.unwrap().to, alice);
    assert!(db.get_edge(old)?.is_none());
    assert_eq!(pinned.history(), [RevisionId(0), before]);
    assert_eq!(db.view()?.history(), [RevisionId(0), before, after]);
    let changes = db.diff(before, after)?;
    assert_eq!(changes.nodes.len(), 1);
    assert_eq!(changes.nodes[0].before, pinned.get_node(task)?);
    assert_eq!(changes.nodes[0].after, db.get_node(task)?);
    assert_eq!(changes.edges.len(), 2);
    drop(pinned);
    drop(db);
    let db = Graph::open(file)?;
    assert_eq!(db.at(before)?.neighbors(task, "owner")?, [alice]);
    assert_eq!(db.at(before)?.recorded_time()?, time);
    assert_eq!(db.diff(before, after)?, changes);
    Ok(())
}

#[test]
fn effective_intervals_filter_edges_and_both_endpoints_inside_a_revision() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("valid.graph"))?;
    let (a, b, e) = db.write(|tx| {
        let a = tx.node("A", Properties::new())?;
        let b = tx.node("B", Properties::new())?;
        let e = tx.connect(a, "link", b)?;
        tx.set_validity(a, Validity::new(Some(Instant(2)), None).unwrap())?;
        tx.set_validity(b, Validity::new(None, Some(Instant(6))).unwrap())?;
        Ok((a, b, e))
    })?;
    let original = db.recorded_at(db.view()?.recorded_time()?)?;
    let interval = Validity::new(Some(Instant(3)), Some(Instant(5))).unwrap();
    db.set_validity(e, interval)?;
    let rev = db.revision()?;
    db.set_validity(e, interval)?;
    assert_eq!(db.revision()?, rev);
    for t in 1..=6 {
        let q = original.query(a, "link").effective_at(Instant(t));
        assert_eq!(q.edges(0)?.truncated, (2..6).contains(&t));
        assert_eq!(q.traverse(2, 0)?.truncated, (2..6).contains(&t));
        let current = db.query(a, "link").effective_at(Instant(t));
        assert_eq!(current.neighbors(0)?.truncated, (3..5).contains(&t));
    }
    assert_eq!(db.neighbors(a, "link")?, [b]);
    Ok(())
}

#[test]
fn merge_guards_both_heads_and_keeps_branches_isolated() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("merge.graph"))?;
    let id = db.node("Task", [("owner", "A")])?;
    let base = db.revision()?;
    db.fork("draft", base)?;
    assert_eq!(db.branches()?.len(), 2);
    assert_eq!(
        db.fork("draft", base),
        Err(Error::Storage(StorageError::BranchExists))
    );
    assert!(matches!(
        db.snapshot("missing", AsOf::Head),
        Err(Error::Storage(StorageError::UnknownBranch))
    ));
    db.write_on("draft", |tx| tx.set(id, "owner", "B"))?;
    let draft = db.snapshot("draft", AsOf::Head)?;
    assert_eq!(db.revision()?, base);
    assert!(matches!(
        db.at(draft.revision()),
        Err(Error::Storage(StorageError::UnknownRevision))
    ));
    let plan = db.preview_merge("draft", "main")?;
    assert_eq!(plan.base(), base);
    assert_eq!(plan.source().unwrap().head, draft.revision());
    assert_eq!(plan.target().head, base);
    assert_eq!(plan.changes(), &db.diff(base, draft.revision())?);
    db.write_on("draft", |tx| tx.set(id, "owner", "C"))?;
    assert!(matches!(
        plan.apply(),
        Err(Error::Storage(StorageError::StaleHead { .. }))
    ));
    assert_eq!(db.revision()?, base);
    let plan = db.preview_merge("draft", "main")?;
    db.set(id, "priority", 1)?;
    let target = db.revision()?;
    assert_eq!(
        plan.apply(),
        Err(Error::Storage(StorageError::StaleHead {
            expected: base,
            actual: target
        }))
    );
    assert_eq!(db.revision()?, target);
    drop(db.preview_merge("draft", "main")?);
    assert_eq!(db.revision()?, target);
    let merged = db.preview_merge("draft", "main")?.apply()?;
    let n = db.at(merged)?.get_node(id)?.unwrap();
    assert_eq!(n.facts.properties["owner"], Value::from("C"));
    assert_eq!(n.facts.properties["priority"], Value::from(1));
    db.write_on("draft", |tx| tx.set(id, "owner", "D"))?;
    db.set(id, "owner", "E")?;
    let conflict = db.preview_merge("draft", "main")?;
    assert_eq!(conflict.conflicts()[0].field, "property/owner");
    assert_eq!(
        conflict.apply(),
        Err(Error::Storage(StorageError::Conflicts))
    );
    Ok(())
}

#[test]
fn revert_appends_history_and_refuses_overlapping_edits() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Graph::create(dir.path().join("undo.graph"))?;
    let id = db.node("Task", [("owner", "A")])?;
    let original = db.revision()?;
    db.set(id, "owner", "B")?;
    let mistake = db.revision()?;
    let stale = db.preview_revert("main", mistake)?;
    assert!(stale.source().is_none());
    db.set(id, "priority", 2)?;
    assert!(matches!(
        stale.apply(),
        Err(Error::Storage(StorageError::StaleHead { .. }))
    ));
    let corrected = db.preview_revert("main", mistake)?.apply()?;
    assert!(corrected > mistake);
    for (r, value) in [(original, "A"), (mistake, "B"), (corrected, "A")] {
        assert_eq!(
            db.at(r)?.get_node(id)?.unwrap().facts.properties["owner"],
            Value::from(value)
        );
    }
    assert_eq!(
        db.get_node(id)?.unwrap().facts.properties["priority"],
        Value::from(2)
    );
    db.set(id, "owner", "C")?;
    let latest = db.revision()?;
    let plan = db.preview_revert("main", mistake)?;
    assert_eq!(plan.conflicts()[0].entity, Entity::Node(id));
    assert_eq!(plan.apply(), Err(Error::Storage(StorageError::Conflicts)));
    assert_eq!(db.revision()?, latest);
    Ok(())
}
