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

#[track_caller]
fn says_it_is_a_study(place: &str, text: &str) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for words in ["native study", "cannot be patched over the network", "starts from the manix framework"] {
        assert!(text.contains(words), "{place} does not say `{words}`: {text}");
    }
}

#[test]
fn a_missing_engine_names_the_page_that_builds_it() {
    let report: Value = serde_json::from_str(&manix(&["doctor"])).unwrap();
    let message = report["steps"][0]["problems"][0]["message"].as_str().unwrap();
    let page = message.split([' ', '(', ')']).find(|word| word.ends_with(".md")).unwrap();
    let text = fs::read_to_string(repo().join(page)).unwrap_or_default();
    assert!(text.contains("scons platform=macos"), "`{message}`, but {page} has no scons command");
}

#[test]
fn nobody_takes_the_starter_for_a_real_game() {
    let folder = std::env::temp_dir().join("manix-test").join("study");
    let _ = fs::remove_dir_all(&folder);
    let report: Value = serde_json::from_str(&manix(&["new", &folder.to_string_lossy()])).unwrap();
    let rules = fs::read_to_string(folder.join("AGENTS.md")).unwrap();
    fs::remove_dir_all(&folder).unwrap();

    assert_eq!(report["ok"], true, "{report:#}");
    assert_eq!(report["steps"][0]["problems"][0]["severity"], "warning", "{report:#}");
    says_it_is_a_study("the report of manix new", &report.to_string());
    says_it_is_a_study("the first line of AGENTS.md", rules.lines().next().unwrap());
    says_it_is_a_study("manix --help", &manix(&["--help"]));
    says_it_is_a_study("manix new --help", &manix(&["new", "--help"]));
    let readme = fs::read_to_string(repo().join("manix/README.md")).unwrap();
    says_it_is_a_study("README.md", &readme);
    let first_use = readme.split("\n## ").find(|section| section.starts_with("First use")).unwrap();
    assert!(!first_use.contains("manix new"), "First use offers `manix new`: {first_use}");
    assert!(!rules.contains("still being decided"), "AGENTS.md calls the way to connect to Godot undecided");
}
