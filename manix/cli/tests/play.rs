//! `manix play` on two small games in `tests/games`: it must play them, say what is wrong with a
//! broken copy, never pass one by mistake, and never bother the person at this machine.
//! Needs the engine binary and ffmpeg.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ROUND: &str = "
seed 7
expect screen == splash
until screen == menu within 60
tap PlayButton
expect screen == game
step 60
game.catch
step 5
expect score == 10
";

struct Game(PathBuf);

impl Game {
    fn new(source: &str, name: &str) -> Self {
        let folder = std::env::temp_dir().join("manix-test").join(format!("play-{name}"));
        let _ = fs::remove_dir_all(&folder);
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/games").join(source);
        fs::create_dir_all(folder.join("game")).unwrap();
        for file in fs::read_dir(from).unwrap() {
            let file = file.unwrap().path();
            if file.is_file() {
                fs::copy(&file, folder.join("game").join(file.file_name().unwrap())).unwrap();
            }
        }
        Self(folder)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.0.join("game").join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} has no `{from}`");
        fs::write(path, text.replacen(from, to, 1)).unwrap();
    }

    fn scenario(&self, name: &str, steps: &str, rest: &str) -> String {
        let file = self.path(&format!("{name}.toml"));
        fs::write(&file, format!("name = '{name}'\nsteps = '''\n{steps}\n'''\n{rest}")).unwrap();
        file
    }

    fn command(&self, scenario: &str, more: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_manix"));
        let (game, out) = (self.path("game"), self.path("out"));
        command.args(["play", "run", &game, scenario, "--out", &out]).args(more);
        command
    }

    /// Runs these steps and returns the exit code and the report.
    fn play(&self, steps: &str, more: &[&str]) -> (i32, Value) {
        report(&mut self.command(&self.scenario("steps", steps, ""), more))
    }

    #[track_caller]
    fn passes(&self, steps: &str, more: &[&str]) -> Value {
        let (code, report) = self.play(steps, more);
        assert_eq!(code, 0, "{report:#}");
        report
    }

    #[track_caller]
    fn fails(&self, steps: &str, more: &[&str], message: &str) {
        let (code, report) = self.play(steps, more);
        assert!(code == 1 && problems(&report).contains(message), "expected 1 and `{message}`, got {code}: {report:#}");
    }

    fn engine_that_notes_imports(&self) -> String {
        let real = std::env::var("MANIX_GODOT")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../bin/godot.macos.editor.arm64").into());
        let (engine, notes) = (self.path("engine"), self.path("imports"));
        let edit = self.path("edit");
        let script = format!(
            "#!/bin/sh
case \" $* \" in *\" --import \"*) ;; *) exec '{real}' \"$@\" ;; esac
echo import >> '{notes}'
'{real}' \"$@\"
code=$?
if [ -f '{edit}' ]; then sh '{edit}'; rm '{edit}'; fi
exit $code
"
        );
        fs::write(&engine, script).unwrap();
        fs::set_permissions(&engine, fs::Permissions::from_mode(0o755)).unwrap();
        engine
    }

    fn imports_after_playing(&self, scenario: &str, engine: &str) -> usize {
        let (code, report) = report(self.command(scenario, &[]).env("MANIX_GODOT", engine));
        assert_eq!(code, 0, "{report:#}");
        self.imports()
    }

    fn imports(&self) -> usize {
        fs::read_to_string(self.path("imports")).unwrap_or_default().lines().count()
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn report(command: &mut Command) -> (i32, Value) {
    let output = command.output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("no JSON ({e}): {}", String::from_utf8_lossy(&output.stderr)));
    let code = output.status.code().unwrap();
    assert_eq!((report["ok"] == true, &report["exit_code"]), (code == 0, &code.into()));
    (code, report)
}

fn problems(report: &Value) -> String {
    let steps = report["steps"].as_array().unwrap().iter();
    steps.flat_map(|s| s["problems"].as_array().into_iter().flatten()).map(|p| format!("{}\n", p["message"])).collect()
}

fn ffmpeg(tool: &str, args: &[&str]) -> String {
    let path = format!("{}:/opt/homebrew/bin:/usr/local/bin", std::env::var("PATH").unwrap());
    let output = Command::new(tool).env("PATH", path).args(args).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
}

#[test]
fn a_whole_round_and_every_command() {
    let game = Game::new("stars", "round");
    let steps = "
seed 7
state
until screen == menu within 60
shot menu.png
tap PlayButton
step 60
game.catch
expect score == 10
game.autoplay 5       # touches many stars in one command
game.wait_for_timer   # returns a signal
shot game.png
until left == 0 within 600
expect screen == result
expect best >= 20
tap Result/HomeButton
expect screen != result
get /root/Main:score
expect perf.orphans == 0
expect perf.draw_calls < 200
drag 130 880 400 880 over 20
expect slider > 50
tap 270 450
step 1
expect screen == game
hud hide
shot bare.png
hud show
camera 2 100 100 over 5
shot near.png
camera reset
";
    let file = game.scenario("round", steps, "[pictures]\n'menu.png' = 0.0\n'game.png' = 0.0\n'near.png' = 0.0\n");
    let (code, report_) = report(&mut game.command(&file, &[]));
    assert!(code == 1 && problems(&report_).contains("no saved picture"), "{report_:#}");
    assert_eq!(report(&mut game.command(&file, &["--update-pictures"])).0, 0);
    // The same seed gives the same pictures, to the last pixel, though a save file was written.
    let (code, again) = report(&mut game.command(&file, &[]));
    assert_eq!(code, 0, "{again:#}");
    assert_eq!(again["data"]["pictures_compared"], true);
    assert_eq!(again["data"]["frames"], report_["data"]["frames"]);
    let state = &again["data"]["lines"][1]["value"];
    assert_eq!(state["game_commands"].as_array().unwrap().len(), 3);
    // Another seed gives another round, and its pictures are not held against it.
    let (_, other) = report(&mut game.command(&file, &["--seed", "8"]));
    assert_eq!(other["data"]["pictures_compared"], false);

    game.edit("main.tscn", "text = \"Play\"", "text = \"Go\"");
    let (code, changed) = report(&mut game.command(&file, &[]));
    assert!(code == 1 && problems(&changed).contains("of the picture changed"), "{changed:#}");
}

/// The study's ten ways to break a game. Godot itself exits 0 after some of them.
#[test]
fn ten_broken_games() {
    let cases: [(&str, &str, &str, &str, &str); 10] = [
        ("parse-error", "main.gd", "func start() -> void:", "func start( -> void:", "Parse Error"),
        ("missing-scene", "project.godot", "res://main.tscn", "res://nope.tscn", "nope.tscn"),
        (
            "runtime-error",
            "main.gd",
            "\tscore = 0\n",
            "\tscore = 0\n\tvar none: Array = []\n\tnone[3] = 1\n",
            "error in the game",
        ),
        ("crash", "main.gd", "\tscore = 0\n", "\tscore = 0\n\tOS.crash(\"test\")\n", "the game ended early"),
        ("hang", "main.gd", "\tscore = 0\n", "\tscore = 0\n\twhile true: pass\n", "the game hangs"),
        (
            "covered-button",
            "main.tscn",
            "[connection",
            "[node name=\"Veil\" type=\"Control\" parent=\"Hud\"]\noffset_right = 540.0\noffset_bottom = 960.0\n\n[connection",
            "the touch went to 'Veil'",
        ),
        ("renamed-button", "main.tscn", "\"PlayButton\"", "\"StartButton\"", "Buttons on screen: StartButton"),
        ("wrong-rule", "main.gd", "score += 10", "score += 0", "score is 0, expected == 10"),
        ("quits-early", "main.gd", "\tscore = 0\n", "\tscore = 0\n\tget_tree().quit(0)\n", "the game ended early"),
        ("broken-hook", "main.gd", "return {\"screen\"", "return {[\"screen\"", "Parse Error"),
    ];
    in_parallel(&cases, |(name, file, from, to, message)| {
        let game = Game::new("stars", name);
        game.edit(file, from, to);
        // Only the hanging game needs a short limit; the others must not be stopped by a busy machine.
        game.fails(ROUND, if *name == "hang" { &["--limit", "15"] } else { &[] }, message);
    });
}

/// More ways in which a run could pass by mistake.
#[test]
fn no_false_pass() {
    let menu = "until screen == menu within 60\n";
    let cases = [
        ("locked", "", "", "", "tap LockedButton", "is disabled"),
        ("hidden", "", "", "", "tap HomeButton", "no visible 'HomeButton'"),
        (
            "ambiguous",
            "main.tscn",
            "name=\"LockedButton\" type=\"Button\" parent=\"Hud/Menu\"",
            "name=\"PlayButton\" type=\"Button\" parent=\"Hud\"",
            "tap PlayButton",
            "is not unique",
        ),
        ("late", "", "", "", "until score > 0 within 20", "after 20 frames"),
        ("typo", "", "", "", "expect scroe == 0", "no value 'scroe'"),
        ("never", "", "", "", "until scroe == 0 within 20", "scroe never appeared in 20 frames: no value 'scroe'"),
        (
            "gone",
            "main.gd",
            "\tclock += delta\n",
            "\tclock += delta\n\tif clock > 0.6: remove_from_group(\"manix\")\n",
            "until screen == result within 20",
            "screen is gone after 20 frames, it was menu: no value 'screen'",
        ),
        (
            "broken-state",
            "main.gd",
            "\nfunc manix_state() -> Dictionary:\n",
            "\nfunc manix_state() -> Variant:\n\tif screen == \"game\": return 7\n",
            "tap PlayButton\nuntil screen == result within 5000",
            "until screen == result within 5000: manix_state of /root/Main gave 7",
        ),
        ("type", "", "", "", "expect score != menu", "cannot be compared"),
        ("command", "", "", "", "game.dance", "Known: game.catch"),
        (
            "off-screen",
            "main.tscn",
            "offset_left = 120.0",
            "offset_left = 1200.0",
            "tap PlayButton",
            "outside the screen",
        ),
        // The log stays empty here, so only the connection tells.
        (
            "silenced",
            "main.gd",
            "func _ready() -> void:\n",
            "func _ready() -> void:\n\tEngine.print_error_messages = false\n\tpush_error(\"quiet\")\n",
            "step 1",
            "quiet",
        ),
        (
            "error-at-exit",
            "main.gd",
            "func start() -> void:",
            "func _exit_tree() -> void:\n\tpush_error(\"late\")\n\nfunc start() -> void:",
            "step 1",
            "late",
        ),
        (
            "bad-exit-code",
            "main.gd",
            "func start() -> void:",
            "func _exit_tree() -> void:\n\tOS.kill(OS.get_process_id())\n\nfunc start() -> void:",
            "step 1",
            "the engine ended with",
        ),
    ];
    in_parallel(&cases, |(name, file, from, to, step, message)| {
        let game = Game::new("stars", name);
        if !file.is_empty() {
            game.edit(file, from, to);
        }
        game.fails(&format!("{menu}{step}"), &[], message);
    });
}

/// Two at a time, because other tests start games as well.
fn in_parallel<T: Sync>(cases: &[T], work: impl Fn(&T) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    work(case);
                }
            });
        }
    });
}

#[test]
fn until_waits_for_a_game_that_offers_its_values_late_and_restarts_inside_the_app() {
    let game = Game::new("stars", "restart");
    game.edit(
        "main.gd",
        "func _ready() -> void:\n",
        "static var starts: int = 0

func manix_game_restart(_args: Array) -> void:
\tget_tree().reload_current_scene()

func _ready() -> void:
\tstarts += 1
\tremove_from_group(\"manix\")
\tget_tree().create_timer(0.5).timeout.connect(add_to_group.bind(\"manix\"))
",
    );
    game.edit("main.gd", "return {\"screen\"", "return {\"starts\": starts, \"screen\"");
    let steps = "
until screen == menu within 120
expect starts == 1
tap PlayButton
expect screen == game
game.restart
until starts == 2 within 100000
until screen == menu within 120
";
    game.passes(steps, &[]);
}

#[test]
fn warnings_are_listed_apart_from_problems_and_do_not_fail_the_game() {
    let game = Game::new("stars", "warnings");
    let menu = "until screen == menu within 60\n";
    let quiet = game.passes(menu, &[]);
    assert_eq!(quiet["data"]["warnings"], json!([]));

    game.edit(
        "main.gd",
        "\tclick.play()\n\tscore = 0\n",
        "\tfor i: int in 2: push_warning(\"code stopped\")\n\tscore = 0\n",
    );
    let steps = format!("{menu}tap PlayButton\nstep 2");
    let report = game.passes(&steps, &[]);
    assert_eq!(problems(&report), "");
    let (all, lines) = (&report["data"]["warnings"], &report["data"]["lines"]);
    assert_eq!((all[0]["message"].as_str(), all.get(1)), (Some("code stopped"), None), "{report:#}");
    assert!(lines[1]["warnings"][0].as_str().unwrap().starts_with("code stopped"), "{report:#}");
    assert_eq!(lines[2].get("warnings"), None);

    let (code, answers) = live(&game, &steps);
    assert_eq!((code, &answers[2]["warnings"]), (0, &lines[1]["warnings"]), "{answers:#?}");
}

#[test]
fn a_change_is_imported_once_and_compiled_code_never() {
    let game = Game::new("stars", "imports");
    let engine = game.engine_that_notes_imports();
    let scenario = game.scenario("steps", "step 1", "");
    let play = || game.imports_after_playing(&scenario, &engine);
    assert_eq!(play(), 1, "a new project");
    assert_eq!(play(), 1, "nothing changed");
    fs::write(game.path("game/code.wasm"), "one").unwrap();
    assert_eq!(play(), 1, "a new wasm file");
    fs::write(game.path("game/code.wasm"), "another").unwrap();
    assert_eq!(play(), 1, "a changed wasm file");
    game.edit("main.gd", "const ROUND: float = 6.0", "const ROUND: float = 7.0");
    assert_eq!(play(), 2, "a changed script");
}

#[test]
fn a_file_that_changes_while_the_engine_imports_is_imported_by_the_next_run() {
    let game = Game::new("stars", "edited");
    let engine = game.engine_that_notes_imports();
    let scenario = game.scenario("steps", "step 1", "");
    let play = || game.imports_after_playing(&scenario, &engine);
    fs::write(game.path("edit"), format!("echo '# edited' >> '{}'", game.path("game/main.gd"))).unwrap();
    assert_eq!(play(), 1, "a new project");
    assert_eq!(play(), 2, "a script that changed after the engine had read it");
    assert_eq!(play(), 2, "nothing changed");
}

#[test]
fn three_runs_at_once_in_one_folder_import_it_one_time() {
    let game = Game::new("stars", "together");
    let engine = game.engine_that_notes_imports();
    let scenario = game.scenario("steps", "step 1", "");
    let reports: Vec<(i32, Value)> = std::thread::scope(|scope| {
        let runs = ["a", "b", "c"].map(|name| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_manix"));
            command.args(["play", "run", &game.path("game"), &scenario, "--out", &game.path(name)]);
            command.env("MANIX_GODOT", &engine);
            scope.spawn(move || report(&mut command))
        });
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    for (code, report) in reports {
        assert_eq!(code, 0, "{report:#}");
    }
    assert_eq!(game.imports(), 1);
}

#[test]
fn a_test_that_cannot_run_is_not_a_failed_game() {
    let game = Game::new("stars", "setup");
    let two = |command: &mut Command, message: &str| {
        let (code, report) = report(command);
        assert!(code == 2 && problems(&report).contains(message), "expected 2 and `{message}`, got {code}: {report:#}");
        report
    };
    let good = game.scenario("good", "step 1", "");
    two(game.command(&good, &[]).env("MANIX_GODOT", "/nowhere/godot"), "engine binary not found");
    two(&mut game.command(&game.scenario("bad", "jump", ""), &[]), "no such command");
    two(&mut game.command(&game.path("none.toml"), &[]), "none.toml");
    two(&mut game.command(&good, &["--movie", "--size", "101x100"]), "even");
    two(Command::new(env!("CARGO_BIN_EXE_manix")).args(["play", "run", "/nowhere", &good]), "/nowhere");
    // Import first, so that only the start itself can go wrong with this engine.
    game.passes("step 1", &[]);
    let report = two(&mut game.command(&good, &["--limit", "0.001"]), "the game did not start");
    assert_eq!(report["data"]["warnings"], json!([]));
}

#[test]
fn a_movie_has_every_frame_and_sound_in_any_size() {
    let game = Game::new("stars", "movie");
    let steps = "until screen == menu within 60\nclip start press\ntap PlayButton\nstep 30\nclip end\nshot end.png";
    let report = game.passes(steps, &["--movie", "--size", "960x540"]);
    let clip = &report["data"]["movies"][0];
    let file = clip["file"].as_str().unwrap();
    let shown = ffmpeg(
        "ffprobe",
        &[
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,width,height,nb_read_frames",
            "-of",
            "csv",
            file,
        ],
    );
    assert_eq!(clip["frames"], 36);
    assert!(shown.contains("h264,960,540,36") && shown.contains("aac"), "{shown}");
    let sound = ffmpeg("ffmpeg", &["-nostdin", "-i", file, "-af", "volumedetect", "-vn", "-f", "null", "-"]);
    assert!(sound.contains("max_volume: -") && !sound.contains("max_volume: -91"), "{sound}");
    assert!(!game.0.join("out/movie.avi").exists());

    // Pixel-art games draw at a fixed size, so the movie takes its size another way.
    game.edit("project.godot", "\"canvas_items\"", "\"viewport\"");
    let report = game.passes("step 10\nexpect screen == splash", &["--movie", "--size", "1080x1920"]);
    let file = report["data"]["movies"][0]["file"].as_str().unwrap();
    let shown = ffmpeg("ffprobe", &["-v", "error", "-show_entries", "stream=width,height", "-of", "csv", file]);
    assert!(shown.contains("1080,1920"), "{shown}");
}

fn live(game: &Game, input: &str) -> (i32, Vec<Value>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_manix"))
        .args(["play", "live", &game.path("game"), "--out", &game.path("out")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let lines = String::from_utf8_lossy(&output.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    (output.status.code().unwrap(), lines)
}

#[test]
fn live_answers_line_by_line_and_goes_on_after_a_mistake() {
    let game = Game::new("stars", "live");
    let (code, lines) = live(&game, "help\nuntil screen == menu within 60\n\ntap PlayButton\nstate\n");
    assert_eq!((code, lines.len()), (0, 6), "{lines:#?}");
    assert_eq!(lines[4]["value"]["values"]["screen"], "game");
    let (code, lines) = live(&game, "jump\ntap Nothing\nstep 2\n");
    assert_eq!((code, lines.len()), (1, 5), "{lines:#?}");
    assert!(lines[1]["fail"].to_string().contains("no such command") && lines[3]["value"] == true);
}

/// The study tried 2D only.
#[test]
fn a_3d_scene_is_drawn_touched_and_the_same_again() {
    let game = Game::new("cubes", "cubes");
    let steps = "
seed 1
step 60
shot start.png
tap Cube
expect cube == 1
camera 2 200 200 over 20
shot near.png
tap Cube
expect cube == 2
camera reset
step 30
shot end.png
";
    let pictures = "[pictures]\n'start.png' = 0.001\n'near.png' = 0.001\n'end.png' = 0.001\n";
    let file = game.scenario("cubes", steps, pictures);
    assert_eq!(report(&mut game.command(&file, &["--update-pictures"])).0, 0);
    let (code, again) = report(&mut game.command(&file, &[]));
    assert_eq!(code, 0, "{again:#}");
    game.fails("step 2\ntap HiddenCube", &[], "the touch went to 'Glass'");
    game.fails("step 2\ntap BehindCube", &[], "behind the camera");
    game.edit("main.tscn", "albedo_color = Color(0.9, 0.2, 0.15, 1)", "albedo_color = Color(0.2, 0.9, 0.15, 1)");
    let (code, changed) = report(&mut game.command(&file, &[]));
    assert!(code == 1 && problems(&changed).contains("of the picture changed"), "{changed:#}");
}

/// People work on this machine: a game must never come to the front, own a window, even one that
/// is not shown, or have a Dock icon. Starting, recording, crashing and hanging are all watched.
#[test]
fn never_takes_focus_or_opens_a_window() {
    let tool = Path::new(env!("CARGO_TARGET_TMPDIR")).join("focuswatch");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/focuswatch.swift");
    assert!(Command::new("swiftc").arg("-O").arg("-o").arg(&tool).arg(source).status().unwrap().success());
    let mut watch = Command::new(tool).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut said = BufReader::new(watch.stdout.take().unwrap()).lines();
    assert_eq!(said.next().unwrap().unwrap(), "ready");

    let runs: [(&str, &str, &str, &[&str]); 5] = [
        ("focus-play", "stars", "", &[]),
        ("focus-movie", "stars", "", &["--movie", "--size", "1080x1920"]),
        ("focus-3d", "cubes", "", &[]),
        ("focus-crash", "stars", "OS.crash(\"test\")", &[]),
        ("focus-hang", "stars", "while true: pass", &["--limit", "15"]),
    ];
    let games = std::sync::Mutex::new(Vec::new());
    in_parallel(&runs, |(name, source, broken, more)| {
        let game = Game::new(source, name);
        if !broken.is_empty() {
            game.edit("main.gd", "\tscore = 0\n", &format!("\tscore = 0\n\t{broken}\n"));
        }
        let steps = if *source == "cubes" { "step 60\ntap Cube" } else { ROUND };
        let (code, report) = game.play(steps, more);
        assert_eq!(code, i32::from(!broken.is_empty()), "{report:#}");
        games.lock().unwrap().push(report["data"]["pid"].as_i64().unwrap());
    });
    drop(watch.stdin.take());
    let seen: Value = serde_json::from_str(&said.next().unwrap().unwrap()).unwrap();
    assert!(watch.wait().unwrap().success());
    // Without these the watcher saw nothing at all, and its silence would prove nothing.
    for kind in ["front", "windows", "dock"] {
        let pids = seen[kind].as_array().unwrap();
        assert!(!pids.is_empty(), "the watcher found no {kind}: {seen}");
        for game in games.lock().unwrap().iter() {
            assert!(!pids.contains(&(*game).into()), "game {game} is among {kind}: {seen}");
        }
    }
    assert!(seen["longest_gap"].as_f64().unwrap() < 2.0, "the watcher was blind for a while: {seen}");
}
