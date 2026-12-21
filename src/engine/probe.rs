//! 引擎探测：`enginepk probe` 与窗口的“添加引擎/重新探测”共用。

use super::parser::parse_option_line;
use super::process::{read_line_lossy, spawn_engine_command};
use super::protocol::Protocol;
use super::EngineInfo;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// 发送 `uci`，读取 `id` 与全部 `option`，等到 `uciok` 后退出引擎。
pub fn probe_engine(path: &Path, args: &[String], timeout: Duration) -> Result<EngineInfo, String> {
    probe_engine_with_protocol(path, args, timeout, Protocol::Uci)
}

/// 按协议探测：UCI 发送 `uci` 等 `uciok`，UCCI 发送 `ucci` 等 `ucciok`。
pub fn probe_engine_with_protocol(
    path: &Path,
    args: &[String],
    timeout: Duration,
    protocol: Protocol,
) -> Result<EngineInfo, String> {
    if !path.is_file() {
        return Err(format!("找不到引擎可执行文件：{}", path.display()));
    }
    let mut child = spawn_engine_command(path, args)
        .spawn()
        .map_err(|e| format!("无法启动引擎 {}：{e}", path.display()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法取得引擎 stdout".to_string())?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法取得引擎 stdin".to_string())?;
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        while let Ok(Some(line)) = read_line_lossy(&mut reader) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    stdin
        .write_all(format!("{}\n", protocol.handshake()).as_bytes())
        .and_then(|_| stdin.flush())
        .map_err(|e| format!("无法向引擎发送 {}：{e}", protocol.handshake()))?;
    let deadline = Instant::now() + timeout;
    let mut info = EngineInfo::default();
    let mut saw_uciok = false;
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout(deadline - now) {
            Ok(line) => {
                if let Some(name) = line.strip_prefix("id name ") {
                    info.name = name.trim().to_string();
                } else if let Some(author) = line.strip_prefix("id author ") {
                    info.author = author.trim().to_string();
                } else if let Some(option) = parse_option_line(&line) {
                    info.options.push(option);
                } else if line.trim() == protocol.handshake_ok() {
                    saw_uciok = true;
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = stdin.write_all(b"quit\n");
    let _ = stdin.flush();
    drop(stdin);
    let deadline = Instant::now() + Duration::from_millis(400);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
    if !saw_uciok {
        return Err(format!(
            "引擎在 {} 秒内没有返回 {}；请确认它是支持 {} 的中国象棋引擎",
            timeout.as_secs_f64(),
            protocol.handshake_ok(),
            protocol.label()
        ));
    }
    if info.name.is_empty() {
        info.name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名引擎".into());
    }
    Ok(info)
}
