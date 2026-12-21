//! 版本信息与检查更新：读取 GitHub Releases（<https://github.com/Gumingjie0312/EnginePK>），
//! 与当前编译版本比较。只做查询，不会自动下载或安装任何东西。
//!
//! 纯函数（版本解析/比较、Release 解析、平台资产挑选）与网络访问分开，方便测试：
//! - [`parse_version`] / [`is_newer`]：`v0.3.0`、`0.1beta` 之类的 tag 都能比较；
//! - [`evaluate_release`]：把 GitHub Releases API 的 JSON 转成 [`UpdateInfo`]；
//! - [`check_for_update`]：请求 `/releases/latest`（可用 `ENGINEPK_UPDATE_API` 覆盖 URL，便于自建代理/测试）。

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// GitHub 仓库所有者（用于拼 API / 页面地址）。
pub const REPO_OWNER: &str = "Gumingjie0312";
/// GitHub 仓库名。
pub const REPO_NAME: &str = "EnginePK";
/// 仓库页面。
pub const REPO_URL: &str = "https://github.com/Gumingjie0312/EnginePK";
/// Releases 页面。
pub const RELEASES_URL: &str = "https://github.com/Gumingjie0312/EnginePK/releases";
/// 仓库全部 Releases 的 API（最新正式版用 `/latest`）。
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/Gumingjie0312/EnginePK/releases?per_page=20";
/// “最新正式发布”的 API。
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/Gumingjie0312/EnginePK/releases/latest";
/// 当前编译进来的 EnginePK 版本（即 Cargo 包版本）。
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// GitHub Releases API 返回的 release 子集（其余字段忽略）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    #[serde(default)]
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// 一次“检查更新”的结果：当前版本 / 最新版本 / 是否有更新 / 下载地址等。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    /// 当前运行版本（无前导 v，例如 `0.3.0`）。
    pub current_version: String,
    /// GitHub 最新 Release 的 tag（例如 `v0.3.0`）。
    pub latest_tag: String,
    /// 最新版本号（去掉前导 v）。
    pub latest_version: String,
    /// Release 标题（为空时回退为 tag）。
    pub release_name: String,
    /// Release 的 GitHub 页面地址。
    pub release_url: String,
    /// Release 正文（Markdown 原文）。
    pub notes: String,
    pub published_at: String,
    pub prerelease: bool,
    /// 最新版本是否比当前版本新。
    pub update_available: bool,
    /// 与当前平台/架构匹配的发布资产下载地址（找不到则为 `None`）。
    pub download_url: Option<String>,
    /// Release 附带的全部资产。
    pub assets: Vec<ReleaseAsset>,
}

/// 解析后的版本号。`stable == true` 表示正式版；预发布（带 `-beta`、`0.1beta` 之类后缀）排在同号正式版之前。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParsedVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub stable: bool,
}

/// 解析版本或 tag。支持 `v0.3.0`、`0.3`、`0.3.0-rc.1`、`v0.1beta` 等形式；
/// 无法解析时返回 `None`。
pub fn parse_version(text: &str) -> Option<ParsedVersion> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    if text.is_empty() {
        return None;
    }
    // 去掉 build metadata（+...）与预发布后缀（-...）后再取数字段。
    let main = text.split(['+', '-']).next().unwrap_or(text);
    let mut nums = [0u64; 3];
    let mut found = 0usize;
    let mut has_alpha_suffix = false;
    for (i, part) in main.split('.').take(3).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            break;
        }
        let value = digits.parse::<u64>().ok()?;
        nums[i] = value;
        found += 1;
        if digits.len() < part.len() {
            has_alpha_suffix = true;
        }
    }
    if found == 0 {
        return None;
    }
    let prerelease = has_alpha_suffix || text.contains('-');
    Some(ParsedVersion {
        major: nums[0],
        minor: nums[1],
        patch: nums[2],
        stable: !prerelease,
    })
}

/// `latest` 是否比 `current` 新。两个都解析成功时按版本号比较；
/// 否则退化为“去掉前导 v 后字符串不相等”。
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => {
            latest.trim().trim_start_matches(['v', 'V'])
                != current.trim().trim_start_matches(['v', 'V'])
        }
    }
}

/// 当前平台对应的资产名关键字（如 `-windows-x64.`）。不支持的平台返回 `None`。
pub fn platform_asset_needle() -> Option<String> {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return None;
    };
    Some(format!("-{os}-{arch}."))
}

/// 从 Release 资产中挑选当前平台可用的下载包。
pub fn pick_download_asset(assets: &[ReleaseAsset]) -> Option<&ReleaseAsset> {
    let needle = platform_asset_needle()?;
    assets.iter().find(|asset| {
        !asset.browser_download_url.trim().is_empty()
            && asset.name.to_ascii_lowercase().contains(&needle)
    })
}

/// 把 GitHub Release 对象转成界面/CLI 使用的 [`UpdateInfo`]。
/// `current` 传入当前版本（测试时可注入任意值）。
pub fn evaluate_release(release: &ReleaseInfo, current: &str) -> UpdateInfo {
    let latest_tag = release.tag_name.trim().to_string();
    let latest_version = latest_tag.trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer(&latest_tag, current);
    let download_url = pick_download_asset(&release.assets).map(|a| a.browser_download_url.clone());
    UpdateInfo {
        current_version: current.trim().trim_start_matches(['v', 'V']).to_string(),
        latest_version,
        latest_tag: if latest_tag.is_empty() {
            release.name.trim().to_string()
        } else {
            latest_tag.clone()
        },
        release_name: if release.name.trim().is_empty() {
            latest_tag
        } else {
            release.name.trim().to_string()
        },
        release_url: if release.html_url.trim().is_empty() {
            RELEASES_URL.to_string()
        } else {
            release.html_url.trim().to_string()
        },
        notes: release.body.clone(),
        published_at: release.published_at.clone(),
        prerelease: release.prerelease,
        update_available,
        download_url,
        assets: release.assets.clone(),
    }
}

/// 解析 GitHub “latest release” 接口返回的 JSON 并比较版本。
pub fn parse_release_response(body: &str, current: &str) -> Result<UpdateInfo, String> {
    let release: ReleaseInfo = serde_json::from_str(body)
        .map_err(|error| format!("GitHub 返回的不是有效的 Release JSON：{error}"))?;
    if release.draft {
        return Err("GitHub 最新 Release 仍是草稿状态".into());
    }
    if release.tag_name.trim().is_empty() {
        return Err("GitHub Release 缺少 tag_name".into());
    }
    Ok(evaluate_release(&release, current))
}

fn endpoint() -> String {
    if let Ok(value) = std::env::var("ENGINEPK_UPDATE_API") {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return value;
        }
    }
    // 可选：编译期注入端点（自动化验证界面“发现新版本”分支时使用；正常发布构建不设置）。
    if let Some(value) = option_env!("ENGINEPK_UPDATE_API") {
        let value = value.trim();
        if !value.is_empty() {
            return value.to_string();
        }
    }
    LATEST_RELEASE_API_URL.to_string()
}

fn http_error_message(code: u16) -> String {
    match code {
        404 => "GitHub 仓库还没有已发布的正式版本（Release）".to_string(),
        403 => "GitHub API 访问被拒绝，可能触发了未认证请求的速率限制，请稍后再试".to_string(),
        429 => "GitHub API 请求过于频繁，请稍后再试".to_string(),
        other => format!("GitHub API 返回 HTTP {other}"),
    }
}

/// 请求 GitHub Releases 的最新正式版并返回检查结果。
/// 网络错误、非 2xx 状态、非法 JSON 都会变成带中文说明的 `Err`，不会 panic。
pub fn check_for_update() -> Result<UpdateInfo, String> {
    check_from_url(&endpoint(), CURRENT_VERSION)
}

/// 与 [`check_for_update`] 相同，但显式指定 API URL 与当前版本（供测试与自建代理使用）。
pub fn check_from_url(url: &str, current: &str) -> Result<UpdateInfo, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(12))
        .timeout_write(Duration::from_secs(6))
        .user_agent(concat!("EnginePK/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = match agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _response)) => return Err(http_error_message(code)),
        Err(error) => return Err(format!("无法连接 GitHub：{error}")),
    };
    let body = response
        .into_string()
        .map_err(|error| format!("读取 GitHub 响应失败：{error}"))?;
    parse_release_response(&body, current)
}
