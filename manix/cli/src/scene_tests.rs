//! Scene tests: `godot/tests/scenes.toml` drives real scenes in the real engine.

use crate::debugger::Node;
use crate::picture;
use crate::play::frames;
use crate::process::temp_path;
use crate::project::{Project, read};
use crate::report::{Problem, Result};
use crate::stage::{FPS, Launch, Stage};
use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::time::Duration;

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

/// Compares what the game shows with a saved picture.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Picture {
    picture: String,
    /// Share of pixels allowed to change, from 0 to 1.
    #[serde(default = "share")]
    tolerance: f64,
}

fn five() -> f32 {
    5.0
}

fn share() -> f64 {
    picture::SHARE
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
    /// The game has no window, and time runs only between steps, so a test always plays the same.
    pub fn run(&self, project: &Project, update_pictures: bool) -> Result<Vec<Problem>> {
        let out = temp_path("scene-test");
        let mut stage = Stage::start(&Launch {
            project: &project.godot,
            scene: Some(&self.scene),
            size: project.size(),
            out: &out,
            movie: None,
            limit: Duration::from_secs(30),
            args: &[],
        })?;
        let result = self.steps(&mut stage, project, update_pictures);
        let mut problems = if result.is_ok() { stage.end() } else { stage.problems() };
        if let Err(error) = result {
            problems.push(Problem::error(error));
        }
        drop(stage);
        let _ = fs::remove_dir_all(&out);
        Ok(problems)
    }

    fn steps(&self, stage: &mut Stage, project: &Project, update: bool) -> Result<()> {
        let root = scene_root(stage, &self.scene)?;
        let full = |on: &str| if on == "." { root.clone() } else { format!("{root}/{on}") };
        for step in &self.steps {
            match step {
                Step::Call(c) => {
                    let node = stage.game.find(&full(&c.on))?;
                    // The engine ignores a call to a missing method in this protocol.
                    known_method(project, &node, &c.call)?;
                    stage.game.call(&self.scene, &c.on, &c.call, &c.args)?;
                    stage.step(1)?;
                }
                Step::Expect(e) => {
                    let node = stage.game.find(&full(&e.on))?;
                    let mut left = frames(e.within_seconds.min(60.0));
                    loop {
                        let all = stage.game.properties(&node)?;
                        let value = all.get(&e.expect).ok_or_else(|| {
                            let names: Vec<_> = all.keys().map(String::as_str).collect();
                            format!("{} has no property `{}`. It has: {}", node.path, e.expect, names.join(", "))
                        })?;
                        if same(value, &e.equals) {
                            break;
                        }
                        if left == 0 {
                            return Err(format!("{}.{} is {value}, expected {}", node.path, e.expect, e.equals));
                        }
                        let step = left.min(3);
                        stage.step(step)?;
                        left -= step;
                    }
                }
                Step::Picture(p) => {
                    stage.step(FPS / 2)?;
                    let now = temp_path("now.png");
                    stage.shot(&now)?.result?;
                    picture::check(&project.godot.join("tests").join(&p.picture), &now, p.tolerance, update)?;
                    let _ = fs::remove_file(now);
                }
            }
        }
        Ok(())
    }
}

fn scene_root(stage: &mut Stage, scene: &str) -> Result<String> {
    let found = stage.game.tree()?.into_iter().find(|n| n.scene == scene);
    found.map(|n| n.path).ok_or_else(|| format!("{scene} did not open"))
}

fn known_method(project: &Project, node: &Node, method: &str) -> Result<()> {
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
