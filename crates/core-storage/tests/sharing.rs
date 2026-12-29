use core_storage::*;
// Synthetic fixture only. The child inherits the parent's test mode.
fn fixture_key() -> Option<&'static [u8; 32]> {
    std::env::var_os("TANTU_TEST_PROTECTED").map(|_| &[37; 32])
}
use graph_model::*;
use std::process::Command;
use std::time::{Duration, Instant as Clock};

#[test]
#[ignore = "spawned by the sharing test"]
fn contender() -> Result<()> {
    let path = std::path::PathBuf::from(std::env::var_os("TANTU_RACE_PATH").unwrap());
    let id = std::env::var("TANTU_WRITER")
        .unwrap()
        .parse::<u128>()
        .unwrap();
    let db = Store::open_with_key(&path, fixture_key())?;
    let head = db.snapshot("main", AsOf::Head)?.revision();
    let mut tx = db.begin("main", head)?;
    tx.stage(Mutation::PutNode(Node {
        id: NodeId(id),
        labels: Default::default(),
        facts: Default::default(),
    }))?;
    std::fs::write(path.with_extension(id.to_string()), "ready").unwrap();
    let start = Clock::now();
    while !path.with_extension((3 - id).to_string()).exists() {
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(5));
    }
    match tx.commit() {
        Ok(_) => std::fs::write(path.with_extension(format!("winner{id}")), "ok").unwrap(),
        Err(Error::StaleHead { expected, actual }) => {
            assert_eq!(expected, head);
            assert_ne!(expected, actual);
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

#[test]
fn same_head_has_one_winner_while_reader_stays_pinned() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("race.graph");
    drop(Store::create_with_key(&path, fixture_key())?);
    let pinned = Store::inspect_with_key(&path, "main", fixture_key())?;
    let mut children = [1, 2].map(|id| {
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "contender"])
            .env("TANTU_RACE_PATH", &path)
            .env("TANTU_WRITER", id.to_string())
            .spawn()
            .unwrap()
    });
    for child in &mut children {
        assert!(child.wait().unwrap().success());
    }
    let fresh = Store::inspect_with_key(&path, "main", fixture_key())?;
    let mut count = 0;
    for id in 1..=2 {
        assert!(pinned.node(NodeId(id))?.is_none());
        let won = path.with_extension(format!("winner{id}")).exists();
        assert_eq!(fresh.node(NodeId(id))?.is_some(), won);
        count += usize::from(won);
    }
    assert_eq!(count, 1);
    Ok(())
}
