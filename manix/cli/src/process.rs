//! Child processes that always end: every run has a time limit.

use crate::report::Result;
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub struct Output {
    pub success: bool,
    pub timed_out: bool,
    pub status: String,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn text(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

/// A path in the temp folder that no other manix process uses.
pub fn temp_path(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("manix-{}-{n}-{name}", std::process::id()))
}

pub fn run(command: &mut Command, limit: Duration) -> Result<Output> {
    // Files instead of pipes: a chatty child can never block on a full pipe.
    let (out_path, err_path) = (temp_path("out"), temp_path("err"));
    let create = |p: &PathBuf| File::create(p).map_err(|e| format!("cannot create {}: {e}", p.display()));
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(create(&out_path)?)
        .stderr(create(&err_path)?)
        .spawn()
        .map_err(|e| format!("cannot start {program}: {e}"))?;
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().map_err(|e| format!("lost {program}: {e}"))? {
            Some(status) => break status,
            None if start.elapsed() > limit => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().map_err(|e| format!("lost {program}: {e}"))?;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let read = |p: &PathBuf| {
        let text = String::from_utf8_lossy(&fs::read(p).unwrap_or_default()).into_owned();
        let _ = fs::remove_file(p);
        text
    };
    Ok(Output {
        success: status.success() && !timed_out,
        timed_out,
        status: status.to_string(),
        stdout: read(&out_path),
        stderr: read(&err_path),
    })
}
