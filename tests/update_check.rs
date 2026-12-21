//! 版本显示与检查更新：版本解析/比较、GitHub Release JSON 解析、平台资产挑选、
//! 本地 HTTP 服务模拟的 200/404 响应，以及真实 GitHub Releases 的联网测试（默认忽略）。

use enginepk::update::{
    check_for_update, check_from_url, evaluate_release, is_newer, parse_release_response,
    parse_version, pick_download_asset, platform_asset_needle, ReleaseAsset, ReleaseInfo,
    CURRENT_VERSION, LATEST_RELEASE_API_URL, REPO_URL,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn sample_release(tag: &str) -> ReleaseInfo {
    ReleaseInfo {
        tag_name: tag.into(),
        name: format!("EnginePK {tag}"),
        html_url: format!("https://github.com/Gumingjie0312/EnginePK/releases/tag/{tag}"),
        body: "### 更新内容\n- 版本显示\n- 检查更新".into(),
        published_at: "2026-12-21T04:00:00Z".into(),
        prerelease: false,
        draft: false,
        // 六个平台的资产都放进来：测试在 Windows / Linux / macOS 的 CI 上都能找到当前平台的包。
        assets: [
            "windows-x64.zip",
            "windows-arm64.zip",
            "linux-x64.tar.gz",
            "linux-arm64.tar.gz",
            "macos-arm64.tar.gz",
            "macos-x64.tar.gz",
        ]
        .iter()
        .map(|suffix| ReleaseAsset {
            name: format!("enginepk-{tag}-{suffix}"),
            browser_download_url: format!(
                "https://github.com/Gumingjie0312/EnginePK/releases/download/{tag}/enginepk-{tag}-{suffix}"
            ),
            size: 4_000_000,
        })
        .collect(),
    }
}

#[test]
fn version_parsing_handles_semver_tags_and_legacy_beta() {
    assert_eq!(
        parse_version("v0.3.0"),
        Some(enginepk::update::ParsedVersion {
            major: 0,
            minor: 3,
            patch: 0,
            stable: true
        })
    );
    assert_eq!(parse_version("0.3").unwrap().minor, 3);
    assert!(parse_version("v0.3.0-rc.1").unwrap().stable == false);
    assert!(parse_version("0.2.0-beta").unwrap().stable == false);
    // 早期 tag 形如 v0.1beta（不是严格 SemVer）。
    let legacy = parse_version("v0.1beta").unwrap();
    assert_eq!((legacy.major, legacy.minor, legacy.patch), (0, 1, 0));
    assert!(!legacy.stable);
    assert_eq!(parse_version("v0.2.0+build.5").unwrap().stable, true);
    assert!(parse_version("").is_none());
    assert!(parse_version("v").is_none());
    assert!(parse_version("abc").is_none());
}

#[test]
fn version_comparison_orders_releases_and_prereleases() {
    assert!(is_newer("v0.3.0", "0.2.0"));
    assert!(is_newer("0.2.1", "0.2.0"));
    assert!(is_newer("v1.0.0", "0.99.99"));
    assert!(!is_newer("v0.2.0", "0.2.0"));
    assert!(!is_newer("v0.1beta", "0.2.0"), "旧 beta 版本不算更新");
    assert!(is_newer("v0.2.0", "0.2.0-beta"), "正式版比同号预发布新");
    assert!(!is_newer("v0.3.0-rc.1", "0.3.0"), "预发布不比正式版新");
    assert!(is_newer("v0.3.0", "0.3.0-rc.1"));
    // 预发布之间不细比：同号（同为预发布）视为相同，不会误报更新。
    assert!(!is_newer("v0.3.0-beta.1", "v0.3.0-beta.2"));
    assert!(!is_newer("v0.2.0", "v0.2.0"));
}

#[test]
fn evaluate_release_reports_available_update_and_platform_asset() {
    let release = sample_release("v0.3.0");
    let info = evaluate_release(&release, "0.2.0");
    assert_eq!(info.current_version, "0.2.0");
    assert_eq!(info.latest_tag, "v0.3.0");
    assert_eq!(info.latest_version, "0.3.0");
    assert!(info.update_available);
    assert_eq!(info.release_url, release.html_url);
    assert_eq!(info.notes, release.body);
    assert_eq!(info.release_name, "EnginePK v0.3.0");
    assert!(!info.prerelease);
    let needle = platform_asset_needle().expect("当前测试平台应有对应的发布包命名");
    let asset = pick_download_asset(&release.assets).expect("应挑选到当前平台资产");
    assert!(asset.name.to_ascii_lowercase().contains(&needle));
    assert_eq!(
        info.download_url.as_deref(),
        Some(asset.browser_download_url.as_str())
    );

    let up_to_date = evaluate_release(&release, "0.3.0");
    assert!(!up_to_date.update_available);
    assert_eq!(up_to_date.latest_tag, "v0.3.0");
    // 比最新版本还新（开发构建）也算“无更新”。
    assert!(!evaluate_release(&release, "0.4.0").update_available);
    // 旧 beta 发布对 0.3.0 不算更新。
    assert!(!evaluate_release(&sample_release("v0.1beta"), "0.3.0").update_available);
}

#[test]
fn release_without_matching_asset_or_metadata_degrades_gracefully() {
    let mut release = sample_release("v0.3.0");
    release.assets.clear();
    release.html_url.clear();
    release.name.clear();
    let info = evaluate_release(&release, "0.2.0");
    assert!(info.update_available);
    assert!(info.download_url.is_none());
    assert_eq!(info.release_url, enginepk::update::RELEASES_URL);
    assert_eq!(info.release_name, "v0.3.0");

    // 未知平台不会 panic，也不会错配其他平台的包。
    assert_eq!(
        platform_asset_needle().is_some(),
        cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        ))
    );
}

#[test]
fn parse_release_response_validates_github_json() {
    let json = r#"{
        "tag_name": "v0.3.0",
        "name": "EnginePK v0.3.0",
        "html_url": "https://github.com/Gumingjie0312/EnginePK/releases/tag/v0.3.0",
        "body": "notes",
        "published_at": "2026-12-21T04:00:00Z",
        "prerelease": false,
        "draft": false,
        "assets": [
            {"name": "enginepk-0.3.0-windows-x64.zip", "browser_download_url": "https://example.invalid/dl/win.zip", "size": 123},
            {"name": "enginepk-0.3.0-windows-arm64.zip", "browser_download_url": "https://example.invalid/dl/win-arm.zip", "size": 123},
            {"name": "enginepk-0.3.0-linux-x64.tar.gz", "browser_download_url": "https://example.invalid/dl/linux.tgz", "size": 456},
            {"name": "enginepk-0.3.0-linux-arm64.tar.gz", "browser_download_url": "https://example.invalid/dl/linux-arm.tgz", "size": 456},
            {"name": "enginepk-0.3.0-macos-arm64.tar.gz", "browser_download_url": "https://example.invalid/dl/mac-arm.tgz", "size": 789},
            {"name": "enginepk-0.3.0-macos-x64.tar.gz", "browser_download_url": "https://example.invalid/dl/mac-x64.tgz", "size": 789}
        ],
        "extra_field_from_github": {"ignored": true}
    }"#;
    let info = parse_release_response(json, "0.2.0").unwrap();
    assert_eq!(info.latest_tag, "v0.3.0");
    assert!(info.update_available);
    assert_eq!(info.notes, "notes");
    assert_eq!(info.assets.len(), 6);
    assert!(info.download_url.is_some());

    // 草稿 / 缺 tag / 非法 JSON 都给出可读错误而不是 panic。
    assert!(
        parse_release_response(r#"{"tag_name":"v0.3.0","draft":true}"#, "0.2.0")
            .unwrap_err()
            .contains("草稿")
    );
    assert!(parse_release_response(r#"{"draft":false}"#, "0.2.0")
        .unwrap_err()
        .contains("tag_name"));
    assert!(parse_release_response("not json", "0.2.0")
        .unwrap_err()
        .contains("Release JSON"));
    assert!(parse_release_response("", "0.2.0").is_err());
}

/// 起一个只回应一次的本地 HTTP 服务，用来验证 `check_from_url` 的请求与状态码处理。
fn serve_once(response: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{addr}/repos/Gumingjie0312/EnginePK/releases/latest")
}

#[test]
fn check_from_url_handles_http_200_and_404_and_bad_json() {
    let body = r#"{"tag_name":"v9.9.9","name":"EnginePK v9.9.9","html_url":"https://github.com/Gumingjie0312/EnginePK/releases/tag/v9.9.9","body":"future notes","published_at":"2026-12-21T00:00:00Z","prerelease":false,"draft":false,"assets":[{"name":"enginepk-9.9.9-windows-x64.zip","browser_download_url":"https://example.invalid/win.zip","size":1},{"name":"enginepk-9.9.9-linux-x64.tar.gz","browser_download_url":"https://example.invalid/linux.tgz","size":1},{"name":"enginepk-9.9.9-macos-arm64.tar.gz","browser_download_url":"https://example.invalid/mac-arm.tgz","size":1},{"name":"enginepk-9.9.9-macos-x64.tar.gz","browser_download_url":"https://example.invalid/mac-x64.tgz","size":1}]}"#;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let url = serve_once(Box::leak(response.into_boxed_str()));
    let info = check_from_url(&url, "0.2.0").unwrap();
    assert_eq!(info.latest_tag, "v9.9.9");
    assert!(info.update_available);
    assert_eq!(info.notes, "future notes");
    assert!(info.download_url.is_some());

    let not_found = "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
    let url = serve_once(not_found);
    let error = check_from_url(&url, "0.2.0").unwrap_err();
    assert!(error.contains("还没有已发布"), "404 -> {error}");

    let bad = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot json!";
    let url = serve_once(bad);
    assert!(check_from_url(&url, "0.2.0")
        .unwrap_err()
        .contains("Release JSON"));
}

#[test]
fn constants_point_at_the_enginepk_repository() {
    assert_eq!(CURRENT_VERSION, env!("CARGO_PKG_VERSION"));
    assert_eq!(REPO_URL, "https://github.com/Gumingjie0312/EnginePK");
    assert!(LATEST_RELEASE_API_URL
        .starts_with("https://api.github.com/repos/Gumingjie0312/EnginePK/releases"));
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.1.0");
}

/// 真实联网：拉取 GitHub Releases 最新正式版并与当前版本比较。
/// 默认忽略（CI/离线环境不依赖网络）；`cargo test --test update_check -- --ignored --nocapture` 单独运行。
#[test]
#[ignore = "requires access to api.github.com"]
fn online_github_release_check_works() {
    let info = check_for_update().expect("应能访问 api.github.com 并解析最新 Release");
    println!(
        "current={} latest={} available={} url={:?}",
        info.current_version, info.latest_tag, info.update_available, info.release_url
    );
    assert!(!info.latest_tag.is_empty());
    assert!(info
        .release_url
        .starts_with("https://github.com/Gumingjie0312/EnginePK/releases"));
    // 最新正式版不应比当前版本“更旧后又被判定为可更新”。
    if info.update_available {
        assert_ne!(
            info.latest_tag.trim_start_matches('v'),
            info.current_version
        );
    }
}
