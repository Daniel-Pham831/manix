//! The commands of `manix play`, and files of them. Everything is checked before the game starts,
//! so a mistake in a test is never mistaken for a broken game.

use crate::project::read;
use crate::report::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::str::FromStr;

pub const HELP: &str = "\
state                                    values, buttons and game commands
get <value>                              a value from `state`, or /root/Node:property
tap <Name> | tap <Parent/Name>           touch a node and prove that it got the touch
tap <x> <y>                              touch a place, which proves nothing
drag <x> <y> <x2> <y2> over <frames>
step <frames>                            let the game run
until <value> <op> <wanted> within <frames>
expect <value> <op> <wanted>             op: == != < <= > >=
seed <number>                            restart the random numbers
shot <file.png>
clip start <name> | clip end             what to cut from the movie
camera <zoom> <x> <y> [over <frames>] | camera reset
hud hide | hud show
game.<name> [words]                      a command of this game, see `state`";

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Help,
    /// Sent to the game. `frames` is how long it may run.
    Do {
        message: Vec<Value>,
        frames: u64,
    },
    Shot(String),
    ClipStart(String),
    ClipEnd,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size(pub u32, pub u32);

impl FromStr for Size {
    type Err = String;

    fn from_str(text: &str) -> Result<Self> {
        let sides = text.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        match sides {
            Some((w @ 16..=16384, h @ 16..=16384)) => Ok(Self(w, h)),
            _ => Err(format!("`{text}` is not a size such as 1080x1920")),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: String,
    size: Option<String>,
    scene: Option<String>,
    steps: String,
    /// Pictures to compare with saved ones, and the share of pixels allowed to change.
    #[serde(default)]
    pictures: BTreeMap<String, f64>,
}

#[derive(Debug)]
pub struct Scenario {
    pub name: String,
    pub size: Option<Size>,
    pub scene: Option<String>,
    pub lines: Vec<Line>,
    pub pictures: BTreeMap<String, f64>,
}

impl Scenario {
    pub fn load(path: &Path) -> Result<Self> {
        Self::from_text(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn from_text(text: &str) -> Result<Self> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut lines = Vec::new();
        for text in file.steps.lines() {
            // A comment starts a line or follows a space.
            let end = if text.trim_start().starts_with('#') { Some(0) } else { text.find(" #") };
            let text = text[..end.unwrap_or(text.len())].trim();
            if !text.is_empty() {
                lines.push(parse(text)?);
            }
        }
        if lines.is_empty() {
            return Err("it has no steps, so it would test nothing".into());
        }
        let (mut names, mut open) = (HashSet::new(), false);
        for line in &lines {
            let ok = match &line.op {
                Op::Shot(name) => names.insert(name.clone()),
                Op::ClipStart(name) => !std::mem::replace(&mut open, true) && names.insert(format!("{name}.mp4")),
                Op::ClipEnd => std::mem::replace(&mut open, false),
                _ => true,
            };
            if !ok {
                return Err(format!(
                    "`{}`: a name used twice, or a clip that does not start and end in turn",
                    line.text
                ));
            }
        }
        if open {
            return Err("the last clip has no `clip end`".into());
        }
        for (name, share) in &file.pictures {
            if !names.contains(name) {
                return Err(format!("picture {name} is never taken, so it would never be compared"));
            }
            if !(0.0..1.0).contains(share) {
                return Err(format!("picture {name}: allow a share of the pixels from 0 to 1, not {share}"));
            }
        }
        let size = file.size.as_deref().map(str::parse).transpose()?;
        Ok(Self { name: file.name, size, scene: file.scene, lines, pictures: file.pictures })
    }

    pub fn reseed(&mut self, seed: i64) -> Result<()> {
        let line = parse(&format!("seed {seed}"))?;
        let mut found = false;
        for old in self.lines.iter_mut().filter(|l| l.text.starts_with("seed ")) {
            *old = line.clone();
            found = true;
        }
        if !found {
            self.lines.insert(0, line);
        }
        Ok(())
    }
}

pub fn parse(text: &str) -> Result<Line> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let op = op(&words).map_err(|e| format!("`{text}`: {e}"))?;
    Ok(Line { text: text.to_owned(), op })
}

fn op(words: &[&str]) -> Result<Op> {
    const SHORT: u64 = 60;
    let send = |message: Value, frames: u64| match message {
        Value::Array(message) => Ok(Op::Do { message, frames }),
        _ => Err("not a message".to_owned()),
    };
    match words {
        ["help"] => Ok(Op::Help),
        ["state"] => send(json!(["state"]), 0),
        ["get", id] => send(json!(["get", id]), 0),
        ["tap", x, y] if number(x).is_ok() && number(y).is_ok() => {
            send(json!(["touch", number(x)?, number(y)?]), SHORT)
        }
        // Node names may have spaces.
        ["tap", name @ ..] if !name.is_empty() => send(json!(["tap", name.join(" ")]), SHORT),
        ["drag", x, y, to_x, to_y, "over", n] => {
            let n = count(n)?;
            send(json!(["drag", number(x)?, number(y)?, number(to_x)?, number(to_y)?, n]), n + SHORT)
        }
        ["step", n] => send(json!(["step", count(n)?]), count(n)?),
        ["until", id, op, want @ .., "within", n] => {
            send(json!(["until", id, compare(op)?, wanted(want)?, count(n)?]), count(n)?)
        }
        ["expect", id, op, want @ ..] => send(json!(["until", id, compare(op)?, wanted(want)?, 0]), 0),
        ["seed", n] => send(json!(["seed", n.parse::<i64>().map_err(|_| format!("`{n}` is not a whole number"))?]), 0),
        ["shot", name] => {
            let stem = name.strip_suffix(".png").ok_or("the file must end in .png")?;
            Ok(Op::Shot(format!("{}.png", plain(stem)?)))
        }
        ["clip", "start", name] => Ok(Op::ClipStart(plain(name)?)),
        ["clip", "end"] => Ok(Op::ClipEnd),
        ["camera", "reset"] => send(json!(["camera_reset"]), 0),
        ["camera", zoom, x, y] => op(&["camera", zoom, x, y, "over", "1"]),
        ["camera", zoom, x, y, "over", n] => {
            let zoom = number(zoom)?;
            if zoom <= 0.0 {
                return Err("zoom must be more than 0".into());
            }
            send(json!(["camera", zoom, number(x)?, number(y)?, count(n)?]), count(n)?)
        }
        ["hud", how @ ("hide" | "show")] => send(json!(["hud", *how == "show"]), 0),
        [name, args @ ..] if name.len() > 5 && name.starts_with("game.") => {
            send(json!(["game", name[5..], args]), 36000)
        }
        _ => Err(format!("no such command, or the wrong words after it. Commands:\n{HELP}")),
    }
}

fn number(text: &str) -> Result<f64> {
    text.parse().ok().filter(|n: &f64| n.is_finite()).ok_or_else(|| format!("`{text}` is not a number"))
}

fn count(text: &str) -> Result<u64> {
    text.parse().ok().filter(|n| (1..=216_000).contains(n)).ok_or_else(|| format!("`{text}` is not a count of frames"))
}

fn compare(op: &str) -> Result<&str> {
    let known = ["==", "!=", "<", "<=", ">", ">="].contains(&op);
    if known { Ok(op) } else { Err(format!("`{op}` is not one of == != < <= > >=")) }
}

fn wanted(words: &[&str]) -> Result<String> {
    let text = words.join(" ");
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(&text);
    if text.is_empty() { Err("compare with what?".into()) } else { Ok(inner.to_owned()) }
}

fn plain(name: &str) -> Result<String> {
    let ok = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(name.to_owned()) } else { Err(format!("`{name}` must be letters, digits, - and _ only")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_found_before_the_game_starts() {
        for line in [
            "",
            "jump",
            "step",
            "step x",
            "step 0",
            "step -1",
            "tap",
            "expect score",
            "expect score > ",
            "expect score => 1",
            "until score > 1",
            "until score > 1 within",
            "seed x",
            "shot a.jpg",
            "shot ../a.png",
            "clip begin",
            "camera 0 1 1",
            "camera 1 1",
            "hud off",
            "game.",
            "drag 1 1 2 2",
        ] {
            assert!(parse(line).is_err(), "`{line}` was accepted");
        }
    }

    #[test]
    fn values_and_names_may_have_spaces() {
        let sent = |text: &str| match parse(text).unwrap().op {
            Op::Do { message, .. } => Value::Array(message),
            other => panic!("{other:?}"),
        };
        assert_eq!(sent("until title == Hello there within 5"), json!(["until", "title", "==", "Hello there", 5]));
        assert_eq!(sent("expect n == \"3\""), json!(["until", "n", "==", "3", 0]));
        assert_eq!(sent("tap Play Button"), json!(["tap", "Play Button"]));
        assert_eq!(sent("tap 10 20.5"), json!(["touch", 10.0, 20.5]));
    }

    #[test]
    fn a_scenario_that_tests_nothing_is_refused() {
        let scenario =
            |steps: &str, rest: &str| Scenario::from_text(&format!("name='a'\nsteps='''\n{steps}\n'''\n{rest}"));
        assert_eq!(scenario("# hi\nstep 1 # one\n", "").unwrap().lines.len(), 1);
        for (steps, rest) in [
            ("# only a comment", ""),
            ("step 1", "[pictures]\n'a.png' = 0.1"),
            ("shot a.png", "[pictures]\n'a.png' = 1.5"),
            ("shot a.png\nshot a.png", ""),
            ("clip start a\nstep 1", ""),
            ("clip end", ""),
            ("step 1", "[picture]"),
        ] {
            assert!(scenario(steps, rest).is_err(), "accepted: {steps} {rest}");
        }
    }
}
