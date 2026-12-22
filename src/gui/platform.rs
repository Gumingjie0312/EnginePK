//! 跨平台文件/文件夹选择：使用 rfd 的系统原生对话框（Windows、macOS、Linux portal）。

use rfd::FileDialog;
use std::path::PathBuf;

fn executable_filters() -> Vec<&'static str> {
    if cfg!(windows) {
        vec!["exe"]
    } else if cfg!(target_os = "macos") {
        vec!["app", "dylib", "bin"]
    } else {
        vec!["bin", "sh", "AppImage", "*"]
    }
}

pub fn pick_engine_executable() -> Option<PathBuf> {
    FileDialog::new()
        .set_title("选择 UCI 引擎可执行文件")
        .add_filter("可执行文件", &executable_filters())
        .add_filter("所有文件", &["*"])
        .pick_file()
}

pub fn pick_record_folder(current: &str) -> Option<PathBuf> {
    let mut dialog = FileDialog::new().set_title("选择棋谱输出文件夹");
    let current_path = PathBuf::from(current);
    if current_path.is_dir() {
        dialog = dialog.set_directory(&current_path);
    }
    dialog.pick_folder()
}

pub fn pick_record_file() -> Option<PathBuf> {
    FileDialog::new()
        .set_title("导入棋谱、局面或开局库文件")
        .add_filter(
            "棋谱 / 局面 / 开局库",
            &["pgn", "json", "fen", "txt", "xqb", "obk", "book"],
        )
        .add_filter("所有文件", &["*"])
        .pick_file()
}

pub fn pick_opening_book_file() -> Option<PathBuf> {
    FileDialog::new()
        .set_title("选择开局库文件")
        .add_filter(
            "开局库 (XQB / OBK / TXT)",
            &["xqb", "obk", "txt", "fen", "book"],
        )
        .add_filter("所有文件", &["*"])
        .pick_file()
}

pub fn pick_record_files() -> Option<Vec<PathBuf>> {
    FileDialog::new()
        .set_title("批量导入棋谱、局面或开局库文件（可多选）")
        .add_filter(
            "棋谱 / 局面 / 开局库",
            &["pgn", "json", "fen", "txt", "xqb", "obk", "book"],
        )
        .add_filter("所有文件", &["*"])
        .pick_files()
}

/// 用系统默认浏览器打开一个 http(s) 链接（检查更新的发布页/下载链接）。
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("不是有效的 http(s) 链接：{url}"));
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("无法启动默认浏览器：{error}"))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("无法启动默认浏览器：{error}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("无法启动默认浏览器：{error}"))
    }
}
