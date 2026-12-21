//! 将品牌图标写入 Windows 可执行文件的资源节（资源管理器/快捷方式/任务栏使用）。
//! 窗口运行时的图标由 `src/gui/icon.rs` 从同一份 `assets/icon.png` 解码。

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn windres_works(tool: &Path) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// 找可用的 `windres`。优先显式 `WINDRES`，其次按目标架构前缀、PATH 和常见安装位置。
fn find_windres(manifest_dir: &Path, target_arch: &str) -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("WINDRES") {
        let explicit = PathBuf::from(explicit);
        if windres_works(&explicit) {
            return Some(explicit);
        }
        println!(
            "cargo:warning=WINDRES 指定的工具不可用：{}，继续自动查找",
            explicit.display()
        );
    }
    let arch_prefix = match target_arch {
        "x86_64" => Some("x86_64-w64-mingw32-windres"),
        "aarch64" => Some("aarch64-w64-mingw32-windres"),
        "x86" => Some("i686-w64-mingw32-windres"),
        _ => None,
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(name) = arch_prefix {
        candidates.push(PathBuf::from(name));
    }
    candidates.push(PathBuf::from("windres"));
    candidates.push(PathBuf::from("llvm-windres"));
    candidates.push(
        manifest_dir
            .join(".tools/msys-mingw/mingw64/bin")
            .join("windres.exe"),
    );
    for root in [
        env::var_os("ProgramFiles").map(PathBuf::from),
        env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    {
        candidates.push(root.join("Git/mingw64/bin/windres.exe"));
        candidates.push(root.join("Git/usr/bin/windres.exe"));
    }
    for root in [
        r"C:\msys64",
        r"C:\mingw64",
        r"C:\ProgramData\chocolatey\bin",
    ] {
        candidates.push(Path::new(root).join("mingw64/bin/windres.exe"));
        candidates.push(Path::new(root).join("windres.exe"));
    }
    candidates.into_iter().find(|tool| windres_works(tool))
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/enginepk.rc");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("缺少 CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("缺少 OUT_DIR"));
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let Some(windres) = find_windres(&manifest_dir, &target_arch) else {
        println!(
            "cargo:warning=未找到 windres，跳过 Windows 可执行文件图标嵌入（窗口/任务栏图标不受影响）"
        );
        return;
    };
    let resource = manifest_dir.join("assets/enginepk.rc");
    let output = out_dir.join("enginepk-windows-icon.o");
    let mut command = Command::new(&windres);
    command
        .arg("--input")
        .arg(&resource)
        .arg("--output")
        .arg(&output)
        .arg("--output-format=coff")
        .arg("--include-dir")
        .arg(manifest_dir.join("assets"));
    // 资源目标架构必须与可执行文件一致（MSVC 与 GNU 工具链均适用）。
    if let Some(target) = match target_arch.as_str() {
        "x86_64" => Some("pe-x86-64"),
        "aarch64" => Some("pe-aarch64"),
        "x86" => Some("pe-i386"),
        _ => None,
    } {
        command.arg("--target").arg(target);
    }
    match command.output() {
        Ok(result) if result.status.success() => {
            println!("cargo:rustc-link-arg-bins={}", output.display());
        }
        Ok(result) => {
            // 某些交叉编译工具链的 windres 不支持目标架构；不要因此阻断构建，
            // 运行时窗口/任务栏图标仍然可用，仅缺少 exe 文件资源图标。
            println!(
                "cargo:warning=windres 无法为 {target_arch} 编译图标资源，已跳过 exe 图标嵌入（{}）：{} {}",
                windres.display(),
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
        }
        Err(error) => println!(
            "cargo:warning=无法运行 windres（{}）：{error}，已跳过 exe 图标嵌入",
            windres.display()
        ),
    }
}
