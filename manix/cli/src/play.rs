//! `manix play`: an agent plays, tests and records a game. Passes only if every step passed, the
//! engine printed no error, and the game confirmed its end and then exited with 0.

use crate::picture::{self, Clip};
use crate::process::temp_path;
use crate::project::{Project, Target};
use crate::report::{Problem, Report, Result, unique};
use crate::scenario::{self, Line, Op, Scenario, Size};
use crate::stage::{FPS, Launch, Stage, Stop};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

#[derive(Subcommand)]
pub enum Play {
    /// Play a file of commands. Prints one report.
    Run {
        /// A manix game, or a folder with project.godot.
        game: PathBuf,
        scenario: PathBuf,
        /// Use this seed instead of the one in the scenario. Pictures are then not compared.
        #[arg(long, allow_negative_numbers = true)]
        seed: Option<i64>,
        /// Save new pictures instead of comparing with the old ones.
        #[arg(long, conflicts_with = "seed")]
        update_pictures: bool,
        #[command(flatten)]
        options: Options,
    },
    /// Play commands from stdin, one per line, and answer each with one line of JSON.
    #[command(after_help = format!("Commands:\n{}", scenario::HELP))]
    Live {
        /// A manix game, or a folder with project.godot.
        game: PathBuf,
        #[command(flatten)]
        options: Options,
    },
}

#[derive(Args)]
pub struct Options {
    /// Folder for the report, log, pictures and movies. A new temporary one by default.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Size of the picture, such as 1080x1920. Default: the scenario's, then the project's.
    #[arg(long)]
    size: Option<Size>,
    /// Record. Each `clip` of the scenario becomes an MP4 file with sound, or else the whole run.
    #[arg(long)]
    movie: bool,
    /// Scene to open instead of the main scene.
    #[arg(long)]
    scene: Option<String>,
    /// Call the game hung after this many seconds without a sign of life.
    #[arg(long, default_value_t = 60.0)]
    limit: f32,
    /// Arguments for the game itself, after `--`.
    #[arg(last = true)]
    args: Vec<String>,
}

pub fn play(what: &Play) -> Report {
    let mut report = Report::new("play");
    let result = match what {
        Play::Run { game, scenario, seed, update_pictures, options } => {
            run(&mut report, game, scenario, *seed, *update_pictures, options)
        }
        Play::Live { game, options } => live(&mut report, game, options),
    };
    if let Err(stop) = result {
        report.exit_code = report.exit_code.max(stop.code);
        report.step("setup", || Err(stop.message));
    }
    report
}

struct Player {
    stage: Stage,
    out: PathBuf,
    movie: Option<PathBuf>,
    lines: Vec<Value>,
    clips: Vec<Clip>,
    open_clip: Option<(String, u64)>,
    frame: u64,
    started: Instant,
}

impl Player {
    /// Builds and imports the game, then starts it. `None` means the game is at fault, as reported.
    fn start(
        report: &mut Report,
        game: &Path,
        options: &Options,
        size: Option<Size>,
        scene: Option<&str>,
    ) -> Result<Option<Self>, Stop> {
        crate::engine::binary().map_err(Stop::setup)?;
        let project = Project::open_to_play(game).map_err(Stop::setup)?;
        let size = options.size.or(size).unwrap_or_else(|| project.size());
        if options.movie {
            picture::ffmpeg().map_err(Stop::setup)?;
            if size.0 % 2 + size.1 % 2 != 0 {
                return Err(Stop::setup("a movie needs an even width and height"));
            }
        }
        let limit = Duration::try_from_secs_f32(options.limit).map_err(|e| Stop::setup(format!("--limit: {e}")))?;
        let out = options.out.clone().unwrap_or_else(|| temp_path("play"));
        fs::create_dir_all(&out).map_err(|e| Stop::setup(format!("{}: {e}", out.display())))?;
        let out = out.canonicalize().map_err(|e| Stop::setup(format!("{}: {e}", out.display())))?;
        for old in ["report.json", "failure.png"] {
            let _ = fs::remove_file(out.join(old));
        }
        let mut data = json!({ "out": out, "size": format!("{}x{}", size.0, size.1), "warnings": [] });
        report.data = Some(data.clone());
        let builds = project.root.join("Cargo.toml").is_file();
        if builds && !report.step("build", || project.build(Target::Macos, false))
            || !report.step("import", || project.import())
        {
            return Ok(None);
        }
        let started = Instant::now();
        let movie = options.movie.then(|| out.join("movie.avi"));
        let launch = Launch {
            project: &project.godot,
            scene: options.scene.as_deref().or(scene),
            size,
            out: &out,
            movie: movie.as_deref(),
            limit,
            args: &options.args,
        };
        let stage = Stage::start(&launch)?;
        data["game"] = stage.hello.clone();
        data["pid"] = json!(stage.game.pid());
        report.data = Some(data);
        let (lines, clips) = (Vec::new(), Vec::new());
        Ok(Some(Self { stage, out, movie, lines, clips, open_clip: None, frame: 0, started }))
    }

    /// Plays one line and records it. The list says what went wrong.
    fn line(&mut self, line: &Line) -> Result<Vec<String>, Stop> {
        let answer = match &line.op {
            Op::Do { message, frames } => self.stage.ask(message, *frames)?,
            Op::Shot(name) => self.stage.shot(&self.out.join(name))?,
            Op::Help => self.stage.ask(&[json!("state")], 0)?,
            // Any question tells the number of the next frame.
            Op::ClipStart(_) | Op::ClipEnd => self.stage.ask(&[json!("get"), json!("perf.nodes")], 0)?,
        };
        self.frame = answer.frame;
        let mut result = answer.result;
        match &line.op {
            Op::ClipStart(name) if self.open_clip.is_none() => {
                self.open_clip = Some((name.clone(), answer.frame));
                result = Ok(json!(name));
            }
            Op::ClipStart(_) => result = Err("a clip is already open".into()),
            Op::ClipEnd => {
                result = match self.open_clip.take() {
                    Some((name, from)) if from < answer.frame => {
                        self.clips.push(Clip(name.clone(), from, answer.frame));
                        Ok(json!({ "name": name, "frames": answer.frame - from }))
                    }
                    Some(_) => Err("the clip has no frames".into()),
                    None => Err("no clip is open".into()),
                };
            }
            Op::Help => {
                result = result.map(|state| json!({ "commands": scenario::HELP.lines().collect::<Value>(), "game_commands": state["game_commands"] }));
            }
            Op::Do { .. } | Op::Shot(_) => {}
        }
        let mut entry = json!({ "line": line.text, "frame": answer.frame });
        let mut problems = Vec::new();
        match result {
            Ok(value) => entry["value"] = value,
            Err(fail) => {
                entry["fail"] = json!(fail);
                problems.push(fail);
            }
        }
        let errors: Vec<_> = self.stage.new_errors().iter().map(described).collect();
        if !errors.is_empty() {
            entry["errors"] = json!(errors);
            problems.extend(errors.iter().map(|e| format!("error in the game: {e}")));
        }
        let warnings: Vec<_> = unique(self.stage.new_warnings()).iter().map(described).collect();
        if !warnings.is_empty() {
            entry["warnings"] = json!(warnings);
        }
        self.lines.push(entry);
        Ok(problems)
    }

    /// Ends the game, cuts the movie and writes the report. `problems` are those found so far.
    fn finish(mut self, report: &mut Report, mut problems: Vec<Problem>, stopped: bool) {
        let start = self.started;
        let mut data = report.data.take().unwrap_or_default();
        if stopped {
            // The game is gone or hangs, so its log is the best witness left.
            problems.extend(self.stage.problems());
        } else {
            if !problems.is_empty() {
                // It failed but still answers: keep what it looks like.
                if self.stage.shot(&self.out.join("failure.png")).is_ok_and(|a| a.result.is_ok()) {
                    data["failure_picture"] = json!(self.out.join("failure.png"));
                }
                if let Ok(answer) = self.stage.ask(&[json!("state")], 0) {
                    data["state"] = answer.result.unwrap_or_default();
                    self.frame = answer.frame;
                }
            }
            problems.extend(self.stage.end());
        }
        data["frames"] = json!(self.frame);
        data["seconds"] = json!(start.elapsed().as_secs_f32());
        data["lines"] = json!(self.lines);
        data["warnings"] = json!(unique(self.stage.logged_warnings()));
        // An error that a line already reported is in the log too.
        let told = |p: &Problem, all: &[Problem]| {
            let text = format!("error in the game: {}", p.message);
            all.iter().any(|o| o.message.contains(&text))
        };
        let problems: Vec<_> = problems.iter().filter(|p| !told(p, &problems)).cloned().collect();
        report.push("play".into(), start, problems);
        self.stage.clean();
        if let Some(movie) = &self.movie {
            if let Some((name, from)) = self.open_clip.take().filter(|(_, from)| *from < self.frame) {
                self.clips.push(Clip(name, from, self.frame));
            }
            if self.clips.is_empty() && self.frame > 0 {
                self.clips.push(Clip("movie".into(), 0, self.frame));
            }
            let mut made = Vec::new();
            report.step("movie", || {
                for clip in &self.clips {
                    made.push(json!({ "file": picture::cut(movie, clip, &self.out)?, "frames": clip.2 - clip.1 }));
                }
                Ok(Vec::new())
            });
            data["movies"] = json!(made);
            let _ = fs::remove_file(movie);
        }
        report.data = Some(data);
        if let Ok(text) = serde_json::to_string_pretty(report) {
            let _ = crate::project::write(&self.out.join("report.json"), text.as_bytes());
        }
    }
}

fn run(
    report: &mut Report,
    game: &Path,
    file: &Path,
    seed: Option<i64>,
    update: bool,
    options: &Options,
) -> Result<(), Stop> {
    let mut scenario = Scenario::load(file).map_err(Stop::setup)?;
    if let Some(seed) = seed {
        scenario.reseed(seed).map_err(Stop::setup)?;
    }
    // Saved pictures fit one size and one seed only.
    let compare = seed.is_none() && options.size.is_none_or(|size| Some(size) == scenario.size);
    if update && !compare {
        return Err(Stop::setup("--update-pictures needs the scenario's own size"));
    }
    let Some(mut player) = Player::start(report, game, options, scenario.size, scenario.scene.as_deref())? else {
        return Ok(());
    };
    if let Some(data) = &mut report.data {
        data["scenario"] = json!(scenario.name);
        data["pictures_compared"] = json!(compare && !scenario.pictures.is_empty() && !update);
    }
    let saved = file.with_extension("").file_name().map(|stem| file.with_file_name("pictures").join(stem));
    let mut problems = Vec::new();
    for line in &scenario.lines {
        let found = match player.line(line) {
            Ok(found) => found,
            Err(stop) => {
                problems.push(Problem::error(format!("{}: {}", line.text, stop.message)));
                player.finish(report, problems, true);
                return Ok(());
            }
        };
        problems.extend(found.iter().map(|f| Problem::error(format!("{}: {f}", line.text))));
        if !problems.is_empty() {
            break;
        }
        if let Op::Shot(name) = &line.op
            && let (Some(share), Some(saved), true) = (scenario.pictures.get(name), &saved, compare)
        {
            // A changed picture does not stop the game, so one run shows all of them.
            match picture::check(&saved.join(name), &player.out.join(name), *share, update) {
                Ok(share) => {
                    if let Some(entry) = player.lines.last_mut() {
                        entry["changed"] = json!(share);
                    }
                }
                Err(e) => report_picture(report, &line.text, e),
            }
        }
    }
    player.finish(report, problems, false);
    Ok(())
}

fn described(problem: &Problem) -> String {
    let at = problem.file.as_ref().map(|file| format!(" ({file}:{})", problem.line.unwrap_or(0)));
    format!("{}{}", problem.message, at.unwrap_or_default())
}

fn report_picture(report: &mut Report, line: &str, error: String) {
    report.push(format!("compare: {line}"), Instant::now(), vec![Problem::error(error)]);
}

fn live(report: &mut Report, game: &Path, options: &Options) -> Result<(), Stop> {
    let Some(mut player) = Player::start(report, game, options, None, None)? else { return Ok(()) };
    println!("{}", report.data.as_ref().unwrap_or(&Value::Null));
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(std::io::Result::ok) {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let mut problems = Vec::new();
    loop {
        let text = match receive.recv_timeout(Duration::from_secs(20)) {
            Ok(text) => text.trim().to_owned(),
            Err(RecvTimeoutError::Timeout) => {
                player.stage.ping();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let line = match scenario::parse(&text) {
            Ok(line) => line,
            Err(e) => {
                println!("{}", json!({ "line": text, "fail": e }));
                problems.push(Problem::error(e));
                continue;
            }
        };
        match player.line(&line) {
            Ok(found) => {
                println!("{}", player.lines.last().unwrap_or(&Value::Null));
                problems.extend(found.iter().map(|f| Problem::error(format!("{text}: {f}"))));
            }
            Err(stop) => {
                println!("{}", json!({ "line": text, "fail": stop.message }));
                problems.push(Problem::error(format!("{text}: {}", stop.message)));
                player.finish(report, problems, true);
                return Ok(());
            }
        }
    }
    player.finish(report, problems, false);
    Ok(())
}

/// Frames in this many seconds of game time.
pub fn frames(seconds: f32) -> u64 {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "clamped")]
    let frames = (seconds.clamp(0.0, 3600.0) * FPS as f32).round() as u64;
    frames
}
