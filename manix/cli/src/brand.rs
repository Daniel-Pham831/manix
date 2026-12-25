//! Godot puts its own splash and icons into an app wherever a game leaves its own out. This says where.

use crate::project::{Project, read};
use crate::report::{Problem, Result};

const ANDROID: [&str; 3] =
    ["launcher_icons/adaptive_background_432x432", "launcher_icons/adaptive_monochrome_432x432", "splash_screen/icon"];

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim_matches('"'))
}

pub fn check(project: &Project) -> Result<Vec<Problem>> {
    let mut problems = Vec::new();
    let mut picture = |file: &str, text: &str, key: &str| {
        let path = value(text, key).unwrap_or_default();
        let there = path.strip_prefix("res://").is_some_and(|p| project.godot.join(p).is_file());
        if !there {
            let message = format!("`{key}` names no picture of this game, so the app would show Godot's own");
            problems.push(Problem::error(message).at(format!("godot/{file}"), 1));
        }
    };
    let settings = read(&project.godot.join("project.godot"))?;
    picture("project.godot", &settings, "config/icon");
    picture("project.godot", &settings, "boot_splash/image");
    let presets = read(&project.godot.join("export_presets.cfg")).unwrap_or_default();
    // Each preset and its options are two sections, and the options carry the platform's own names.
    let android: Vec<_> = presets.split("\n[preset.").filter(|p| p.contains("package/unique_name=")).collect();
    for preset in &android {
        for key in ANDROID {
            picture("export_presets.cfg", preset, key);
        }
    }
    let mut setting = |file: &str, text: &str, key: &str| {
        if value(text, key) != Some("true") {
            problems.push(Problem::error(format!("`{key}` must be true")).at(format!("godot/{file}"), 1));
        }
    };
    // Without it the engine starts on an empty screen after the launch screen of iOS, which flashes.
    setting("project.godot", &settings, "boot_splash/show_image");
    for preset in &android {
        setting("export_presets.cfg", preset, "splash_screen/disable_godot_boot_splash");
    }
    Ok(problems)
}
