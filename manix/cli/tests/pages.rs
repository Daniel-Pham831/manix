use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manix(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_manix")).args(args).env("MANIX_GODOT", "/no/engine").output();
    String::from_utf8(output.unwrap().stdout).unwrap()
}

#[test]
fn a_missing_engine_names_the_page_that_builds_it() {
    let report: Value = serde_json::from_str(&manix(&["doctor"])).unwrap();
    let message = report["steps"][0]["problems"][0]["message"].as_str().unwrap();
    let page = message.split([' ', '(', ')']).find(|word| word.ends_with(".md")).unwrap();
    let text = fs::read_to_string(repo().join(page)).unwrap_or_default();
    assert!(text.contains("scons platform=macos"), "`{message}`, but {page} has no scons command");
}
