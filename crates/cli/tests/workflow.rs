use std::process::Command;

#[test]
fn review_before_applying() {
    let tmp = tempfile::tempdir().unwrap();
    let call = |args: &[&str], ok: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_graphdb"))
            .current_dir(tmp.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            ok,
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if ok {
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
        } else {
            serde_json::Value::Null
        }
    };
    call(&["init", "a.graph"], true);
    call(&["branch", "a.graph", "draft", "main"], true);
    std::fs::write(tmp.path().join("data.json"),r#"{"nodes":[{"id":42,"labels":["person"],"facts":{"properties":{},"validity":[null,null],"evidence":[]}}],"edges":[]}"#).unwrap();
    call(&["import", "a.graph", "draft", "data.json"], true);
    let preview = call(&["merge", "a.graph", "draft", "main"], true);
    assert_eq!(
        preview["changes"],
        call(&["diff", "a.graph", "main", "draft"], true)
    );
    call(
        &["merge", "a.graph", "draft", "main", "--apply", "1", "8"],
        false,
    );
    assert_eq!(
        call(&["export", "a.graph", "main"], true)["nodes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let rev = call(
        &["merge", "a.graph", "draft", "main", "--apply", "1", "0"],
        true,
    );
    assert_eq!(
        call(&["export", "a.graph", "main"], true)["nodes"][0]["id"],
        42
    );
    call(
        &[
            "revert",
            "a.graph",
            "main",
            &rev.to_string(),
            "--apply",
            &rev.to_string(),
        ],
        true,
    );
    assert_eq!(
        call(&["export", "a.graph", "main"], true)["nodes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
