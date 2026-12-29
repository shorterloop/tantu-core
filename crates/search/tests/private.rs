use core_storage::*;
use graph_model::*;
use search::*;

fn key() -> [u8; 32] {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}
fn query() -> Embedding<'static> {
    Embedding {
        model: "fixture",
        values: &[1., 0.],
        metric: Metric::Cosine,
    }
}
fn seed(db: &Store, branch: &str, id: u128, label: &str) -> Result<RevisionId> {
    let mut node = Node {
        id: NodeId(id),
        labels: [label.to_owned()].into(),
        facts: Facts::default(),
    };
    query().attach(&mut node)?;
    let mut tx = db.begin(branch, db.snapshot(branch, AsOf::Head)?.revision())?;
    tx.stage(Mutation::PutNode(node))?;
    tx.commit()
}
fn verify(v: &View, expected: &[&str]) -> Result<()> {
    let text = Search::build(v, None)?;
    for marker in ["albacore", "bluefish", "coral", "dolphin"] {
        assert_eq!(
            text.keywords(marker, 10)?.len(),
            usize::from(expected.contains(&marker))
        );
    }
    let index = Hybrid::build(text, "fixture", Metric::Cosine, 2)?;
    for mode in [Mode::Approximate, Mode::Exact] {
        let hits = index.retrieve("albacore", query(), 10, mode)?;
        assert_eq!(hits.len(), expected.len());
        for hit in hits {
            assert!(hit.paths.is_empty());
            assert!(expected.contains(&hit.node.labels.first().unwrap().as_str()));
        }
    }
    Ok(())
}

#[test]
fn separate_files_fork_copy_rebuild_and_purge() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("first");
    let (a, b, c, new) = (key(), key(), key(), key());
    let first = Store::create_with_key(&path, Some(&a))?;
    let second = Store::create_with_key(dir.path().join("second"), Some(&b))?;
    let shared = Store::create_with_key(dir.path().join("shared"), Some(&c))?;
    let head = seed(&first, "main", 1, "albacore")?;
    first.fork("draft", head)?;
    seed(&first, "draft", 2, "dolphin")?;
    seed(&second, "main", 1, "bluefish")?;
    seed(&shared, "main", 1, "coral")?;
    let plan = first.preview_purge(&[NodeId(1)].into())?;
    verify(&first.snapshot("main", AsOf::Head)?, &["albacore"])?;
    drop(first);
    let other = tempfile::tempdir().unwrap();
    let copy = other.path().join("copy");
    std::fs::copy(&path, &copy).unwrap();
    assert!(Store::inspect_with_key(&copy, "main", Some(&b)).is_err());
    verify(
        &Store::inspect_with_key(&copy, "main", Some(&a))?,
        &["albacore"],
    )?;
    verify(
        &Store::inspect_with_key(&copy, "draft", Some(&a))?,
        &["albacore", "dolphin"],
    )?;
    Store::apply_purge(&copy, &a, &new, &plan)?;
    verify(
        &Store::inspect_at(&copy, "main", AsOf::Revision(head), Some(&new))?,
        &[],
    )?;
    verify(
        &Store::inspect_with_key(&copy, "draft", Some(&new))?,
        &["dolphin"],
    )?;
    verify(&second.snapshot("main", AsOf::Head)?, &["bluefish"])?;
    verify(&shared.snapshot("main", AsOf::Head)?, &["coral"])?;
    Ok(())
}
