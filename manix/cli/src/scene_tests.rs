//! Scene tests: `godot/tests/scenes.toml` drives real scenes in the real engine.

use crate::debugger::{Game, Node};
use crate::process::temp_path;
use crate::project::{Project, read};
use crate::report::{Problem, Result, Severity};
use serde::Deserialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suite {
    #[serde(default)]
    test: Vec<Test>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    pub name: String,
    scene: String,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Step {
    Call(Call),
    Expect(Expect),
    Picture(Picture),
}

/// Calls a Rust method marked `#[func]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    call: String,
    on: String,
    #[serde(default)]
    args: Vec<Value>,
}

/// Waits until a property has this value.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    expect: String,
    on: String,
    equals: Value,
    #[serde(default = "five")]
    within_seconds: f32,
}

/// Compares the window with a saved picture. Opens a window; headless mode draws nothing.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Picture {
    picture: String,
    /// Mean difference allowed, from 0 to 1.
    #[serde(default = "small")]
    tolerance: f64,
}

fn five() -> f32 {
    5.0
}

fn small() -> f64 {
    0.01
}

pub fn load(project: &Project) -> Result<Vec<Test>> {
    let file = project.godot.join("tests/scenes.toml");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let suite: Suite = toml::from_str(&read(&file)?).map_err(|e| format!("tests/scenes.toml: {e}"))?;
    Ok(suite.test)
}

impl Test {
    pub fn run(&self, project: &Project, window: bool, update_pictures: bool) -> Result<Vec<Problem>> {
        let windowed = self.steps.iter().any(|s| matches!(s, Step::Picture(_)));
        if windowed && !window {
            let skipped = Problem::error("skipped: it compares a picture and needs --window");
            return Ok(vec![Problem { severity: Severity::Warning, ..skipped }]);
        }
        let args: &[&str] = if windowed { &[] } else { &["--headless"] };
        let mut game = Game::start(&project.godot, Some(&self.scene), args)?;
        let result = self.steps(&mut game, project, update_pictures);
        let mut problems = game.stop();
        problems.retain(|p| p.severity == Severity::Error);
        if let Err(error) = result {
            problems.push(Problem::error(error));
        }
        Ok(problems)
    }

    fn steps(&self, game: &mut Game, project: &Project, update: bool) -> Result<()> {
        let root = scene_root(game, &self.scene)?;
        let full = |on: &str| if on == "." { root.clone() } else { format!("{root}/{on}") };
        for step in &self.steps {
            match step {
                Step::Call(c) => {
                    let node = game.find(&full(&c.on))?;
                    // The engine ignores a call to a missing method in this protocol.
                    known_method(project, &node, &c.call)?;
                    game.call(&self.scene, &c.on, &c.call, &c.args)?;
                }
                Step::Expect(e) => {
                    let node = game.find(&full(&e.on))?;
                    let end = Instant::now() + Duration::from_secs_f32(e.within_seconds.clamp(0.0, 60.0));
                    loop {
                        let all = game.properties(&node)?;
                        let value = all.get(&e.expect).ok_or_else(|| {
                            let names: Vec<_> = all.keys().map(String::as_str).collect();
                            format!("{} has no property `{}`. It has: {}", node.path, e.expect, names.join(", "))
                        })?;
                        if same(value, &e.equals) {
                            break;
                        }
                        if Instant::now() > end {
                            return Err(format!("{}.{} is {value}, expected {}", node.path, e.expect, e.equals));
                        }
                        game.idle(Duration::from_millis(50))?;
                    }
                }
                Step::Picture(p) => {
                    game.idle(Duration::from_millis(500))?;
                    let saved = project.godot.join("tests").join(&p.picture);
                    if update {
                        game.screenshot(&saved)?;
                        continue;
                    }
                    let now = temp_path("now.png");
                    game.screenshot(&now)?;
                    let difference = compare(&saved, &now)?;
                    if difference > p.tolerance {
                        return Err(format!(
                            "picture differs by {difference:.4}, allowed {}. New picture: {}",
                            p.tolerance,
                            now.display()
                        ));
                    }
                    let _ = fs::remove_file(now);
                }
            }
        }
        Ok(())
    }
}

pub fn scene_root(game: &mut Game, scene: &str) -> Result<String> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(node) = game.tree()?.into_iter().find(|n| n.scene == scene) {
            return Ok(node.path);
        }
        if Instant::now() > end {
            return Err(format!("{scene} did not open"));
        }
        game.idle(Duration::from_millis(50))?;
    }
}

pub fn known_method(project: &Project, node: &Node, method: &str) -> Result<()> {
    let (classes, _) = crate::scenes::Classes::load(project)?;
    if classes.has_method(&node.class, method) {
        return Ok(());
    }
    Err(format!("{} ({}) has no method `{method}`", node.path, node.class))
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-4,
        _ => a == b,
    }
}

fn pixels(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let file =
        File::open(path).map_err(|e| fail(format!("{e}. Create it with `manix test --window --update-pictures`")))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let size = reader.output_buffer_size().ok_or_else(|| fail("picture is too large".into()))?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(|e| fail(e.to_string()))?;
    data.truncate(info.buffer_size());
    Ok((info.width, info.height, data))
}

fn compare(a: &Path, b: &Path) -> Result<f64> {
    let ((aw, ah, a), (bw, bh, b)) = (pixels(a)?, pixels(b)?);
    if (aw, ah, a.len()) != (bw, bh, b.len()) {
        return Err(format!("picture size changed from {aw}x{ah} to {bw}x{bh}"));
    }
    let total: u64 = a.iter().zip(&b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    #[expect(clippy::cast_precision_loss, reason = "a rough average is enough")]
    Ok(total as f64 / (a.len().max(1) as f64 * 255.0))
}
