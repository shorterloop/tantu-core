use std::{path::Path, process::Command};

fn run(file: &Path, command: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_graphdb"))
        .arg(command)
        .arg(file)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    out.stdout
}

#[test]
fn copied_build_fixture_rebuilds_without_sidecars() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("build");
    run(&file, "demo", &[]);
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/fixtures/deck.json");
    let query = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/fixtures/query.json"
    );
    let import = || run(&file, "ingest", &["handoff", input]);
    assert_eq!(import(), import());
    let other = tempfile::tempdir().unwrap();
    let copy = other.path().join("copy");
    std::fs::copy(&file, &copy).unwrap();
    for command in ["hybrid", "search"] {
        let args = [
            "handoff",
            if command == "hybrid" {
                query
            } else {
                "activation"
            },
        ];
        let results = run(&file, command, &args);
        assert_eq!(results, run(&copy, command, &args));
        let json: serde_json::Value = serde_json::from_slice(&results).unwrap();
        assert!(
            json["hits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["id"] == 8101 && h["evidence"][0]["locator"]["slide"]["Integer"] == 6)
        );
    }
    let main = run(&copy, "hybrid", &["main", query]);
    assert!(!String::from_utf8(main).unwrap().contains("deck-01"));
}
