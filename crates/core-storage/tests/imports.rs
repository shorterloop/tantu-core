use core_storage::*;
use graph_model::*;

fn doc(i: u128, v: u64) -> SourceChange {
    let id = NodeId(i);
    SourceChange {
        id,
        version: v,
        document: Some(Node {
            id,
            labels: Default::default(),
            facts: Facts {
                properties: [
                    ("confirmed".into(), Value::Boolean(true)),
                    ("extraction".into(), Value::Text("manual".into())),
                ]
                .into(),
                evidence: vec![Evidence {
                    source: format!("deck-{i}"),
                    version: v.to_string(),
                    locator: Default::default(),
                    observed_at: Some(Instant(1)),
                }],
                ..Default::default()
            },
        }),
    }
}
fn batch(cursor: u64, changes: Vec<SourceChange>) -> ImportBatch {
    ImportBatch {
        stream: 9,
        cursor,
        previous: cursor - 1,
        changes,
    }
}
#[test]
fn restart_partial_scan_conflict_fork_and_removal() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("graph");
    let first = || batch(1, vec![doc(1, 1), doc(2, 1)]);
    let a = Store::create(&p)?.import_batch("main", first())?;
    let db = Store::open(&p)?;
    assert_eq!(db.import_batch("main", first())?, a);
    assert_eq!(
        db.import_batch("main", batch(1, vec![doc(1, 1)])),
        Err(Error::ImportConflict)
    );
    db.fork("draft", a)?;
    let b = db.import_batch("main", batch(2, vec![doc(1, 2)]))?;
    assert_eq!(db.diff(a, b)?.nodes.len(), 1);
    assert_eq!(
        db.import_batch("main", batch(3, vec![doc(2, 2), doc(1, 1)])),
        Err(Error::ImportConflict)
    );
    let draft = db.snapshot("draft", AsOf::Head)?;
    let view = db.snapshot("main", AsOf::Head)?;
    assert_eq!(draft.import_cursor(9)?, 1);
    assert_eq!(view.import_cursor(9)?, 2);
    assert_eq!(view.node(NodeId(2))?, draft.node(NodeId(2))?);
    let old = &draft.node(NodeId(1))?.unwrap().facts.evidence[0];
    assert!(draft.citation_current(NodeId(1), old)?);
    assert!(!view.citation_current(NodeId(1), old)?);
    let remove = || {
        batch(
            3,
            vec![SourceChange {
                document: None,
                ..doc(1, 3)
            }],
        )
    };
    let c = db.import_batch("main", remove())?;
    assert_eq!(db.import_batch("main", remove())?, c);
    assert!(db.snapshot("main", AsOf::Head)?.node(NodeId(1))?.is_none());
    assert_eq!(
        db.import_batch("main", batch(4, vec![doc(1, 2)])),
        Err(Error::ImportConflict)
    );
    Ok(())
}

#[test]
fn purge_suppresses_import_until_authorized() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("graph");
    let mut old = [0; 32];
    let mut new = [0; 32];
    getrandom::fill(&mut old).unwrap();
    getrandom::fill(&mut new).unwrap();
    Store::create_with_key(&p, Some(&old))?.import_batch("main", batch(1, vec![doc(1, 1)]))?;
    Store::rewrite_protected(&p, &old, &new, &[NodeId(1)].into())?;
    let db = Store::open_with_key(&p, Some(&new))?;
    assert_eq!(
        db.import_batch("main", batch(2, vec![doc(1, 2)])),
        Err(Error::ForgottenSource)
    );
    db.authorize_reimport(NodeId(1))?;
    db.import_batch("main", batch(2, vec![doc(1, 2)]))?;
    Ok(())
}
