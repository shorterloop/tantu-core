use core_storage::*;
use graph_model::*;
use search::Search;

fn item(id: u128, text: &str) -> Node {
    Node {
        id: NodeId(id),
        labels: ["Note".into()].into(),
        facts: Facts {
            properties: [("body".into(), Value::Text(text.into()))].into(),
            validity: Validity::new(None, Some(Instant(20))).unwrap(),
            evidence: vec![Evidence {
                source: "deck".into(),
                version: "3".into(),
                locator: [("slide".into(), Value::Integer(6))].into(),
                observed_at: None,
            }],
        },
    }
}

#[test]
fn keyword_phrase_and_snapshot_isolation() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.graph");
    let db = Store::create(&path)?;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for (id, text) in [
        (u128::MAX, "bulk import"),
        (3, "bulk import"),
        (1, "bulk spreadsheet import"),
    ] {
        tx.stage(Mutation::PutNode(item(id, text)))?;
    }
    let first = tx.commit()?;
    db.fork("other", first)?;
    let view = db.snapshot("other", AsOf::Head)?;
    let index = Search::build(&view, Some(Instant(19)))?;
    assert_eq!(index.keywords("bulk import", 10)?.len(), 3);
    let phrase = index.keywords("\"bulk import\"", 10)?;
    assert_eq!(phrase.len(), 2);
    assert_eq!(phrase[0].node.id, NodeId(3));
    assert_eq!(phrase[0].node.facts.evidence[0].version, "3");
    let mut tx = db.begin("other", first)?;
    tx.stage(Mutation::DeleteNode(NodeId(3)))?;
    tx.stage(Mutation::PutNode(item(1, "secret-sibling")))?;
    tx.commit()?;
    assert!(index.keywords("secret", 1)?.is_empty());
    assert!(
        Search::build(&view, Some(Instant(20)))?
            .keywords("import", 10)?
            .is_empty()
    );
    drop(index);
    drop(view);
    drop(db);
    let copy = dir.path().join("copy.graph");
    std::fs::copy(path, &copy).unwrap();
    let db = Store::open(copy)?;
    for (branch, at, count) in [
        ("main", AsOf::Head, 3),
        ("other", AsOf::Head, 1),
        ("other", AsOf::Revision(first), 3),
    ] {
        let view = db.snapshot(branch, at)?;
        assert_eq!(
            Search::build(&view, None)?.keywords("import", 10)?.len(),
            count
        );
    }
    Ok(())
}
use search::{Embedding, Hybrid, Metric, Mode};
fn vector(values: &[f32]) -> Embedding<'_> {
    Embedding {
        values,
        model: "fixture",
        metric: Metric::Cosine,
    }
}
#[test]
fn vectors_fuse_with_text_and_only_expand_current_evidence() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("hybrid.graph"))?;
    let mut tx = db.begin("main", db.snapshot("main", AsOf::Head)?.revision())?;
    for (id, text, v) in [
        (7, "import", [1., 0.]),
        (2, "import", [1., 0.]),
        (3, "pilot", [0., 1.]),
    ] {
        let mut node = item(id, text);
        vector(&v).attach(&mut node)?;
        tx.stage(Mutation::PutNode(node))?;
    }
    for (id, from, to) in [(1, 2, 7), (2, 7, 3)] {
        tx.stage(Mutation::PutEdge(Edge {
            id: EdgeId(id),
            from: NodeId(from),
            to: NodeId(to),
            kind: "evidence".into(),
            facts: Facts::default(),
        }))?;
    }
    tx.commit()?;
    let view = db.snapshot("main", AsOf::Head)?;
    let h = Hybrid::build(Search::build(&view, None)?, "fixture", Metric::Cosine, 2)?;
    for mode in [Mode::Approximate, Mode::Exact] {
        let result = h.retrieve("import", vector(&[1., 0.]), 2, mode)?;
        assert_eq!(result[0].node.id, NodeId(2));
        assert_eq!(result[0].score, 2. / 61.);
        assert_eq!(
            result[0].paths[1].nodes,
            vec![NodeId(2), NodeId(7), NodeId(3)]
        );
    }
    for invalid in [
        vector(&[1.]),
        vector(&[0., 0.]),
        vector(&[f32::NAN, 0.]),
        Embedding {
            model: "wrong",
            ..vector(&[1., 0.])
        },
        Embedding {
            metric: Metric::SquaredL2,
            ..vector(&[1., 0.])
        },
    ] {
        assert!(h.nearest(invalid, 2, Mode::Approximate).is_err());
    }
    Ok(())
}
