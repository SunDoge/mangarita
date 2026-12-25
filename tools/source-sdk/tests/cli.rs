use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(dir: &Path, op: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_manga-source"))
        .arg(op)
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}
fn ok(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn fails(out: Output, why: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains(why), "{stderr}");
}
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    ok(cli(&dir.path().join("plugin"), "init", &[]));
    dir
}
#[test]
fn scaffold_and_exercise_source() {
    let temp = project();
    let dir = &temp.path().join("plugin");
    assert!(!cli(dir, "init", &[]).status.success());
    assert_eq!(ok(cli(dir, "check", &[]))["api"], 1);
    assert_eq!(
        ok(cli(dir, "test", &["--allow-host", "library.example"]))["passed"],
        5
    );
    assert_eq!(
        ok(cli(dir, "search", &["Moon Train", "--page", "2"]))["items"],
        json!([])
    );
    assert_eq!(ok(cli(dir, "detail", &["1"]))["gallery"]["id"], "1");
    assert_eq!(ok(cli(dir, "chapters", &["1"]))[0]["id"], "ch1");
    assert_eq!(
        ok(cli(dir, "pages", &["ch1"]))[0]["url"],
        "https://img.example/1.jpg"
    );
    fails(cli(dir, "search", &["x", "--page", "0"]), "positive");
    fails(cli(dir, "pages", &["absent"]), "missing fixture");
    fails(
        cli(dir, "detail", &["1", "--allow-host", "other.example"]),
        "undeclared",
    );
    fails(
        cli(dir, "detail", &["1", "--allow-host", "img.example"]),
        "allowed domain",
    );
}

#[test]
fn reject_invalid_contract_before_invoking_plugin() {
    let temp = project();
    let dir = &temp.path().join("plugin");
    let script = dir.join("main.tyl");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(&script, original.replace("pub fn pages", "pub fn missing")).unwrap();
    fails(cli(dir, "check", &[]), "invalid export pages");
    fs::write(&script, "pub fn broken( {").unwrap();
    fails(cli(dir, "check", &[]), "main.tyl:1:");
    fs::write(&script, original).unwrap();
    let manifest = dir.join("plugin.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("api = 1", "api = 2"),
    )
    .unwrap();
    fails(cli(dir, "check", &[]), "API 1");
}

#[test]
fn fixture_mismatch_and_untrusted_output_fail() {
    let temp = project();
    let dir = &temp.path().join("plugin");
    let path = dir.join("fixtures.json");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replace("Departure", "Changed")).unwrap();
    fails(cli(dir, "test", &[]), "1/5 failed");
    for url in [
        "https://img.example.other.example/p",
        "http://img.example/p",
        "https://img.example:8443/p",
        "https://user@img.example/p",
    ] {
        fs::write(&path, original.replace("https://img.example/2.jpg", url)).unwrap();
        fails(cli(dir, "pages", &["ch1"]), "allowed domain");
    }
    let mut data: Value = serde_json::from_str(&original).unwrap();
    data["https://library.example/books/1/chapters"] =
        json!(r#"[{"id":"1","title":"A"},{"id":"1","title":"B"}]"#);
    fs::write(&path, data.to_string()).unwrap();
    fails(cli(dir, "chapters", &["1"]), "duplicate id");
}
