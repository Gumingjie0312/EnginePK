//! 真实 UCI 引擎子进程。每条 stdout 行作为 Packet 进入统一消息总线；
//! 读取在独立线程中完成，因此主对局循环可以同时处理双方思考流和计时。

use super::parser::{parse_bestmove, BestMove};
use crate::variant::Color;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub enum PacketKind {
    Line(String),
    BestMove(BestMove),
    Stderr(String),
    Closed,
}

#[derive(Clone, Debug)]
pub struct EnginePacket {
    pub side: Color,
    pub serial: u64,
    pub kind: PacketKind,
}

/// 读取一行（按字节，容忍非 UTF-8 的杂项输出），去掉行尾 CR/LF。
pub(crate) fn read_line_lossy<R: BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let count = reader.read_until(b'\n', &mut buf)?;
    if count == 0 {
        return Ok(None);
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

pub fn spawn_engine_command(path: &Path, args: &[String]) -> Command {
    let mut command = Command::new(path);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub struct UciEngine {
    pub side: Color,
    pub serial: u64,
    pub name: String,
    child: Child,
    stdin: ChildStdin,
}

impl UciEngine {
    pub fn spawn(
        side: Color,
        serial: u64,
        path: &Path,
        args: &[String],
        tx: Sender<EnginePacket>,
    ) -> Result<Self, String> {
        let mut child = spawn_engine_command(path, args)
            .spawn()
            .map_err(|e| format!("无法启动引擎 {}：{e}", path.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "无法取得引擎 stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "无法取得引擎 stdout".to_string())?;
        if let Some(stderr) = child.stderr.take() {
            let tx_err = tx.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                loop {
                    match read_line_lossy(&mut reader) {
                        Ok(Some(line)) => {
                            if tx_err
                                .send(EnginePacket {
                                    side,
                                    serial,
                                    kind: PacketKind::Stderr(line),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
            });
        }
        let tx_out = tx;
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_line_lossy(&mut reader) {
                    Ok(Some(line)) => {
                        let kind = match parse_bestmove(&line) {
                            Some(best) => PacketKind::BestMove(best),
                            None => PacketKind::Line(line),
                        };
                        if tx_out.send(EnginePacket { side, serial, kind }).is_err() {
                            break;
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            let _ = tx_out.send(EnginePacket {
                side,
                serial,
                kind: PacketKind::Closed,
            });
        });
        Ok(Self {
            side,
            serial,
            name: String::new(),
            child,
            stdin,
        })
    }

    pub fn send(&mut self, line: &str) -> Result<(), String> {
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("向引擎 {} 写入 '{line}' 失败：{e}", self.name))
    }

    /// 进程若已退出，返回可读的退出状态文本（用于崩溃诊断）。
    pub fn exit_status_text(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            _ => None,
        }
    }

    /// 尝试优雅退出；引擎卡死时在超时后强制结束，不让 UI/CLI 挂住。
    pub fn shutdown(&mut self) {
        let _ = self.stdin.write_all(b"quit\n");
        let _ = self.stdin.flush();
        let deadline = Instant::now() + Duration::from_millis(450);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for UciEngine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
