//! The one shape every command prints: JSON on stdout, exit code 0 only when `ok`.

use serde::Serialize;
use std::time::Instant;

pub type Result<T, E = String> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

impl Problem {
    pub fn error(message: impl Into<String>) -> Self {
        Self { severity: Severity::Error, message: message.into(), file: None, line: None }
    }

    pub fn at(mut self, file: impl Into<String>, line: u32) -> Self {
        self.file = Some(file.into());
        self.line = Some(line);
        self
    }
}

pub fn unique(found: Vec<Problem>) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    for problem in found {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
    problems
}

#[derive(Debug, Serialize)]
pub struct Step {
    pub name: String,
    pub ok: bool,
    pub ms: u128,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub ok: bool,
    /// 0 passed, 1 failed. `manix play` also has 2: the test itself could not run.
    pub exit_code: u8,
    pub command: &'static str,
    pub steps: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl Report {
    pub fn new(command: &'static str) -> Self {
        Self { ok: true, exit_code: 0, command, steps: Vec::new(), data: None }
    }

    /// Runs one step and records it. Returns whether it passed.
    pub fn step(&mut self, name: impl Into<String>, work: impl FnOnce() -> Result<Vec<Problem>>) -> bool {
        let name = name.into();
        eprintln!("manix: {name}");
        let start = Instant::now();
        let problems = work().unwrap_or_else(|e| vec![Problem::error(e)]);
        self.push(name, start, problems)
    }

    pub fn push(&mut self, name: String, start: Instant, found: Vec<Problem>) -> bool {
        let problems = unique(found);
        let ok = problems.iter().all(|p| p.severity != Severity::Error);
        self.ok &= ok;
        if !ok && self.exit_code == 0 {
            self.exit_code = 1;
        }
        self.steps.push(Step { name, ok, ms: start.elapsed().as_millis(), problems });
        ok
    }
}
