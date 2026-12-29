use std::process::Command;
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_graphdb"))
}
#[test]
fn no_writer_grant_for_main_and_no_protected_mcp() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("graph");
    drop(core_storage::Store::create(&file).unwrap());
    let out = cli()
        .arg("mcp")
        .arg(&file)
        .args(["--writer", "main"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let path = tmp.path().join("sensitive-name");
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    drop(core_storage::Store::create_with_key(&path, Some(&key)).unwrap());
    let out = cli().arg("mcp").arg(&path).output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(
        !String::from_utf8(out.stderr)
            .unwrap()
            .contains("sensitive-name")
    );
}
