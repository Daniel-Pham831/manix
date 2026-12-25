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
    game.edit("crates/rules/src/session/session_core.rs", "self.taps += 1;", "self.taps += \"1\";");
    game.fails(&["check"], "clippy", "E0277");
}

#[test]
fn clippy_warning() {
    let game = Game::new("clippy");
    game.edit("crates/rules/src/session/session_core.rs", "        self.taps\n", "        return self.taps;\n");
    game.fails(&["check"], "clippy", "needless_return");
}

#[test]
fn unwrap_is_not_allowed() {
    let game = Game::new("unwrap");
    game.edit(
        "crates/game/src/session/session_node.rs",
        "let event = session.tap();",
        "let event = Some(session.tap()).unwrap();",
    );
    game.fails(&["check"], "clippy", "unwrap");
}

#[test]
fn unhandled_event() {
    let game = Game::new("event");
    game.edit(
        "crates/rules/src/session/session_data.rs",
        "    IgnoredAfterTheEnd,\n}",
        "    IgnoredAfterTheEnd,\n    Paused,\n}",
    );
    game.fails(&["check"], "clippy", "E0004");
}

#[test]
fn code_in_the_wrong_place() {
    let game = Game::new("place");
    game.edit("crates/rules/src/session/session_data.rs", "#[must_use]", "// a note\n#[must_use]");
    game.edit("crates/rules/src/session/session_core.rs", "use super::", "use std::time::Instant;\nuse super::");
    game.fails(&["check"], "code rules", "comment: a comment");
    game.fails(&["check"], "code rules", "a _core uses Instant");
}

#[test]
fn pictures_of_the_engine() {
    let game = Game::new("brand");
    game.edit("godot/project.godot", "boot_splash/image=\"res://brand/splash.png\"\n", "");
    game.edit("godot/export_presets.cfg", "brand/android/shape.png", "brand/android/gone.png");
    game.fails(&["check"], "own splash and icon", "boot_splash/image");
    game.fails(&["check"], "own splash and icon", "adaptive_monochrome_432x432");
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
        "crates/game/src/session/session_node.rs",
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
    game.edit("crates/rules/src/session/session_core.rs", "self.taps += 1;", "self.taps += 2;");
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
    bad.edit("crates/rules/src/session/session_core.rs", "self.taps += 1;", "self.taps += 2;");
    for _ in 0..2 {
        assert!(good.manix(&["test"]).0);
        bad.fails(&["test"], "scene test: three taps finish the session", "expected 1");
    }
}

/// Drawing needs no window. `tests/play.rs` proves that none opens.
#[test]
fn pictures_need_no_window() {
    let game = Game::new("picture");
    let shot = game.0.join("shot.png");
    let (ok, report) = game.manix(&["shot", &shot.to_string_lossy(), "--size", "300x500"]);
    assert!(ok && shot.is_file(), "{report}");
    assert_eq!((&report["data"]["width"], &report["data"]["height"]), (&300.into(), &500.into()));

    game.edit("godot/tests/scenes.toml", "steps = [", "steps = [\n\t{ picture = \"start.png\" },");
    game.fails(&["test"], "scene test: three taps finish the session", "--update-pictures");
    assert!(game.manix(&["test", "--update-pictures"]).0);
    assert!(game.manix(&["test"]).0);
    game.edit("godot/main.tscn", "text = \"Tap\"", "text = \"Something else\"");
    game.fails(&["test"], "scene test: three taps finish the session", "of the picture changed");
}

/// The starter has no code for `manix play`: node names and properties are enough.
#[test]
fn starter_can_be_played() {
    let game = Game::new("starter-play");
    let play = || {
        let (folder, file) = (game.0.to_string_lossy(), game.0.join("play/three_taps.toml"));
        manix(&["play", "run", &folder, &file.to_string_lossy()])
    };
    let (ok, report) = play();
    assert!(ok, "{report:#}");
    game.edit("crates/rules/src/session/session_core.rs", "self.taps += 1;", "self.taps += 2;");
    let (ok, report) = play();
    assert!(!ok && report.to_string().contains("/root/Main:taps is 2, expected == 1"), "{report:#}");
}
