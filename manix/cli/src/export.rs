//! Exporting, and saying exactly what this machine lacks before trying.

use crate::engine;
use crate::process;
use crate::project::{Project, Target, ndk_linker, read, write};
use crate::report::{Problem, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn data_dir() -> PathBuf {
    engine::home().join("Library/Application Support/Godot")
}

/// "4.8.stable" from "4.8.stable.custom_build.6b1d9928d".
pub fn version() -> Result<String> {
    let output = process::run(Command::new(engine::binary()?).arg("--version"), Duration::from_secs(20))?;
    let full = output.stdout.trim().to_owned();
    let end = full.find(".custom_build").or_else(|| full.find(".official")).unwrap_or(full.len());
    if full.is_empty() { Err("the engine printed no version".into()) } else { Ok(full[..end].to_owned()) }
}

fn settings_file(version: &str) -> PathBuf {
    let numbers: Vec<_> = version.split('.').take(2).collect();
    data_dir().join(format!("editor_settings-{}.tres", numbers.join(".")))
}

fn setting(text: &str, key: &str) -> Option<PathBuf> {
    let line = text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(" = "))?;
    Some(PathBuf::from(line.trim().trim_matches('"'))).filter(|p| !p.as_os_str().is_empty())
}

/// SDK folders this engine version insists on, read from its own source.
fn required_packages() -> Result<Vec<String>> {
    let source = read(&engine::repo().join("editor/export/android_sdk_manager.cpp"))?;
    let list = source.split("ANDROID_SDK_PACKAGES[ANDROID_SDK_PACKAGES_COUNT] = {").nth(1);
    let list = list.and_then(|l| l.split("};").next()).ok_or("cannot read the engine's Android package list")?;
    let required = list.lines().filter(|l| l.contains(", true }"));
    Ok(required.filter_map(|l| l.split('"').nth(1)).map(str::to_owned).collect())
}

fn templates(version: &str, names: &[&str]) -> Vec<Problem> {
    let dir = data_dir().join("export_templates").join(version);
    names
        .iter()
        .filter(|n| !dir.join(n).is_file())
        .map(|n| Problem::error(format!("export template missing: {}", dir.join(n).display())))
        .collect()
}

fn rust_target(triple: &str) -> Vec<Problem> {
    let output = process::run(
        Command::new("rustc").args(["--print", "target-libdir", "--target", triple]),
        Duration::from_secs(20),
    );
    if output.is_ok_and(|o| Path::new(o.stdout.trim()).is_dir()) {
        return Vec::new();
    }
    vec![Problem::error(format!("Rust target missing. Run: rustup target add {triple}"))]
}

pub fn android_ready() -> Result<Vec<Problem>> {
    let version = version()?;
    let mut problems = templates(&version, &["android_debug.apk", "android_release.apk"]);
    problems.extend(rust_target("aarch64-linux-android"));
    problems.extend(ndk_linker().err().map(Problem::error));
    let file = settings_file(&version);
    let text = read(&file).unwrap_or_default();
    let (java, sdk) = ("export/android/java_sdk_path", "export/android/android_sdk_path");
    match setting(&text, java) {
        Some(path) if path.join("bin/java").is_file() => {}
        path => problems.push(Problem::error(format!(
            "JDK 17 missing: {} has no bin/java. Set `{java}` in {}",
            path.unwrap_or_default().display(),
            file.display()
        ))),
    }
    let path = setting(&text, sdk).unwrap_or_default();
    for package in required_packages()? {
        if !path.join(&package).is_dir() {
            problems.push(Problem::error(format!(
                "Android SDK package missing: {package} in `{}`. Install it from Google, or point `{sdk}` in {} at an SDK that has it",
                path.display(),
                file.display()
            )));
        }
    }
    Ok(problems)
}

pub fn ios_ready() -> Result<Vec<Problem>> {
    let mut problems = templates(&version()?, &["ios.zip"]);
    problems.extend(rust_target("aarch64-apple-ios"));
    let sdk =
        process::run(Command::new("xcrun").args(["--sdk", "iphoneos", "--show-sdk-path"]), Duration::from_secs(30));
    if !sdk.is_ok_and(|o| o.success) {
        problems.push(Problem::error("iOS SDK missing. Install Xcode with iOS support"));
    }
    Ok(problems)
}

/// Exports to `build/<platform>/` and returns the path of the result.
pub fn export(project: &Project, target: Target, release: bool) -> Result<(PathBuf, Vec<Problem>)> {
    let (preset, file) = match target {
        Target::Android => ("Android", "build/android/game.apk"),
        Target::Ios => ("iOS", "build/ios/game.xcodeproj"),
        Target::Macos => return Err("macOS export is not supported yet".into()),
    };
    let result = project.root.join(file);
    if let Some(dir) = result.parent() {
        // An old result must not pass for a new one.
        let _ = std::fs::remove_dir_all(dir);
        write(&dir.join(".gdignore"), b"")?;
    }
    let mode = if release { "--export-release" } else { "--export-debug" };
    let args = ["--headless", mode, preset, &result.to_string_lossy()];
    let (_, mut problems) = engine::run(&project.godot, &args, Duration::from_secs(600))?;
    if !result.exists() {
        problems.push(Problem::error(format!("{} was not created", result.display())));
    } else if target == Target::Android {
        let list = process::run(Command::new("unzip").arg("-l").arg(&result), Duration::from_secs(60))?;
        if !list.stdout.contains("lib/arm64-v8a/libgame.so") {
            problems.push(Problem::error("the APK does not contain libgame.so"));
        }
    } else if !result.with_file_name("game").join("dylibs/bin/ios/libgame.framework/libgame").is_file() {
        problems.push(Problem::error("the Xcode project does not contain libgame"));
    }
    Ok((result, problems))
}
