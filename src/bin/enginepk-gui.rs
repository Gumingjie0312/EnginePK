//! 机斗原生窗口。只负责界面与调用同目录 `enginepk` / `enginepk.exe run --events jsonl`。
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    enginepk::gui::run_gui()
}
