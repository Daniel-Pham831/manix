//! Each test copies the starter, breaks one thing, and expects `manix` to say so and exit 1.
//! Needs the engine binary. Run with `cargo test`, or through `manix/test.sh`.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Game(PathBuf);

impl Game {
    fn new(name: &str) -> Self {
        // The same folder every time, so that the shared build folder does not grow with each run.
        let folder = std::env::temp_dir().join("manix-test").join(name);
        let _ = fs::remove_dir_all(&folder);
        let game = Self(folder);
        let made = manix(&["new", &game.0.to_string_lossy()]);
        assert!(made.0, "{}", made.1);
        game
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.0.join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} has no `{from}`");
        fs::write(path, text.replacen(from, to, 1)).unwrap();
    }

    fn manix(&self, args: &[&str]) -> (bool, Value) {
        let project = self.0.to_string_lossy();
        manix(&[&["--project", &project], args].concat())
    }

    /// The command must fail in exactly this step, with this text in one of its problems.
    fn fails(&self, args: &[&str], step: &str, message: &str) {
        let (ok, report) = self.manix(args);
        assert!(!ok, "{args:?} passed: {report}");
        let steps = report["steps"].as_array().unwrap();
        let failed: Vec<_> = steps.iter().filter(|s| s["ok"] == false).collect();
        let hit = failed.iter().any(|s| s["name"] == step && s["problems"].to_string().contains(message));
        assert!(hit, "expected `{message}` in step `{step}`, got {failed:#?}");
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manix(args: &[&str]) -> (bool, Value) {
    let output = Command::new(Path::new(env!("CARGO_BIN_EXE_manix"))).args(args).output().unwrap();
    let report = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("no JSON ({e}): {}", String::from_utf8_lossy(&output.stderr)));
    (output.status.success(), report)
}

#[test]
fn starter_is_clean() {
    let game = Game::new("clean");
    for command in ["check", "test"] {
        let (ok, report) = game.manix(&[command]);
        assert!(ok, "{report:#}");
    }
}

#[test]
fn compiler_error() {
    let game = Game::new("compiler");
    game.edit("crates/rules/src/lib.rs", "self.taps.0 += 1;", "self.taps.0 += \"1\";");
    game.fails(&["check"], "clippy", "E0277");
}

#[test]
fn clippy_warning() {
    let game = Game::new("clippy");
    game.edit("crates/rules/src/lib.rs", "        self.taps\n", "        return self.taps;\n");
    game.fails(&["check"], "clippy", "needless_return");
}

#[test]
fn unwrap_is_not_allowed() {
    let game = Game::new("unwrap");
    game.edit("crates/game/src/session.rs", "let event = rules.tap();", "let event = Some(rules.tap()).unwrap();");
    game.fails(&["check"], "clippy", "unwrap");
}

#[test]
fn unhandled_event() {
    let game = Game::new("event");
    game.edit("crates/rules/src/lib.rs", "    Ignored,\n}", "    Ignored,\n    Paused,\n}");
    game.fails(&["check"], "clippy", "E0004");
}

#[test]
fn scene_with_missing_rust_class() {
    let game = Game::new("class");
    game.edit("godot/main.tscn", "type=\"Session\"", "type=\"Sesion\"");
    game.fails(&["check"], "scenes match classes", "class `Sesion` does not exist");
    game.fails(&["check"], "scene res://main.tscn", "Sesion");
}

#[test]
fn scene_with_misspelled_property() {
    let game = Game::new("property");
    game.edit("godot/main.tscn", "goal = 3", "gaol = 3");
    game.fails(&["check"], "scenes match classes", "no property `gaol`");
}

#[test]
fn scene_with_missing_file() {
    let game = Game::new("file");
    let texture = "[ext_resource type=\"Texture2D\" path=\"res://gone.png\" id=\"1\"]\n\n[node name=\"Main\"";
    game.edit("godot/main.tscn", "[node name=\"Main\"", texture);
    game.fails(&["check"], "paths", "res://gone.png does not exist");
    game.fails(&["check"], "scene res://main.tscn", "gone.png");
}

#[test]
fn scene_connected_to_missing_method() {
    let game = Game::new("method");
    game.edit("godot/main.tscn", "method=\"tap\"", "method=\"tapp\"");
    game.fails(&["check"], "scenes match classes", "no method `tapp`");
}

/// The engine itself exits 0 here.
#[test]
fn engine_error_with_exit_code_zero() {
    let game = Game::new("error");
    game.edit("godot/main.tscn", "goal = 3", "goal = 0");
    game.fails(&["check"], "scene res://main.tscn", "Session.goal must be 1 or more");
}

#[test]
fn scene_that_never_ends() {
    let game = Game::new("hang");
    game.edit(
        "crates/game/src/session.rs",
        "    fn ready(&mut self) {",
        "    fn ready(&mut self) {\n        while std::hint::black_box(self.goal) == 3 {\n            std::hint::spin_loop();\n        }",
    );
    game.fails(&["check"], "scene res://main.tscn", "still running after");
}

#[test]
fn unlisted_gdscript() {
    let game = Game::new("gdscript");
    fs::write(game.0.join("godot/quick.gd"), "extends Node\n").unwrap();
    game.fails(&["check"], "settings", "quick.gd is GDScript");
}

#[test]
fn rules_that_use_godot() {
    let game = Game::new("rules");
    game.edit("crates/rules/Cargo.toml", "[dependencies]", "[dependencies]\ngodot = \"=0.5.6\"");
    game.fails(&["check"], "rules stay free of Godot", "depends on godot");
}

#[test]
fn wrong_engine_version() {
    let game = Game::new("version");
    game.edit("manix.toml", "4.8.stable", "4.9.stable");
    game.fails(&["check"], "settings", "asks for Godot 4.9.stable");
}

#[test]
fn broken_rule() {
    let game = Game::new("rule");
    game.edit("crates/rules/src/lib.rs", "self.taps.0 += 1;", "self.taps.0 += 2;");
    game.fails(&["test"], "rust tests", "reaching_the_goal_ends_the_session");
    game.fails(&["test"], "scene test: three taps finish the session", "expected 1");
}

#[test]
fn scene_test_with_missing_method() {
    let game = Game::new("call");
    game.edit("godot/tests/scenes.toml", "call = \"tap\"", "call = \"tapp\"");
    game.fails(&["test"], "scene test: three taps finish the session", "no method `tapp`");
}

/// Cargo gives two copies of a game the same identity. The shared build folder must not
/// let one copy answer for the other, in either order.
#[test]
fn copies_do_not_share_results() {
    let (good, bad) = (Game::new("copy-good"), Game::new("copy-bad"));
    bad.edit("crates/rules/src/lib.rs", "self.taps.0 += 1;", "self.taps.0 += 2;");
    for _ in 0..2 {
        assert!(good.manix(&["test"]).0);
        bad.fails(&["test"], "scene test: three taps finish the session", "expected 1");
    }
}

/// Nothing may open a window unless asked: people work on the same machine.
#[test]
fn windows_only_on_request() {
    let game = Game::new("window");
    game.edit("godot/tests/scenes.toml", "steps = [", "steps = [\n\t{ picture = \"start.png\" },");
    let (ok, report) = game.manix(&["test"]);
    assert!(ok && report.to_string().contains("skipped"), "{report}");
    game.fails(&["shot", "never.png"], "shot", "--window");
}

#[test]
#[ignore = "opens a window"]
fn changed_picture() {
    let game = Game::new("picture");
    game.edit("godot/tests/scenes.toml", "steps = [", "steps = [\n\t{ picture = \"start.png\", tolerance = 0.0001 },");
    game.fails(&["test", "--window"], "scene test: three taps finish the session", "--update-pictures");
    assert!(game.manix(&["test", "--window", "--update-pictures"]).0);
    assert!(game.manix(&["test", "--window"]).0);
    game.edit("godot/main.tscn", "text = \"Tap\"", "text = \"Something else\"");
    game.fails(&["test", "--window"], "scene test: three taps finish the session", "picture differs");
}
