//! `enginepk-gui`：原生 egui/OpenGL 轻量窗口，支持 Windows / Linux / macOS。
//! 窗口不直接跑引擎，而是启动同目录 `enginepk` 子进程并读取 JSONL 事件。

mod app;
mod icon;
mod platform;
mod sleep;
mod theme;

pub use app::run_gui;
