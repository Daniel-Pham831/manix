//! A game that really draws, without a window, a Dock icon, focus or sound.
//!
//! This is the mode the Godot editor uses to show a running game inside its own window: the game
//! draws off screen and expects the editor at the other end of the debugger connection. Here
//! `manix` plays the editor. Time stands still unless a command lets it run.

use crate::debugger::{Game, Message};
use crate::engine;
use crate::report::{Problem, Result, Severity};
use crate::scenario::Size;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const FPS: u64 = 60;
const AGENT: &str = include_str!("play.gd");

/// Why a run cannot go on: the exit code to end with, and the reason.
#[derive(Debug)]
pub struct Stop {
    pub code: u8,
    pub message: String,
}

impl Stop {
    fn game(message: impl Into<String>) -> Self {
        Self { code: 1, message: message.into() }
    }

    pub fn setup(message: impl Into<String>) -> Self {
        Self { code: 2, message: message.into() }
    }
}

impl From<Stop> for String {
    fn from(stop: Stop) -> Self {
        stop.message
    }
}

pub struct Launch<'a> {
    /// The folder with `project.godot`.
    pub project: &'a Path,
    /// The main scene if not given.
    pub scene: Option<&'a str>,
    pub size: Size,
    /// Gets the log, pictures, and a home folder of its own, so real save files are never touched.
    pub out: &'a Path,
    pub movie: Option<&'a Path>,
    /// How long the game may be silent.
    pub limit: Duration,
    /// Passed on to the game after `--`.
    pub args: &'a [String],
}

pub struct Answer {
    /// Number of the frame that comes next.
    pub frame: u64,
    pub result: Result<Value>,
}

pub struct Stage {
    pub game: Game,
    /// What the game said about itself: display, renderer, size.
    pub hello: Value,
    out: PathBuf,
    limit: Duration,
    asked: u64,
    seen_errors: usize,
    seen_warnings: usize,
}

impl Stage {
    pub fn start(launch: &Launch) -> Result<Self, Stop> {
        let home = launch.out.join("manix-home");
        let _ = fs::remove_dir_all(&home);
        let agent = home.join("play.gd");
        crate::project::write(&agent, AGENT.as_bytes()).map_err(Stop::setup)?;
        let Size(width, height) = launch.size;
        let mut command = engine::command(launch.project).map_err(Stop::setup)?;
        command
            .args(["--embedded", "--wid", "1", "--editor-pid", &std::process::id().to_string()])
            .args(["--audio-driver", "Dummy", "--disable-vsync", "--fixed-fps", &FPS.to_string()])
            .args(["--resolution", &format!("{width}x{height}")])
            .arg("--script")
            .arg(&agent);
        if let Some(movie) = launch.movie {
            command.arg("--write-movie").arg(movie);
        }
        command
            .env("HOME", &home)
            .env("GODOT_MTL_OFF_SCREEN", "1") // without it, drawing waits for the screen
            .env("MANIX_PLAY", json!({ "size": [width, height], "scene": launch.scene.unwrap_or("") }).to_string());
        let log = launch.out.join("game.log");
        let _ = fs::remove_file(&log);
        let tail = |log: &str| crate::project::tail(&engine::strip_ansi(log), 10);
        // Before the game says hello, only a crash or an error in its own files is its fault.
        let blame = |message: String| {
            let log = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).into_owned();
            let problems = engine::scan_log(&log);
            let own = |p: &Problem| {
                let own_file = p.file.as_deref().is_some_and(|f| f.starts_with("res://"));
                p.severity == Severity::Error
                    && (own_file || p.message.contains("res://") || p.message.contains("handle_crash:"))
            };
            Stop { code: if problems.iter().any(own) { 1 } else { 2 }, message: format!("{message}\n{}", tail(&log)) }
        };
        let game = Game::start(command, launch.args, log.clone(), launch.limit).map_err(blame)?;
        let mut stage = Self {
            game,
            hello: Value::Null,
            out: launch.out.to_path_buf(),
            limit: launch.limit,
            asked: 0,
            seen_errors: 0,
            seen_warnings: 0,
        };
        // The OpenGL renderer starts at 0x0 without this.
        stage.game.send("embed:window_size", &json!([{ "x": width, "y": height }])).map_err(blame)?;
        let hello = stage.read("manix:hello", 0).map_err(|stop| blame(stop.message))?;
        stage.hello = serde_json::from_str(hello.data.first().and_then(Value::as_str).unwrap_or_default())
            .map_err(|e| Stop::setup(format!("the engine's first answer is not JSON: {e}")))?;
        let is = |key: &str, want: Value| stage.hello[key] == want;
        // A picture test in the wrong mode or size would mean nothing.
        if !is("display", json!("embedded")) || !is("audio", json!("Dummy")) {
            return Err(Stop::setup(format!("asked for no window and no sound, got {}", stage.hello)));
        }
        if !is("width", json!(width)) || !is("height", json!(height)) {
            return Err(Stop::setup(format!("asked for {width}x{height}, got {}", stage.hello)));
        }
        Ok(stage)
    }

    /// Waits for one message. While the game works it says so, and `limit` starts again.
    fn read(&mut self, name: &str, frames: u64) -> Result<Message, Stop> {
        let limit = self.limit;
        let mut end = Instant::now() + limit;
        let mut first = None;
        loop {
            match self.game.next(end) {
                Ok(Some(message)) if message.name == name => return Ok(message),
                Ok(Some(message)) if message.name == "manix:alive" => {
                    let now = message.data.first().and_then(Value::as_u64).unwrap_or(0);
                    if now - *first.get_or_insert(now) > frames + 60 * FPS {
                        return Err(Stop::game("the command never finished, though the game keeps running"));
                    }
                    end = Instant::now() + limit;
                }
                Ok(Some(_)) => {}
                Ok(None) => {
                    return Err(Stop::game(format!("no answer within {}s: the game hangs", limit.as_secs_f32())));
                }
                Err(error) => {
                    let status = self.game.wait(Duration::from_secs(10));
                    let status = status.map_or_else(|| "still running".to_owned(), |s| s.to_string());
                    return Err(Stop::game(format!("{error} ({status})")));
                }
            }
        }
    }

    /// Runs one command inside the game, which may take up to about `frames` frames.
    pub fn ask(&mut self, message: &[Value], frames: u64) -> Result<Answer, Stop> {
        self.asked += 1;
        let mut data = vec![json!(self.asked)];
        data.extend_from_slice(message);
        if let Err(error) = self.game.send("manix:do", &Value::Array(data)) {
            // Reading tells how the game ended.
            return Err(self.read("manix:done", 0).err().unwrap_or_else(|| Stop::game(error)));
        }
        loop {
            let done = self.read("manix:done", frames)?.data;
            if done.first() != Some(&json!(self.asked)) {
                continue;
            }
            let text = done.get(1).and_then(Value::as_str).unwrap_or_default();
            let mut answer: Value =
                serde_json::from_str(text).map_err(|e| Stop::game(format!("the answer is not JSON ({e}): {text}")))?;
            let result = match (answer["value"].take(), answer["fail"].take()) {
                (value, Value::Null) => Ok(value),
                (_, Value::String(fail)) => Err(fail),
                (_, other) => Err(other.to_string()),
            };
            return Ok(Answer { frame: answer["frame"].as_u64().unwrap_or(0), result });
        }
    }

    pub fn step(&mut self, frames: u64) -> Result<(), Stop> {
        let answer = self.ask(&[json!("step"), json!(frames.max(1))], frames)?;
        answer.result.map(drop).map_err(Stop::game)
    }

    pub fn shot(&mut self, file: &Path) -> Result<Answer, Stop> {
        let _ = fs::remove_file(file);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(|e| Stop::setup(format!("{}: {e}", folder.display())))?;
        }
        self.ask(&[json!("shot"), json!(std::path::absolute(file).unwrap_or_else(|_| file.into()))], FPS)
    }

    /// Tells the game that somebody is still there.
    pub fn ping(&mut self) {
        let _ = self.game.send("manix:alive", &json!([]));
    }

    /// Every error so far, from the log, or from the connection if the game silenced its log.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = self.game.problems();
        problems.retain(|p| p.severity == Severity::Error);
        if problems.is_empty() {
            problems = self.game.reported.iter().map(Problem::error).collect();
        }
        problems
    }

    pub fn logged_warnings(&self) -> Vec<Problem> {
        let mut warnings = self.game.problems();
        warnings.retain(|p| p.severity == Severity::Warning);
        warnings
    }

    /// Errors since the last call.
    pub fn new_errors(&mut self) -> Vec<Problem> {
        unseen(self.problems(), &mut self.seen_errors)
    }

    pub fn new_warnings(&mut self) -> Vec<Problem> {
        unseen(self.logged_warnings(), &mut self.seen_warnings)
    }

    /// Ends the game and returns every problem it had. Only a game that is still there to confirm
    /// it, and then exits with 0, has ended well.
    pub fn end(&mut self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let confirmed = self.ask(&[json!("step"), json!(1)], 0).map(drop);
        if let Err(stop) = confirmed.and_then(|()| self.game.send("manix:bye", &json!([])).map_err(Stop::game)) {
            problems.push(Problem::error(stop.message));
        } else {
            // Reads to the end, because the game may still be sending.
            let end = Instant::now() + self.limit;
            while matches!(self.game.next(end), Ok(Some(_))) {}
            match self.game.wait(self.limit) {
                Some(status) if status.success() => {}
                Some(status) => problems.push(Problem::error(format!("the engine ended with {status}"))),
                None => problems.push(Problem::error("the game did not end")),
            }
        }
        problems.extend(self.problems());
        problems
    }

    /// Removes what is of no use after the run.
    pub fn clean(self) {
        let home = self.out.join("manix-home");
        drop(self);
        let _ = fs::remove_dir_all(home);
    }
}

fn unseen(mut all: Vec<Problem>, seen: &mut usize) -> Vec<Problem> {
    let new = all.split_off((*seen).min(all.len()));
    *seen += new.len();
    new
}
