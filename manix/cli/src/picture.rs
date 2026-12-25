//! Comparing pictures, and cutting a recording into MP4 files.

use crate::process;
use crate::report::Result;
use crate::stage::FPS;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// A pixel counts as changed when a channel moves by more than this, out of 255.
const PIXEL_TOLERANCE: u8 = 8;
/// The share of pixels that may change when a test does not say.
pub const SHARE: f64 = 0.001;
/// Godot writes AVI, whose sizes are 32 bits wide.
const AVI_LIMIT: u64 = 4_000_000_000;

fn pixels(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let file = File::open(path).map_err(|e| fail(e.to_string()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let size = reader.output_buffer_size().ok_or_else(|| fail("picture is too large".into()))?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(|e| fail(e.to_string()))?;
    data.truncate(info.buffer_size());
    Ok((info.width, info.height, data))
}

/// The share of pixels that changed, from 0 to 1.
fn difference(saved: &Path, now: &Path) -> Result<f64> {
    let ((aw, ah, a), (bw, bh, b)) = (pixels(saved)?, pixels(now)?);
    if (aw, ah, a.len()) != (bw, bh, b.len()) {
        return Err(format!("picture size changed from {aw}x{ah} to {bw}x{bh}"));
    }
    let count = (aw as usize * ah as usize).max(1);
    let size = (a.len() / count).max(1);
    let changed = a.chunks(size).zip(b.chunks(size));
    let changed = changed.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > PIXEL_TOLERANCE)).count();
    #[expect(clippy::cast_precision_loss, reason = "no picture has 2^52 pixels")]
    Ok(changed as f64 / count as f64)
}

/// Compares `now` with `saved`, or replaces `saved` when `update` is set.
pub fn check(saved: &Path, now: &Path, allowed: f64, update: bool) -> Result<f64> {
    if update {
        let bytes = std::fs::read(now).map_err(|e| format!("{}: {e}", now.display()))?;
        crate::project::write(saved, &bytes)?;
        return Ok(0.0);
    }
    if !saved.is_file() {
        return Err(format!(
            "no saved picture {}. Look at {}, then use --update-pictures",
            saved.display(),
            now.display()
        ));
    }
    let share = difference(saved, now)?;
    if share > allowed {
        return Err(format!(
            "{:.2}% of the picture changed, allowed {:.2}%. Saved: {}, now: {}",
            share * 100.0,
            allowed * 100.0,
            saved.display(),
            now.display()
        ));
    }
    Ok(share)
}

/// Part of a recording: file name without ending, first frame, and the frame after the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip(pub String, pub u64, pub u64);

pub fn ffmpeg() -> Result<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let extra = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    let found = std::env::split_paths(&path).chain(extra).map(|d| d.join("ffmpeg")).find(|f| f.is_file());
    found.ok_or_else(|| "a movie needs ffmpeg. Install it with: brew install ffmpeg".into())
}

pub fn cut(movie: &Path, clip: &Clip, out: &Path) -> Result<PathBuf> {
    let Clip(name, from, to) = clip;
    let size = std::fs::metadata(movie).map_err(|e| format!("{}: {e}", movie.display()))?.len();
    if size > AVI_LIMIT {
        return Err("the recording is over 4 GB, more than an AVI file can hold. Record less at once".into());
    }
    let file = out.join(format!("{name}.mp4"));
    #[expect(clippy::cast_precision_loss, reason = "frame numbers are small")]
    let (start, end) = (*from as f64 / FPS as f64, *to as f64 / FPS as f64);
    // `trim` counts frames, so the cut is exact.
    let video = format!(
        "trim=start_frame={from}:end_frame={to},setpts=PTS-STARTPTS,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
    );
    let audio = format!("atrim=start={start:.6}:end={end:.6},asetpts=PTS-STARTPTS");
    let mut command = Command::new(ffmpeg()?);
    command
        .args(["-nostdin", "-y", "-v", "error", "-i"])
        .arg(movie)
        .args(["-vf", &video, "-af", &audio, "-c:v", "libx264", "-preset", "medium", "-crf", "16", "-threads", "3"])
        .args(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"])
        .args(["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"])
        .arg(&file);
    let output = process::run(&mut command, Duration::from_secs(3600))?;
    if !output.success {
        return Err(format!("ffmpeg could not make {}: {}", file.display(), output.stderr.trim()));
    }
    Ok(file)
}
