//! Single deep subprocess seam for VMAX Cut v3 (`ffmpeg`, `ffprobe`, `smart-media-cutter` / `smartcut`).
//!
//! Centralizes binary resolution (`bin/` then `PATH`), Windows `CREATE_NO_WINDOW` console hiding,
//! `AtomicBool` cancellation (`child.kill()`), `-progress pipe:1` parsing, and `stderr` diagnostics
//! so no other engine module touches `std::process::Command`.

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::app_root;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Resolve an external tool binary (`ffmpeg`, `ffprobe`, `mpv`, `smart-media-cutter`, `smartcut`),
/// preferring bundled `bin/` over `PATH`.
pub fn resolve_tool(tool_name: &str) -> PathBuf {
    let bin_dir = app_root().join("bin");
    #[cfg(windows)]
    {
        if !tool_name.to_ascii_lowercase().ends_with(".exe") {
            let exe = bin_dir.join(format!("{tool_name}.exe"));
            if exe.is_file() {
                return exe;
            }
        }
    }
    let direct = bin_dir.join(tool_name);
    if direct.is_file() {
        return direct;
    }
    PathBuf::from(tool_name)
}

/// Resolve `ffmpeg` preferring bundled `bin/ffmpeg(.exe)` then `PATH`.
pub fn resolve_ffmpeg() -> PathBuf {
    static CACHE: OnceLock<PathBuf> = OnceLock::new();
    CACHE.get_or_init(|| resolve_tool("ffmpeg")).clone()
}

/// Resolve `ffprobe` preferring bundled `bin/ffprobe(.exe)` then `PATH`.
pub fn resolve_ffprobe() -> PathBuf {
    static CACHE: OnceLock<PathBuf> = OnceLock::new();
    CACHE.get_or_init(|| resolve_tool("ffprobe")).clone()
}

/// Resolve SmartCut CLI binary, preferring `smart-media-cutter` (actively maintained post-Feb 2026)
/// then legacy `smartcut` in `bin/` or `PATH`.
pub fn resolve_smartcut() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            for name in ["smart-media-cutter", "smartcut"] {
                let candidate = resolve_tool(name);
                if candidate.is_file() || is_executable_in_path(&candidate) {
                    return Some(candidate);
                }
            }
            None
        })
        .clone()
}

fn is_executable_in_path(program: &PathBuf) -> bool {
    let mut cmd = Command::new(program);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    configure_hidden(&mut cmd);
    cmd.status().is_ok()
}

fn configure_hidden(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Spawn a hidden child process with piped stdout/stderr and null stdin.
pub fn spawn_hidden(program: &PathBuf, args: &[String]) -> Result<Child, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_hidden(&mut cmd);
    cmd.spawn()
        .map_err(|e| {
            eprintln!("[VMAX Cut] Failed to launch '{}': {e}", program.display());
            "Could not start the export tool. Make sure FFmpeg is installed in bin/ or your system PATH.".to_string()
        })
}

/// Run a command to completion while polling `cancel` every 25 ms; kills the child immediately on cancel.
pub fn run_cancellable_command(
    program: &PathBuf,
    args: &[String],
    cancel: &AtomicBool,
    cancel_msg: &str,
) -> Result<Output, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(cancel_msg.to_string());
    }
    let mut child = spawn_hidden(program, args)?;

    // Drain stdout & stderr concurrently on helper threads so large outputs never deadlock OS pipes.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_handle.join();
            let _ = err_handle.join();
            return Err(cancel_msg.to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Failed waiting for '{}': {e}", program.display()));
            }
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Parse an `ffmpeg -progress pipe:1` key=value line and return elapsed output seconds if present.
pub fn parse_ffmpeg_progress_line(line: &str) -> Option<f64> {
    let trimmed = line.trim();
    if let Some(val) = trimmed.strip_prefix("out_time_us=")
        && let Ok(us) = val.trim().parse::<i64>()
        && us >= 0
    {
        return Some((us as f64) / 1_000_000.0);
    }
    if let Some(val) = trimmed.strip_prefix("out_time_ms=")
        && let Ok(us) = val.trim().parse::<i64>()
        && us >= 0
    {
        // Note: FFmpeg historically emits microseconds for `out_time_ms` as well.
        return Some((us as f64) / 1_000_000.0);
    }
    None
}

/// Run `ffmpeg` with `-progress pipe:1 -nostats`, streaming live `[0.0..1.0]` progress and honoring `cancel`.
pub fn run_ffmpeg_with_progress(
    args: &[String],
    expected_duration_sec: f64,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32),
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Export canceled.".to_string());
    }

    let ffmpeg = resolve_ffmpeg();
    let mut full_args = Vec::with_capacity(args.len() + 5);
    full_args.push("-hide_banner".to_string());
    full_args.push("-nostats".to_string());
    full_args.push("-progress".to_string());
    full_args.push("pipe:1".to_string());
    full_args.extend_from_slice(args);

    let mut child = spawn_hidden(&ffmpeg, &full_args)?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let err_handle = thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut r) = stderr {
            let _ = r.read_to_string(&mut text);
        }
        text
    });

    let denom = expected_duration_sec.max(0.05);
    let mut last_frac: f32 = -1.0;
    let mut last_emit = Instant::now();
    if let Some(out) = stdout {
        let reader = BufReader::new(out);
        for line in reader.lines() {
            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = err_handle.join();
                return Err("Export canceled.".to_string());
            }
            if let Ok(l) = line
                && let Some(elapsed) = parse_ffmpeg_progress_line(&l)
            {
                let frac = (elapsed / denom).clamp(0.0, 0.99) as f32;
                if (frac - last_frac).abs() >= 0.005
                    || last_emit.elapsed() >= Duration::from_millis(50)
                {
                    last_frac = frac;
                    last_emit = Instant::now();
                    on_progress(frac);
                }
            }
        }
    }

    let status = child.wait().map_err(|e| {
        eprintln!("[VMAX Cut] Failed waiting for ffmpeg: {e}");
        "Export stopped unexpectedly while waiting for FFmpeg.".to_string()
    })?;
    let stderr_text = err_handle.join().unwrap_or_default();

    if cancel.load(Ordering::Acquire) {
        return Err("Export canceled.".to_string());
    }
    if !status.success() {
        return Err(format!("FFmpeg failed: {}", tail_error(&stderr_text)));
    }
    on_progress(1.0);
    Ok(())
}

/// Extract the last few non-empty lines from stderr for concise, actionable error messages.
pub fn tail_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let start = lines.len().saturating_sub(4);
    let summary = lines[start..].join(" | ");
    if summary.is_empty() {
        "Export process exited unexpectedly.".to_string()
    } else {
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ffmpeg_progress_line() {
        assert_eq!(parse_ffmpeg_progress_line("out_time_us=2500000"), Some(2.5));
        assert_eq!(
            parse_ffmpeg_progress_line("out_time_ms=1000000\n"),
            Some(1.0)
        );
        assert_eq!(parse_ffmpeg_progress_line("out_time_us=N/A"), None);
        assert_eq!(parse_ffmpeg_progress_line("frame=120"), None);
    }

    #[test]
    fn test_tail_error_keeps_last_four_lines() {
        let err = "a\nb\nc\nd\ne\nf\n";
        assert_eq!(tail_error(err), "c | d | e | f");
        assert!(!tail_error("").is_empty());
    }
}
