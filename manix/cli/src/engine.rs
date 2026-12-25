//! Finding and running the engine. Its exit code is not trusted: on macOS a headless run
//! exits 0 after a parse error or a missing scene, so the log decides.

use crate::process::{self, Output};
use crate::report::{Problem, Result, Severity};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The engine checkout this command was built from.
pub fn repo() -> PathBuf {
    let cli = Path::new(env!("CARGO_MANIFEST_DIR"));
    cli.ancestors().nth(2).unwrap_or(cli).to_path_buf()
}

pub fn cache() -> PathBuf {
    std::env::var_os("MANIX_CACHE").map_or_else(|| home().join("Library/Caches/manix"), PathBuf::from)
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from)
}

pub fn binary() -> Result<PathBuf> {
    let path =
        std::env::var_os("MANIX_GODOT").map_or_else(|| repo().join("bin/godot.macos.editor.arm64"), PathBuf::from);
    if path.is_file() {
        return Ok(path);
    }
    Err(format!(
        "engine binary not found at {}. Build it with scons (see docs-manix/core-plan.md) or set MANIX_GODOT",
        path.display()
    ))
}

pub fn command(project: &Path) -> Result<Command> {
    let mut c = Command::new(binary()?);
    c.current_dir(project).args(["--no-header", "--path"]).arg(project);
    Ok(c)
}

/// Runs the engine and returns every problem it printed, plus crashes and time-outs.
pub fn run(project: &Path, args: &[&str], limit: Duration) -> Result<(Output, Vec<Problem>)> {
    let output = process::run(command(project)?.args(args), limit)?;
    let mut problems = scan_log(&output.text());
    if output.timed_out {
        problems.push(Problem::error(format!("engine still running after {}s, stopped", limit.as_secs())));
    } else if !output.success {
        problems.push(Problem::error(format!("engine ended with {}", output.status)));
    }
    Ok((output, problems))
}

pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn scan_log(text: &str) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    let mut open = false; // the previous problem still waits for its "at:" line
    let mut more: Vec<&str> = Vec::new(); // lines since then: the rest of its message, if "at:" follows
    let text = strip_ansi(text);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("at: ") {
            if open && let Some(problem) = problems.last_mut() {
                (problem.file, problem.line) = parse_location(rest);
                for line in more.drain(..).filter(|l| !l.is_empty()) {
                    problem.message.push('\n');
                    problem.message.push_str(line);
                }
            }
            open = false;
        } else if trimmed.contains("handle_crash:") {
            problems.push(Problem::error(trimmed));
        } else if let Some((severity, message)) = engine_message(trimmed) {
            problems.push(Problem { severity, ..Problem::error(message) });
            open = true;
            more.clear();
        } else if open {
            more.push(trimmed);
            open = more.len() < 12;
        }
    }
    problems
}

fn engine_message(line: &str) -> Option<(Severity, &str)> {
    let (kind, message) = line.split_once(": ")?;
    match kind {
        "ERROR" | "SCRIPT ERROR" | "SHADER ERROR" | "USER ERROR" | "USER SCRIPT ERROR" => {
            Some((Severity::Error, message))
        }
        "WARNING" | "USER WARNING" => Some((Severity::Warning, message)),
        _ => None,
    }
}

/// `func (res://a.gd:3)` -> file and line.
fn parse_location(text: &str) -> (Option<String>, Option<u32>) {
    let inner = text.rsplit_once('(').map(|(_, r)| r.trim_end_matches(')'));
    match inner.and_then(|i| i.rsplit_once(':')) {
        Some((file, line)) => (Some(file.to_owned()), line.parse().ok()),
        None => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_errors_carry_their_location() {
        let log = "\u{1b}[1mhi\nSCRIPT ERROR: Parse Error: bad\n          at: GDScript::reload (res://a.gd:3)\nWARNING: meh\nfine: ERROR\n";
        let p = scan_log(log);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].file.as_deref(), p[0].line), (Some("res://a.gd"), Some(3)));
        assert_eq!(p[1].severity, Severity::Warning);
    }

    #[test]
    fn long_messages_are_kept_and_later_output_is_not() {
        let p = scan_log("ERROR: [panic a.rs:3]\n  no node\n  at: f (b.rs:9)\nhello\nERROR: x\nprinted by the game\n");
        assert_eq!(p[0].message, "[panic a.rs:3]\nno node");
        assert_eq!(p[1].message, "x");
    }
}
