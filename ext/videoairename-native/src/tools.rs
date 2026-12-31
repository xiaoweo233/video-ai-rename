//! Executable discovery and child-process execution with timeout/cancellation.

use crate::config::app_dir;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(program);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

#[cfg(not(windows))]
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    Command::new(program)
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn from_path(name: &str) -> Option<PathBuf> {
    let file = exe_name(name);
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&file);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn find_ffmpeg(settings: &crate::dto::Settings) -> Option<PathBuf> {
    find_tool("ffmpeg", &settings.ffmpeg_path, "VAIR_FFMPEG")
}

pub fn find_ffprobe(settings: &crate::dto::Settings) -> Option<PathBuf> {
    find_tool("ffprobe", &settings.ffprobe_path, "VAIR_FFPROBE")
}

fn find_tool(name: &str, manual: &str, env_key: &str) -> Option<PathBuf> {
    let file = exe_name(name);
    let manual = manual.trim();
    if !manual.is_empty() {
        let p = PathBuf::from(manual);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir() {
            let candidate = p.join(&file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(v) = std::env::var_os(env_key)
        && !v.is_empty() {
            let p = PathBuf::from(v);
            if p.is_file() {
                return Some(p);
            }
            if p.is_dir() {
                let candidate = p.join(&file);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    if let Ok(base) = app_dir() {
        for candidate in [base.join(&file), base.join("bin").join(&file), base.join("ffmpeg").join(&file)] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent() {
            for candidate in [dir.join(&file), dir.join("vair-app").join(&file), dir.join("vair-app").join("bin").join(&file)] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    from_path(name)
}

pub fn find_whisper_cli(dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth > 5 {
            return None;
        }
        let entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
        for p in &entries {
            if p.is_file()
                && let Some(n) = p.file_name().and_then(|x| x.to_str())
                    && (n.eq_ignore_ascii_case("whisper-cli.exe") || n.eq_ignore_ascii_case("whisper-cli")) {
                        return Some(p.clone());
                    }
        }
        for p in &entries {
            if p.is_dir()
                && let Some(f) = walk(p, depth + 1) {
                    return Some(f);
                }
        }
        None
    }
    walk(dir, 0)
}

pub fn whisper_cli_path(settings: &crate::dto::Settings) -> Option<PathBuf> {
    let name = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };
    let manual = settings.whisper_engine_path.trim();
    if !manual.is_empty() {
        let p = PathBuf::from(manual);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir()
            && let Some(f) = find_whisper_cli(&p) {
                return Some(f);
            }
    }
    if let Some(v) = std::env::var_os("VAIR_WHISPER_CLI") {
        let p = PathBuf::from(v);
        if p.is_dir() {
            if let Some(f) = find_whisper_cli(&p) {
                return Some(f);
            }
        } else if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(base) = app_dir() {
        for candidate in [base.join("engine").join("whisper"), base.clone()] {
            if let Some(f) = find_whisper_cli(&candidate) {
                return Some(f);
            }
        }
    }
    from_path(name.trim_end_matches(".exe"))
}

pub struct CommandOutput {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn read_all<R: Read + Send + 'static>(mut reader: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let _ = reader.read_to_end(&mut data);
        data
    })
}

/// Runs `cmd` to completion, polling for timeout and cancellation. The child is always reaped.
pub fn run_capture(
    mut cmd: Command,
    timeout_secs: u64,
    cancel: Option<&AtomicBool>,
) -> Result<CommandOutput, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动进程失败：{e}"))?;
    let stdout = read_all(child.stdout.take().ok_or("无法读取子进程输出")?);
    let stderr = read_all(child.stderr.take().ok_or("无法读取子进程错误输出")?);
    let start = Instant::now();
    let timeout = Duration::from_secs(timeout_secs.max(1));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待进程失败：{e}"));
            }
        }
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已取消".into());
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("进程超时（{} 秒）", timeout_secs));
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    Ok(CommandOutput {
        success: status.success(),
        stdout,
        stderr,
    })
}

pub fn stderr_tail(bytes: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= max_chars {
        trimmed.to_string()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}
