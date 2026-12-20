//! 可选的“阻止设备睡眠”守卫。启用期间保持系统不因空闲而睡眠；
//! 关闭选项或退出窗口时恢复。不会阻止用户手动睡眠，也不强制关闭显示器。

#[cfg(not(target_os = "windows"))]
use std::process::Child;

#[derive(Default)]
pub struct SleepGuard {
    active: bool,
    #[cfg(not(target_os = "windows"))]
    child: Option<Child>,
}

impl SleepGuard {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn set(&mut self, enabled: bool) -> Result<(), String> {
        if enabled == self.active {
            return Ok(());
        }
        if enabled {
            #[cfg(target_os = "windows")]
            {
                windows_sleep(true)?;
                self.active = true;
            }
            #[cfg(not(target_os = "windows"))]
            {
                let child = spawn_inhibitor()?;
                self.child = Some(child);
                self.active = true;
            }
        } else {
            #[cfg(target_os = "windows")]
            {
                let _ = windows_sleep(false);
                self.active = false;
            }
            #[cfg(not(target_os = "windows"))]
            {
                if let Some(mut child) = self.child.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                self.active = false;
            }
        }
        Ok(())
    }
}

impl Drop for SleepGuard {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}

#[cfg(target_os = "windows")]
fn windows_sleep(enabled: bool) -> Result<(), String> {
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    let flags = if enabled {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: 无指针/缓冲区；只是设置当前线程的执行状态标志。
    let previous = unsafe { SetThreadExecutionState(flags) };
    if previous == 0 {
        Err(format!("阻止睡眠失败：{}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn spawn_inhibitor() -> Result<Child, String> {
    use std::process::{Command, Stdio};
    let pid = std::process::id().to_string();
    Command::new("caffeinate")
        .args(["-i", "-w", &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("阻止睡眠失败（caffeinate）：{error}"))
}

#[cfg(target_os = "linux")]
fn spawn_inhibitor() -> Result<Child, String> {
    use std::process::{Command, Stdio};
    Command::new("systemd-inhibit")
        .args([
            "--what=idle:sleep",
            "--who=EnginePK",
            "--why=EnginePK is running",
            "--mode=block",
            "sleep",
            "infinity",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("阻止睡眠失败（需要 systemd-inhibit / systemd-logind）：{error}"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn spawn_inhibitor() -> Result<Child, String> {
    Err("当前系统不支持自动阻止设备睡眠".into())
}
