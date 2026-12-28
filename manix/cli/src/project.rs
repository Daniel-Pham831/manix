//! A game project on disk, and building its Rust part.

use crate::engine;
use crate::process;
use crate::report::{Problem, Result, Severity};
use crate::scenario::Size;
use serde::Deserialize;
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const CARGO_LIMIT: Duration = Duration::from_secs(1800);
const NDK_API: u32 = 24;
const WRITTEN_BY_IMPORT: [&str; 3] = ["import", "uid", "translation"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Engine version the game is made for, such as "4.8.stable".
    pub godot: String,
    /// Every GDScript file must be listed here with the reason Rust cannot do the job.
    #[serde(default)]
    pub gdscript: Vec<GdScript>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GdScript {
    pub path: String,
    pub reason: String,
}

pub struct Project {
    pub root: PathBuf,
    pub godot: PathBuf,
    pub config: Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compiler {
    Rustc,
    Clippy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Macos,
    Android,
    Ios,
}

impl Target {
    fn triple(self) -> Option<&'static str> {
        match self {
            Self::Macos => None,
            Self::Android => Some("aarch64-linux-android"),
            Self::Ios => Some("aarch64-apple-ios"),
        }
    }

    pub fn library(self) -> &'static str {
        match self {
            Self::Macos => "bin/macos/libgame.dylib",
            Self::Android => "bin/android/libgame.so",
            Self::Ios => "bin/ios/libgame.dylib",
        }
    }
}

impl Project {
    pub fn open(from: &Path) -> Result<Self> {
        let from = from.canonicalize().map_err(|e| format!("{}: {e}", from.display()))?;
        let root = from
            .ancestors()
            .find(|d| d.join("manix.toml").is_file())
            .ok_or_else(|| format!("no manix.toml in {} or above it", from.display()))?
            .to_path_buf();
        let text = read(&root.join("manix.toml"))?;
        let config: Config = toml::from_str(&text).map_err(|e| format!("manix.toml: {e}"))?;
        if let Some(empty) = config.gdscript.iter().find(|g| g.reason.trim().is_empty()) {
            return Err(format!("manix.toml: {} needs a reason", empty.path));
        }
        Ok(Self { godot: root.join("godot"), root, config })
    }

    /// A game to play: a manix game, or any folder with a `project.godot`.
    pub fn open_to_play(from: &Path) -> Result<Self> {
        let folder = from.canonicalize().map_err(|e| format!("{}: {e}", from.display()))?;
        if !folder.join("project.godot").is_file() {
            return Self::open(&folder);
        }
        match Self::open(&folder) {
            Ok(project) if project.godot == folder => Ok(project),
            _ => Ok(Self {
                root: folder.clone(),
                godot: folder,
                config: Config { godot: String::new(), gdscript: Vec::new() },
            }),
        }
    }

    /// The window size in the project settings.
    pub fn size(&self) -> Size {
        let text = fs::read_to_string(self.godot.join("project.godot")).unwrap_or_default();
        let side = |name: &str, default: u32| {
            let key = format!("window/size/viewport_{name}=");
            text.lines().find_map(|l| l.strip_prefix(&key)?.trim().parse().ok()).unwrap_or(default)
        };
        Size(side("width", 1152), side("height", 648))
    }

    pub fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).unwrap_or(path).display().to_string()
    }

    /// Cargo with the shared build folder, so all games compile godot-rust only once.
    ///
    /// Cargo gives the crates of two copies of one game the same identity, and would reuse the
    /// result of one worktree for another. The path of a workspace wrapper is part of that
    /// identity, and only for the game's own crates, so every project gets its own wrapper.
    pub fn cargo(&self, compiler: Compiler) -> Result<Command> {
        let mut hasher = DefaultHasher::new();
        self.root.hash(&mut hasher);
        let out = engine::cache().join("out").join(format!("{:016x}", hasher.finish()));
        let (name, script) = match compiler {
            Compiler::Rustc => ("rustc.sh", "#!/bin/sh\nexec \"$@\"\n"),
            Compiler::Clippy => ("clippy.sh", "#!/bin/sh\nexec clippy-driver \"$@\"\n"),
        };
        let wrapper = out.join(name);
        if fs::read_to_string(&wrapper).ok().as_deref() != Some(script) {
            // Rename into place: another manix may be running this very script.
            let part = out.join(format!("{name}.{}", std::process::id()));
            write(&part, script.as_bytes())?;
            fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            fs::rename(&part, &wrapper).map_err(|e| e.to_string())?;
        }
        let mut c = Command::new("cargo");
        c.current_dir(&self.root)
            .env("CARGO_BUILD_BUILD_DIR", engine::cache().join("build"))
            .env("CARGO_TARGET_DIR", out)
            .env("RUSTC_WORKSPACE_WRAPPER", wrapper)
            .env("CARGO_TERM_COLOR", "never");
        if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
            c.env("CARGO_BUILD_JOBS", std::env::var("MANIX_JOBS").unwrap_or_else(|_| "4".into()));
        }
        Ok(c)
    }

    /// The game's own rules for where code goes, if it has them: `tools/rules/check.py`.
    pub fn code_rules(&self) -> Result<Vec<Problem>> {
        #[derive(Deserialize)]
        struct Found {
            path: String,
            line: u32,
            rule: String,
            what: String,
            why: String,
            fix: String,
        }
        let script = self.root.join("tools/rules/check.py");
        if !script.is_file() {
            return Ok(Vec::new());
        }
        let output = process::run(Command::new("python3").arg(&script).arg("--json"), Duration::from_secs(60))?;
        let found: Vec<Found> =
            serde_json::from_str(&output.stdout).map_err(|e| format!("{e}: {}", tail(&output.stderr, 10)))?;
        let problem = |f: Found| {
            Problem::error(format!("{}: {}. Why: {}. Fix: {}", f.rule, f.what, f.why, f.fix)).at(f.path, f.line)
        };
        Ok(found.into_iter().map(problem).collect())
    }

    /// Compiles everything, tests included, with clippy. Warnings count as errors.
    pub fn clippy(&self) -> Result<Vec<Problem>> {
        let mut c = self.cargo(Compiler::Clippy)?;
        c.args(["check", "--workspace", "--all-targets", "--message-format=json"]);
        let output = process::run(&mut c, CARGO_LIMIT)?;
        let mut problems: Vec<Problem> = output.stdout.lines().filter_map(compiler_message).collect();
        for problem in &mut problems {
            problem.severity = Severity::Error;
        }
        if !output.success && problems.is_empty() {
            problems.push(Problem::error(tail(&output.stderr, 15)));
        }
        Ok(problems)
    }

    /// Builds the extension and puts it where `game.gdextension` looks for it.
    pub fn build(&self, target: Target, release: bool) -> Result<Vec<Problem>> {
        let ndk = if target == Target::Android { Some(ndk_linker()?) } else { None };
        let mut args = vec!["build", "--package", "game"];
        args.extend(target.triple().map(|t| ["--target", t]).into_iter().flatten());
        if release {
            args.push("--release");
        }
        args.push("--message-format=json-render-diagnostics");
        let mut c = self.cargo(Compiler::Rustc)?;
        c.args(&args);
        if let Some(linker) = ndk {
            c.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", linker);
            // Google Play needs 16 KB pages; NDK 27 does not do that by default.
            c.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS", "-C link-arg=-Wl,-z,max-page-size=16384");
        }
        if target == Target::Ios {
            c.env("IPHONEOS_DEPLOYMENT_TARGET", "15.0");
        }
        let output = process::run(&mut c, CARGO_LIMIT)?;
        if !output.success {
            return Ok(vec![Problem::error(tail(&output.stderr, 30))]);
        }
        let library = output.stdout.lines().filter_map(built_library).next_back();
        let library = library.ok_or("cargo built no dynamic library for package `game`")?;
        install(&library, &self.godot.join(target.library()))?;
        Ok(Vec::new())
    }

    /// Lists the extension before the first import. Without this, Godot 4.8 crashes on exit
    /// when `--import` meets an extension it has not seen before.
    pub fn register_extensions(&self) -> Result<()> {
        let list = self.godot.join(".godot/extension_list.cfg");
        let mut known = fs::read_to_string(&list).unwrap_or_default();
        let before = known.len();
        for file in self.files(&["gdextension"])? {
            let path = self.res(&file);
            if !known.lines().any(|l| l == path) {
                known.push_str(&path);
                known.push('\n');
            }
        }
        if known.len() != before {
            write(&list, known.as_bytes())?;
        }
        Ok(())
    }

    pub fn import(&self) -> Result<Vec<Problem>> {
        // Importing starts the whole editor, so skip it when no file changed since a clean one.
        let stamp = self.godot.join(".godot/manix_import");
        let _alone = lock(&stamp.with_extension("lock"))?;
        if fs::read_to_string(&stamp).is_ok_and(|old| self.fingerprint(&[]).is_ok_and(|new| new == old)) {
            return Ok(Vec::new());
        }
        self.register_extensions()?;
        let before = self.fingerprint(&WRITTEN_BY_IMPORT)?;
        let (_, problems) = engine::run(&self.godot, &["--headless", "--import"], Duration::from_secs(300))?;
        if problems.is_empty() {
            let imported = self.fingerprint(&[])?;
            // The engine may have read a file before it changed, so then the next run imports again.
            if self.fingerprint(&WRITTEN_BY_IMPORT)? == before {
                write(&stamp, imported.as_bytes())?;
            }
        }
        Ok(problems)
    }

    /// Changes when any file the engine imports is added, removed or edited, except files with
    /// one of these extensions.
    fn fingerprint(&self, except: &[&str]) -> Result<String> {
        let mut hasher = DefaultHasher::new();
        engine::binary()?.hash(&mut hasher);
        for file in self.files(&[])?.iter().filter(|f| !has_extension(f, &["wasm"]) && !has_extension(f, except)) {
            let info = fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
            (file, info.len(), info.modified().ok()).hash(&mut hasher);
        }
        Ok(format!("{:016x}", hasher.finish()))
    }

    /// Files under `godot/` with one of these extensions, sorted, without caches and libraries.
    pub fn files(&self, extensions: &[&str]) -> Result<Vec<PathBuf>> {
        walk(&self.godot, extensions)
    }

    pub fn rust_files(&self) -> Result<Vec<PathBuf>> {
        walk(&self.root.join("crates"), &["rs"])
    }

    pub fn res(&self, file: &Path) -> String {
        format!("res://{}", file.strip_prefix(&self.godot).unwrap_or(file).display())
    }
}

/// Newest NDK we can find: ANDROID_NDK_ROOT, the manix SDK folder, then Unity's.
pub fn ndk_linker() -> Result<PathBuf> {
    let mut roots: Vec<PathBuf> = std::env::var_os("ANDROID_NDK_ROOT").map(PathBuf::from).into_iter().collect();
    let children = |dir: PathBuf| {
        let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        all.reverse();
        all
    };
    roots.extend(children(engine::cache().join("android-sdk/ndk")));
    roots.extend(
        children("/Applications/Unity/Hub/Editor".into())
            .into_iter()
            .map(|v| v.join("PlaybackEngines/AndroidPlayer/NDK")),
    );
    let tool = format!("toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android{NDK_API}-clang");
    roots
        .iter()
        .map(|r| r.join(&tool))
        .find(|p| p.is_file())
        .ok_or_else(|| "Android NDK not found. Set ANDROID_NDK_ROOT to an NDK, version 27 or later".into())
}

/// Copy, then rename: overwriting a loaded library in place makes macOS kill its user.
fn install(from: &Path, to: &Path) -> Result<()> {
    let bytes = fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if fs::read(to).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let part = to.with_extension("part");
    write(&part, &bytes)?;
    fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display()))
}

fn compiler_message(line: &str) -> Option<Problem> {
    let json: serde_json::Value = serde_json::from_str(line).ok()?;
    let message = json.get("message").filter(|_| json["reason"] == "compiler-message")?;
    let severity = match message["level"].as_str()? {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        _ => return None,
    };
    let code = message["code"]["code"].as_str().map(|c| format!(" [{c}]")).unwrap_or_default();
    let text = message["message"].as_str()?;
    if text.starts_with("aborting due to") || text.ends_with("warnings emitted") || text.ends_with("warning emitted") {
        return None;
    }
    let span = message["spans"].as_array()?.iter().find(|s| s["is_primary"] == true);
    Some(Problem {
        severity,
        message: format!("{text}{code}"),
        file: span.and_then(|s| s["file_name"].as_str()).map(str::to_owned),
        line: span.and_then(|s| s["line_start"].as_u64()).and_then(|l| l.try_into().ok()),
    })
}

fn built_library(line: &str) -> Option<PathBuf> {
    let json: serde_json::Value = serde_json::from_str(line).ok()?;
    if json["reason"] != "compiler-artifact" || json["target"]["name"] != "game" {
        return None;
    }
    let files = json["filenames"].as_array()?.iter().filter_map(|f| f.as_str());
    files.map(PathBuf::from).find(|f| f.extension().is_some_and(|e| e == "dylib" || e == "so"))
}

pub fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.trim_end().lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

pub fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn lock(path: &Path) -> Result<File> {
    write(path, b"")?;
    let locked = File::open(path).and_then(|file| file.lock().map(|()| file));
    locked.map_err(|e| format!("{}: {e}", path.display()))
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|e| extensions.iter().any(|x| e == *x))
}

pub fn walk(dir: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                let hidden = name.starts_with('.') && name != ".claude";
                if !hidden && name != "bin" && name != "target" {
                    open.push(path);
                }
            } else if extensions.is_empty() || has_extension(&path, extensions) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}
