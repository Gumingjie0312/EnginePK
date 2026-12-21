//! 引擎原始通信日志与崩溃诊断。
//!
//! 每次启动引擎都会在 `<输出目录>/logs/` 下写一份独立日志（包含发送的命令、
//! 引擎 stdout 与 stderr，带时间戳）；进程异常退出或超时判负时，还会在
//! `<输出目录>/logs/crashes/` 写入包含退出状态、原因与最后若干行输出的诊断文件。

use chrono::Local;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// 诊断文件中保留的最近输出行数。
pub const TAIL_LINES: usize = 60;

pub fn logs_dir(output_dir: &Path) -> PathBuf {
    output_dir.join("logs")
}

pub fn crashes_dir(output_dir: &Path) -> PathBuf {
    logs_dir(output_dir).join("crashes")
}

fn sanitize(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "engine".into()
    } else {
        cleaned.chars().take(48).collect()
    }
}

/// 一场对局中单个引擎的日志写入器。
pub struct EngineLog {
    path: PathBuf,
    writer: BufWriter<File>,
    tail: VecDeque<String>,
    lines: u64,
}

impl EngineLog {
    pub fn open(output_dir: &Path, game: u32, side: &str, engine_id: &str) -> Result<Self, String> {
        let dir = logs_dir(output_dir);
        fs::create_dir_all(&dir)
            .map_err(|error| format!("无法创建引擎日志目录 {}：{error}", dir.display()))?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let path = dir.join(format!(
            "{stamp}_g{game:03}_{side}_{}.log",
            sanitize(engine_id)
        ));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("无法创建引擎日志 {}：{error}", path.display()))?;
        Ok(Self {
            path,
            writer: BufWriter::new(file),
            tail: VecDeque::new(),
            lines: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&mut self, tag: &str, text: &str) {
        let time = Local::now().format("%H:%M:%S%.3f");
        let _ = writeln!(self.writer, "[{time}] {tag} {text}");
        let _ = self.writer.flush();
        self.lines += 1;
        if self.tail.len() >= TAIL_LINES {
            self.tail.pop_front();
        }
        self.tail.push_back(format!(
            "{tag} {}",
            text.chars().take(400).collect::<String>()
        ));
    }

    pub fn tail(&self) -> Vec<String> {
        self.tail.iter().cloned().collect()
    }

    pub fn line_count(&self) -> u64 {
        self.lines
    }
}

/// 写入崩溃诊断文件并返回其路径。`detail` 为判负/退出原因，`tail` 为最后输出。
pub fn write_crash_report(
    output_dir: &Path,
    game: u32,
    side: &str,
    engine_id: &str,
    engine_name: &str,
    detail: &str,
    exit_status: Option<&str>,
    log_path: &Path,
    tail: &[String],
) -> Result<PathBuf, String> {
    let dir = crashes_dir(output_dir);
    fs::create_dir_all(&dir)
        .map_err(|error| format!("无法创建崩溃诊断目录 {}：{error}", dir.display()))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!(
        "{stamp}_g{game:03}_{side}_{}_crash.txt",
        sanitize(engine_id)
    ));
    let mut out = String::new();
    out.push_str("EnginePK 引擎崩溃诊断\n");
    out.push_str(&format!(
        "时间：{}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str(&format!("对局：第 {game} 盘\n"));
    out.push_str(&format!(
        "方：{}\n",
        if side == "red" { "红方" } else { "黑方" }
    ));
    out.push_str(&format!("引擎：{engine_name}（{engine_id}）\n"));
    out.push_str(&format!("原因：{detail}\n"));
    out.push_str(&format!(
        "退出状态：{}\n",
        exit_status.unwrap_or("未取得退出码")
    ));
    out.push_str(&format!("完整日志：{}\n", log_path.display()));
    out.push_str(&format!("\n最近 {} 行输出：\n", tail.len()));
    for line in tail {
        out.push_str(line);
        out.push('\n');
    }
    fs::write(&path, out)
        .map_err(|error| format!("无法写入崩溃诊断 {}：{error}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_keep_tail_and_crash_report_contains_details() {
        let dir = std::env::temp_dir().join(format!("enginepk-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut log = EngineLog::open(&dir, 3, "red", "mock/a").unwrap();
        for i in 0..(TAIL_LINES + 5) {
            log.record("<", &format!("info depth {i}"));
        }
        log.record(">", "go");
        assert_eq!(log.tail().len(), TAIL_LINES);
        assert!(log.path().is_file());
        let text = fs::read_to_string(log.path()).unwrap();
        assert!(text.contains("> go"));
        assert!(text.contains("info depth"));
        let path = write_crash_report(
            &dir,
            3,
            "red",
            "mock/a",
            "Mock",
            "引擎进程意外退出",
            Some("exit code: 23"),
            log.path(),
            &log.tail(),
        )
        .unwrap();
        let report = fs::read_to_string(path).unwrap();
        assert!(report.contains("原因：引擎进程意外退出"));
        assert!(report.contains("exit code: 23"));
        assert!(report.contains("> go"));
        let _ = fs::remove_dir_all(&dir);
    }
}
