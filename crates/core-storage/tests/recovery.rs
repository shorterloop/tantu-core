use core_storage::*;
// Synthetic fixture only. The child inherits the parent's test mode.
fn fixture_key() -> Option<&'static [u8; 32]> {
    std::env::var_os("TANTU_TEST_PROTECTED").map(|_| &[37; 32])
}
use graph_model::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

fn node(id: u128) -> Mutation {
    Mutation::PutNode(Node {
        id: NodeId(id),
        labels: Default::default(),
        facts: Default::default(),
    })
}

#[test]
#[ignore = "child process for recovery"]
fn writer() -> Result<()> {
    let path = std::env::var_os("TANTU_CRASH_FIXTURE").expect("test path");
    let db = Store::open_with_key(path, fixture_key())?;
    let head = db.snapshot("main", AsOf::Head)?.revision();
    let mut first = db.begin("main", head)?;
    first.stage(node(1))?;
    let ack = first.commit()?;
    let mut next = db.begin("main", ack)?;
    next.stage(node(2))?;
    for i in 0..256 {
        next.stage(Mutation::PutEdge(Edge {
            id: EdgeId(i),
            from: NodeId(1),
            to: NodeId(2),
            kind: "owns".into(),
            facts: Default::default(),
        }))?;
    }
    println!("\nACK {}", ack.0);
    std::io::stdout().flush().unwrap();
    next.commit()?;
    std::thread::sleep(Duration::from_secs(30));
    Ok(())
}

#[test]
fn recovery() -> Result<()> {
    let cycles = std::env::var("TANTU_CRASH_CYCLES")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(3);
    let mut seed = 42u64;
    let mut committed = 0;
    for _ in 0..cycles {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.graph");
        drop(Store::create_with_key(&path, fixture_key())?);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "writer", "--nocapture"])
            .env("TANTU_CRASH_FIXTURE", &path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        let ack = loop {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "child exited before acknowledgement"
            );
            if let Some(value) = line.trim().strip_prefix("ACK ") {
                break RevisionId(value.parse().unwrap());
            }
        };
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        std::thread::sleep(Duration::from_micros((seed >> 32) % 8000));
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        let db = Store::open_with_key(&path, fixture_key())?;
        let prior = db.snapshot("main", AsOf::Revision(ack))?;
        assert!(prior.node(NodeId(1))?.is_some());
        assert!(prior.node(NodeId(2))?.is_none());
        let current = db.snapshot("main", AsOf::Head)?;
        let published = current.revision() != ack;
        committed += usize::from(published);
        assert_eq!(current.node(NodeId(2))?.is_some(), published);
        assert_eq!(
            current.incoming(NodeId(2))?.len(),
            if published { 256 } else { 0 }
        );
        for i in 0..256 {
            assert_eq!(current.edge(EdgeId(i))?.is_some(), published);
        }
        if published {
            let mut check = db.begin("main", current.revision())?;
            check.stage(Mutation::DeleteNode(NodeId(1)))?;
            assert!(matches!(check.commit(), Err(Error::DanglingEdge(_))));
        }
    }
    println!("{cycles} forced stops, {committed} second commits survived");
    Ok(())
}
