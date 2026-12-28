//! The `manix` command. Prints one JSON report on stdout and exits 0 only when all is well.

mod brand;
mod debugger;
mod engine;
mod export;
mod picture;
mod play;
mod process;
mod project;
mod report;
mod scenario;
mod scene_tests;
mod scenes;
mod stage;

use clap::{Parser, Subcommand, ValueEnum};
use debugger::Game;
use play::Play;
use project::{Compiler, Project, Target};
use report::{Problem, Report, Result, Severity};
use scenario::Size;
use serde_json::{Value, json};
use stage::{Launch, Stage};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const STUDY: &str = "The starter is a native study that tests this command. Its code cannot be patched over the \
                     network. A real game starts from the manix framework, not from here";

#[derive(Parser)]
#[command(version, about = "Check, test, play and record games without opening the editor")]
struct Cli {
    /// Any folder inside the game.
    #[arg(long, global = true, default_value = ".")]
    project: PathBuf,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Say what this machine has and lacks for macOS, Android and iOS.
    Doctor,
    #[command(about = format!("Copy the starter. {STUDY}"))]
    New { folder: PathBuf },
    /// Find every mistake that can be found without playing: compiler, clippy, scenes, engine errors.
    Check,
    /// Run Rust tests, then scene tests. Opens no window.
    Test {
        /// Save new pictures instead of comparing with the old ones.
        #[arg(long)]
        update_pictures: bool,
    },
    /// Build and run the game, without a window unless asked.
    Run {
        #[arg(long)]
        scene: Option<String>,
        /// Stop after this many seconds.
        #[arg(long)]
        seconds: Option<f32>,
        /// Open a window, which may take focus. Without it nothing is drawn or heard.
        #[arg(long)]
        window: bool,
    },
    /// Save a picture of the game. Opens no window.
    Shot {
        out: PathBuf,
        #[arg(long)]
        scene: Option<String>,
        /// Seconds of game time before the picture.
        #[arg(long, default_value_t = 1.0)]
        after: f32,
        /// Size, such as 1080x1920. The project's own by default.
        #[arg(long)]
        size: Option<Size>,
    },
    /// Play, test and record a game by commands, without a window, focus or sound.
    /// Exits 0 if the game passed, 1 if it failed, 2 if the test itself could not run.
    #[command(subcommand)]
    Play(Play),
    /// Run the game without a window and print its node tree, or one node's properties.
    Inspect {
        /// Full path, such as /root/Main.
        #[arg(long)]
        node: Option<String>,
        #[arg(long)]
        scene: Option<String>,
        #[arg(long, default_value_t = 0.5)]
        after: f32,
        /// Change a property first: name=value, with the value in JSON. Needs --node.
        #[arg(long, requires = "node")]
        set: Vec<String>,
    },
    /// Export to build/. Android gives an APK, iOS an Xcode project.
    Export {
        platform: Platform,
        #[arg(long)]
        release: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Platform {
    Android,
    Ios,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let report = match &cli.command {
        Commands::Doctor => doctor(),
        Commands::New { folder } => new(folder),
        Commands::Check => with_project(&cli.project, "check", check),
        Commands::Test { update_pictures } => with_project(&cli.project, "test", |p, r| test(p, r, *update_pictures)),
        Commands::Run { scene, seconds, window } => {
            with_project(&cli.project, "run", |p, r| run(p, r, scene.as_deref(), *seconds, *window))
        }
        Commands::Shot { out, scene, after, size } => {
            with_project(&cli.project, "shot", |p, r| shot(p, r, out, scene.as_deref(), *after, *size))
        }
        Commands::Play(what) => play::play(what),
        Commands::Inspect { node, scene, after, set } => {
            with_project(&cli.project, "inspect", |p, r| inspect(p, r, node.as_deref(), scene.as_deref(), *after, set))
        }
        Commands::Export { platform, release } => {
            with_project(&cli.project, "export", |p, r| export_game(p, r, *platform, *release))
        }
    };
    // A live game answers in lines, so its report is one line too.
    let live = matches!(cli.command, Commands::Play(Play::Live { .. }));
    match if live { serde_json::to_string(&report) } else { serde_json::to_string_pretty(&report) } {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("manix: {e}"),
    }
    ExitCode::from(report.exit_code)
}

fn with_project(from: &Path, name: &'static str, work: impl FnOnce(&Project, &mut Report)) -> Report {
    let mut report = Report::new(name);
    match Project::open(from) {
        Ok(project) => work(&project, &mut report),
        Err(e) => {
            report.step("project", || Err(e));
        }
    }
    report
}

fn doctor() -> Report {
    let mut report = Report::new("doctor");
    report.step("engine", || export::version().map(|_| Vec::new()));
    report.step("android", export::android_ready);
    report.step("ios", export::ios_ready);
    report
}

fn new(folder: &Path) -> Report {
    let mut report = Report::new("new");
    report.step("copy starter", || {
        if folder.exists() {
            return Err(format!("{} already exists", folder.display()));
        }
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let id: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        if !id.starts_with(|c: char| c.is_ascii_alphabetic()) || name.contains(['"', '\\']) {
            return Err(format!("`{name}` must start with a letter and have no quotes"));
        }
        let starter = engine::repo().join("manix/starter");
        for file in project::walk(&starter, &[])? {
            let to = folder.join(file.strip_prefix(&starter).map_err(|e| e.to_string())?);
            let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let settings = ["project.godot", "export_presets.cfg"].iter().any(|n| file.ends_with(n));
            match String::from_utf8(bytes) {
                Ok(text) if settings => {
                    let text = text.replace("com.example.starter", &format!("com.example.{id}"));
                    project::write(&to, text.replace("\"Manix Starter\"", &format!("\"{name}\"")).as_bytes())?;
                }
                Ok(text) => project::write(&to, text.as_bytes())?,
                Err(e) => project::write(&to, e.as_bytes())?,
            }
        }
        Ok(vec![Problem { severity: Severity::Warning, ..Problem::error(STUDY) }])
    });
    report.data = Some(json!({ "folder": folder, "next": "manix check && manix test" }));
    report
}

/// Builds the extension and imports assets: everything the engine needs to open the game.
fn prepare(project: &Project, report: &mut Report) -> bool {
    report.step("build", || project.build(Target::Macos, false)) && report.step("import", || project.import())
}

fn check(project: &Project, report: &mut Report) {
    report.step("settings", || settings(project));
    report.step("own splash and icon", || brand::check(project));
    report.step("code rules", || project.code_rules());
    report.step("paths", || scenes::check_paths(project));
    report.step("rules stay free of Godot", || {
        let tree = ["tree", "--package", "rules", "--edges", "normal,build", "--prefix", "none"];
        let output = process::run(project.cargo(Compiler::Rustc)?.args(tree), Duration::from_secs(120))?;
        if !output.success {
            return Err(project::tail(&output.stderr, 10));
        }
        let godot = output.stdout.lines().any(|l| l.starts_with("godot"));
        let message = "crates/rules depends on godot. Game rules must build and test without the engine";
        Ok(if godot { vec![Problem::error(message)] } else { Vec::new() })
    });
    if !report.step("clippy", || project.clippy()) || !report.step("build", || project.build(Target::Macos, false)) {
        return;
    }
    // Keep going after a failed import: the next steps explain the cause better.
    report.step("import", || project.import());
    let mut names = Vec::new();
    report.step("scenes match classes", || {
        let (classes, mut problems) = scenes::Classes::load(project)?;
        if classes.rust_names().is_empty() {
            problems.push(Problem::error("the Rust extension registered no classes"));
        }
        for file in project.files(&["tscn", "tres"])? {
            problems.extend(scenes::check_scene(&classes, &project.relative(&file), &project::read(&file)?));
            if file.extension().is_some_and(|e| e == "tscn") {
                names.push(project.res(&file));
            }
        }
        Ok(problems)
    });
    // Each scene runs alone in its own engine, a few at a time.
    let next = Mutex::new(names.into_iter());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(scene) = next.lock().ok().and_then(|mut n| n.next()) {
                    let start = Instant::now();
                    let args = ["--headless", "--fixed-fps", "60", "--quit-after", "30", "--scene", &scene];
                    let problems = engine::run(&project.godot, &args, Duration::from_secs(30))
                        .map_or_else(|e| vec![Problem::error(e)], |(_, p)| p);
                    if let Ok(mut done) = done.lock() {
                        done.push((format!("scene {scene}"), start, problems));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_default();
    done.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, start, problems) in done {
        report.push(name, start, problems);
    }
}

fn settings(project: &Project) -> Result<Vec<Problem>> {
    let mut problems = Vec::new();
    let version = export::version()?;
    if version != project.config.godot {
        problems.push(Problem::error(format!(
            "manix.toml asks for Godot {}, this engine is {version}",
            project.config.godot
        )));
    }
    for file in project.files(&["gd"])? {
        let path = project.res(&file);
        if !project.config.gdscript.iter().any(|g| g.path == path) {
            problems.push(Problem::error(format!(
                "{path} is GDScript. Write it in Rust, or list it in manix.toml with the reason Rust cannot do it"
            )));
        }
    }
    Ok(problems)
}

fn test(project: &Project, report: &mut Report, update_pictures: bool) {
    report.step("rust tests", || {
        // cargo's JSON covers compiling only, so a failed test arrives as the end of its text.
        let output = process::run(
            project.cargo(Compiler::Rustc)?.args(["test", "--workspace", "--no-fail-fast"]),
            Duration::from_secs(1800),
        )?;
        if output.success {
            return Ok(Vec::new());
        }
        let failed: Vec<_> = output.stdout.lines().filter(|l| l.ends_with("... FAILED")).map(Problem::error).collect();
        let detail = if failed.is_empty() { &output.stderr } else { &output.stdout };
        let detail = Problem { severity: Severity::Error, ..Problem::error(project::tail(detail, 30)) };
        Ok(failed.into_iter().chain([detail]).collect())
    });
    let tests = match scene_tests::load(project) {
        Ok(tests) => tests,
        Err(e) => {
            report.step("scene tests", || Err(e));
            return;
        }
    };
    if !tests.is_empty() && prepare(project, report) {
        for test in tests {
            report.step(format!("scene test: {}", test.name), || test.run(project, update_pictures));
        }
    }
}

fn run(project: &Project, report: &mut Report, scene: Option<&str>, seconds: Option<f32>, window: bool) {
    if !prepare(project, report) {
        return;
    }
    let mut log = String::new();
    report.step("run", || {
        let mut command = engine::command(&project.godot)?;
        command.args((!window).then_some("--headless"));
        command.args(scene.map(|s| ["--scene", s]).into_iter().flatten());
        let limit = seconds.map_or(Duration::from_secs(86400), duration);
        let output = process::run(&mut command, limit)?;
        log = output.text();
        let mut problems = engine::scan_log(&log);
        if !output.success && !output.timed_out {
            problems.push(Problem::error(format!("the game ended with {}", output.status)));
        }
        Ok(problems)
    });
    report.data = Some(json!({ "log": project::tail(&engine::strip_ansi(&log), 200) }));
}

fn shot(project: &Project, report: &mut Report, to: &Path, scene: Option<&str>, after: f32, size: Option<Size>) {
    if !prepare(project, report) {
        return;
    }
    let mut data = None;
    report.step("shot", || {
        let out = process::temp_path("shot");
        let mut stage = Stage::start(&Launch {
            project: &project.godot,
            scene,
            size: size.unwrap_or_else(|| project.size()),
            out: &out,
            movie: None,
            limit: Duration::from_secs(60),
            args: &[],
        })?;
        stage.step(play::frames(after))?;
        let picture = stage.shot(to)?.result?;
        data = Some(json!({ "file": to, "width": picture["width"], "height": picture["height"] }));
        let problems = stage.end();
        drop(stage);
        let _ = fs::remove_dir_all(&out);
        Ok(problems)
    });
    report.data = data;
}

fn inspect(
    project: &Project,
    report: &mut Report,
    node: Option<&str>,
    scene: Option<&str>,
    after: f32,
    set: &[String],
) {
    if !prepare(project, report) {
        return;
    }
    let mut data = None;
    report.step("inspect", || {
        let mut game = Game::start_headless(&project.godot, scene)?;
        game.idle(duration(after))?;
        data = Some(match node {
            None => {
                let tree = game.tree()?;
                tree.iter().map(|n| json!({ "path": n.path, "class": n.class })).collect::<Value>()
            }
            Some(path) => {
                let node = game.find(path)?;
                for pair in set {
                    let (name, value) = pair.split_once('=').ok_or_else(|| format!("`{pair}` is not name=value"))?;
                    let value = serde_json::from_str(value).map_err(|e| format!("`{value}` is not JSON: {e}"))?;
                    if !game.properties(&node)?.contains_key(name) {
                        return Err(format!("{path} has no property `{name}`"));
                    }
                    game.set(&node, name, &value)?;
                }
                json!({ "path": node.path, "class": node.class, "properties": game.properties(&node)? })
            }
        });
        Ok(game.stop())
    });
    report.data = data;
}

fn export_game(project: &Project, report: &mut Report, platform: Platform, release: bool) {
    let (target, ready): (_, fn() -> Result<Vec<Problem>>) = match platform {
        Platform::Android => (Target::Android, export::android_ready),
        Platform::Ios => (Target::Ios, export::ios_ready),
    };
    let ok = report.step("machine is ready", ready)
        && report.step(format!("build for {platform:?}"), || project.build(target, release))
        && prepare(project, report);
    if ok {
        let mut file = None;
        report.step("export", || {
            let (path, problems) = export::export(project, target, release)?;
            file = path.exists().then_some(path);
            Ok(problems)
        });
        report.data = Some(json!({ "file": file }));
    }
}

fn duration(seconds: f32) -> Duration {
    Duration::try_from_secs_f32(seconds).unwrap_or_default()
}
