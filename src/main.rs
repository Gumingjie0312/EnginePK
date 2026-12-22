//! `enginepk`（机斗）命令行：运行对战、探测引擎、管理配置；也提供内置模拟引擎子命令。

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use enginepk::config::{AppConfig, EngineConfig, RecordDirs};
use enginepk::engine::{probe_engine_with_protocol, EngineInfo, Protocol};
use enginepk::events::{GameResult, MatchEvent};
use enginepk::match_runner::{run_match_with_resume, Control, ResumeState};
use enginepk::variant::xiangqi::Xiangqi;
use enginepk::variant::{Color, RecordFormat, RuleSet};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(
    name = "enginepk",
    version,
    about = "EnginePK（机斗）· 中国象棋引擎对战命令行",
    long_about = "EnginePK（机斗）是一个跨平台、轻量的中国象棋引擎对战器：读取 JSON 配置，按总盘数调度 ≥2 个用户自备的 UCI 引擎；\n支持线程/Hash/引擎自带选项、局时/加秒/步时、原生后台思考、\n七套简化棋规（中规/亚规/天天象棋/世规/程序竞赛/只禁长将/不判循环）与双引擎思考流；\n思考摘要显示 NPS 与中文推测步；每局可同时导出 PGN、中文 TXT 与 JSON，\n并按红胜/黑胜/和棋分别保存到用户指定的文件夹（和棋默认也归档）。"
)]
struct Cli {
    /// 配置文件；省略时优先使用当前目录 config.json，其次使用程序目录 config.json
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 按配置运行对战（stdout 支持人类可读或 JSONL 事件）
    Run(RunArgs),
    /// 启动 UCI 引擎并探测 id / 全部自带选项
    Probe(ProbeArgs),
    /// 列出配置中的引擎、勾选状态与参数
    Engines,
    /// 校验配置并打印完整配对顺序
    Validate,
    /// 新建示例/空白配置
    Init(InitArgs),
    /// 检查 GitHub Releases 是否有新版本（只查询，不自动下载）
    CheckUpdate(CheckUpdateArgs),
    /// 测试用 UCI 模拟器（用于界面演示、端到端测试；不是棋力引擎，不在配置中预置）
    MockUci(enginepk::engine::mock::MockArgs),
}

#[derive(Args, Debug, Clone)]
struct CheckUpdateArgs {
    /// 输出 JSON（供脚本读取）
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum EventsFormat {
    Human,
    Jsonl,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum RuleArg {
    Chinese,
    Asian,
    TianTian,
    World,
    Computer,
    AllowChase,
    NoJudgement,
}

impl From<RuleArg> for RuleSet {
    fn from(value: RuleArg) -> Self {
        match value {
            RuleArg::Chinese => RuleSet::Chinese,
            RuleArg::Asian => RuleSet::Asian,
            RuleArg::TianTian => RuleSet::TianTian,
            RuleArg::World => RuleSet::World,
            RuleArg::Computer => RuleSet::Computer,
            RuleArg::AllowChase => RuleSet::AllowChase,
            RuleArg::NoJudgement => RuleSet::NoJudgement,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
enum RecordFormatArg {
    Pgn,
    Txt,
    Json,
}

impl From<RecordFormatArg> for RecordFormat {
    fn from(value: RecordFormatArg) -> Self {
        match value {
            RecordFormatArg::Pgn => RecordFormat::Pgn,
            RecordFormatArg::Txt => RecordFormat::Txt,
            RecordFormatArg::Json => RecordFormat::Json,
        }
    }
}

#[derive(Args, Debug, Clone)]
struct RunArgs {
    /// 事件格式：human 为中文终端日志；jsonl 每行一个事件（窗口使用）
    #[arg(long, value_enum, default_value_t = EventsFormat::Human)]
    events: EventsFormat,
    /// 覆盖总盘数
    #[arg(long)]
    games: Option<u32>,
    /// 启用联赛轮转编排：每对引擎相遇 legs 次，自动计算总场次
    #[arg(long)]
    league: bool,
    /// 联赛名称（覆盖配置）
    #[arg(long, value_name = "NAME")]
    league_name: Option<String>,
    /// 每对引擎交手次数 / 循环次数（1..=4）
    #[arg(long, value_name = "N")]
    league_legs: Option<u32>,
    /// 同时进行的对局数（1..=8；按完整批次并行，战绩仍按赛程顺序累计）
    #[arg(long, value_name = "N")]
    parallel_games: Option<u32>,
    /// 覆盖循环棋规
    #[arg(long, value_enum)]
    rule: Option<RuleArg>,
    /// 覆盖局时（秒/方）
    #[arg(long)]
    game_time: Option<u64>,
    /// 覆盖每步加秒
    #[arg(long)]
    increment: Option<u64>,
    /// 覆盖步时上限（秒，0=不限）
    #[arg(long)]
    move_time: Option<u64>,
    /// 强制开启后台思考（关闭请改配置或窗口开关）
    #[arg(long)]
    ponder: bool,
    /// 覆盖参与循环的引擎 ID，按传入顺序配对，例如 a,b,c
    #[arg(long, value_delimiter = ',', value_name = "ID,ID,...")]
    engines: Option<Vec<String>>,
    /// 覆盖棋谱输出目录（相对路径按当前目录解析）
    #[arg(long, value_name = "DIR")]
    record_dir: Option<PathBuf>,
    /// 覆盖起始局面（六字段中国象棋 FEN；用于残局/将死测试）
    #[arg(long, value_name = "FEN")]
    fen: Option<String>,
    /// 覆盖安全步数上限
    #[arg(long)]
    max_plies: Option<u32>,
    /// 覆盖棋谱格式（逗号分隔：pgn,txt,json）
    #[arg(long, value_enum, value_delimiter = ',', value_name = "FORMATS")]
    record_formats: Option<Vec<RecordFormatArg>>,
    /// 不保存和棋棋谱（只计统计）；默认和棋也按格式归档
    #[arg(long)]
    no_draw_records: bool,
    /// 关闭按结果分子目录，所有棋谱直接写入输出文件夹
    #[arg(long)]
    flat_records: bool,
    /// 不记录引擎原始通信日志，也不生成崩溃诊断文件（覆盖配置中的 engine_logs）
    #[arg(long)]
    no_engine_logs: bool,
    /// 若犯规则强行变招：循环违例（长将/长捉等）时拒绝该着并要求犯例方另选合法着法（覆盖配置）
    #[arg(long)]
    force_change_move: bool,
    /// 续赛：读取上次保存的续赛状态 JSON，跳过已完成的盘次并接着下完剩余对局
    /// （窗口从任务存档生成该文件；一般无需手动填写）
    #[arg(long, value_name = "FILE")]
    resume: Option<PathBuf>,
    /// 开局模式：off / book / random（覆盖配置）
    #[arg(long, value_enum)]
    opening_mode: Option<OpeningModeArg>,
    /// 开局库文件（文本 FEN/moves，或 XQB / OBK 数据库；隐含 --opening-mode book）
    #[arg(long, value_name = "FILE")]
    opening_book: Option<PathBuf>,
    /// 随机开局半回合数（1..=40；隐含 --opening-mode random）
    #[arg(long)]
    random_plies: Option<u8>,
    /// 随机开局/开局库抽取种子
    #[arg(long)]
    opening_seed: Option<u64>,
    /// 启用 SPRT 提前停止（仅恰好两个引擎）
    #[arg(long)]
    sprt: bool,
    /// SPRT 原假设 Elo（默认沿用配置，通常 0）
    #[arg(long)]
    sprt_elo0: Option<f64>,
    /// SPRT 备择假设 Elo（默认沿用配置，通常 10）
    #[arg(long)]
    sprt_elo1: Option<f64>,
    /// SPRT 第一类错误概率 alpha
    #[arg(long)]
    sprt_alpha: Option<f64>,
    /// SPRT 第二类错误概率 beta
    #[arg(long)]
    sprt_beta: Option<f64>,
    /// Elo 置信水平（0.5..=0.999）
    #[arg(long)]
    confidence: Option<f64>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum OpeningModeArg {
    Off,
    Book,
    Random,
}

impl From<OpeningModeArg> for enginepk::opening::OpeningMode {
    fn from(value: OpeningModeArg) -> Self {
        match value {
            OpeningModeArg::Off => Self::Off,
            OpeningModeArg::Book => Self::Book,
            OpeningModeArg::Random => Self::Random,
        }
    }
}

#[derive(Args, Debug, Clone)]
struct ProbeArgs {
    /// 引擎可执行文件路径
    #[arg(long, value_name = "EXE")]
    path: PathBuf,
    /// 传给引擎的启动参数，可重复
    #[arg(long = "arg", value_name = "ARG", allow_hyphen_values = true)]
    args: Vec<String>,
    /// 等待 uciok 的秒数
    #[arg(long, default_value_t = 15)]
    timeout_sec: u64,
    /// 输出 JSON（窗口读取此格式）
    #[arg(long)]
    json: bool,
    /// 引擎协议：uci 或 ucci
    #[arg(long, default_value = "uci")]
    protocol: String,
}

#[derive(Args, Debug, Clone)]
struct InitArgs {
    /// 输出配置文件（默认 ./config.json）
    #[arg(long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// 已存在时覆盖
    #[arg(long)]
    force: bool,
    /// 要登记的用户自备 UCI 引擎可执行文件，可重复；省略时生成空引擎列表的配置
    #[arg(long = "engine", value_name = "EXE")]
    engines: Vec<PathBuf>,
}

fn main() {
    if let Err(error) = real_main() {
        eprintln!("错误：{error:#}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<()> {
    let cli = Cli::parse();
    match &cli.command {
        Command::MockUci(args) => {
            enginepk::engine::mock::run_mock_engine(args.clone());
            Ok(())
        }
        Command::Probe(args) => run_probe(args.clone()),
        Command::Run(args) => run_command(&cli, args.clone()),
        Command::Engines => list_engines(&cli),
        Command::Validate => validate_command(&cli),
        Command::Init(args) => init_command(args.clone()),
        Command::CheckUpdate(args) => check_update_command(args.clone()),
    }
}

/// `enginepk check-update`：查询 GitHub Releases 的最新正式版并与当前版本比较。
fn check_update_command(args: CheckUpdateArgs) -> Result<()> {
    match enginepk::update::check_for_update() {
        Ok(info) => {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&info)?);
            } else {
                println!("EnginePK 当前版本：v{}", info.current_version);
                println!("GitHub 仓库：{}", enginepk::update::REPO_URL);
                println!("最新 Release：{}（{}）", info.latest_tag, info.release_name);
                if !info.published_at.is_empty() {
                    println!("发布时间：{}", info.published_at);
                }
                if info.update_available {
                    println!(
                        "发现新版本：v{}（当前 v{}）",
                        info.latest_version, info.current_version
                    );
                    println!("发布页面：{}", info.release_url);
                    match &info.download_url {
                        Some(url) => println!("当前平台下载：{url}"),
                        None => {
                            println!("没有找到匹配当前平台的下载包，请打开 Release 页面手动选择。")
                        }
                    }
                } else {
                    println!("已是最新版本。");
                }
            }
            Ok(())
        }
        Err(error) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "error": error,
                        "current_version": enginepk::update::CURRENT_VERSION,
                        "repository": enginepk::update::REPO_URL,
                    })
                );
            }
            Err(anyhow!("检查更新失败：{error}"))
        }
    }
}

fn default_config_path(cli: &Cli) -> PathBuf {
    if let Some(path) = &cli.config {
        return path.clone();
    }
    // Linux deb/rpm 安装后的启动器会把配置目录固定到用户目录（~/.config/enginepk）。
    if let Some(dir) = std::env::var_os("ENGINEPK_CONFIG_DIR") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            return dir.join("config.json");
        }
    }
    let cwd_config = PathBuf::from("config.json");
    if cwd_config.is_file() {
        return cwd_config;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside_exe = dir.join("config.json");
            if beside_exe.is_file() {
                return beside_exe;
            }
        }
    }
    cwd_config
}

fn load_config(cli: &Cli) -> Result<(AppConfig, PathBuf, PathBuf)> {
    let path = default_config_path(cli);
    if !path.is_file() {
        bail!(
            "找不到配置文件 {}。请先运行 `enginepk init`，或在窗口中添加引擎并保存。",
            path.display()
        );
    }
    let (config, base_dir) = AppConfig::load(&path).map_err(|e| anyhow!(e))?;
    Ok((config, base_dir, path))
}

fn run_probe(args: ProbeArgs) -> Result<()> {
    let protocol = Protocol::parse(&args.protocol);
    let info = probe_engine_with_protocol(
        &args.path,
        &args.args,
        Duration::from_secs(args.timeout_sec),
        protocol,
    )
    .map_err(|e| anyhow!(e))?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&info)?);
    } else {
        print_engine_info(&info);
    }
    Ok(())
}

fn print_engine_info(info: &EngineInfo) {
    println!("引擎：{}", info.name);
    if !info.author.is_empty() {
        println!("作者：{}", info.author);
    }
    println!("引擎选项（{} 个）：", info.options.len());
    for option in &info.options {
        let mut details = Vec::new();
        if !option.default_value.is_empty() {
            details.push(format!("默认={}", option.default_value));
        }
        if let Some(min) = option.min {
            details.push(format!("最小={min}"));
        }
        if let Some(max) = option.max {
            details.push(format!("最大={max}"));
        }
        if !option.vars.is_empty() {
            details.push(format!("可选=[{}]", option.vars.join(", ")));
        }
        println!(
            "  {:<22} {:<6} {}",
            option.name,
            option.kind.label_zh(),
            details.join("  ")
        );
    }
}

fn list_engines(cli: &Cli) -> Result<()> {
    let (config, base_dir, path) = load_config(cli)?;
    println!("配置：{}", path.display());
    println!(
        "棋种：{}　棋规：{}",
        config.variant,
        config.game.rule.label_zh()
    );
    println!(
        "总盘数：{}　局时：{} 秒　加秒：{} 秒　步时：{}　后台思考：{}　棋谱格式：{}　保存和棋：{}　结果分目录：是",
        config.game.total_games,
        config.game.game_time_sec,
        config.game.increment_sec,
        if config.game.move_time_sec == 0 {
            "不限".to_string()
        } else {
            format!("{} 秒", config.game.move_time_sec)
        },
        if config.game.ponder { "开" } else { "关" },
        config
            .game
            .record_formats
            .iter()
            .map(|format| format.code())
            .collect::<Vec<_>>()
            .join(","),
        if config.game.record_draws { "是" } else { "否" }
    );
    println!();
    for engine in &config.engines {
        let picked = config.selected.iter().any(|id| id == &engine.id);
        println!(
            "[{}] {}  id={}  Threads={}  Hash={}MB  自带选项={}",
            if picked { "已选" } else { "未选" },
            engine.name,
            engine.id,
            engine.threads,
            engine.hash_mb,
            engine.custom_options.len()
        );
        println!(
            "     {}  (存在: {})",
            engine.resolved_path(&base_dir).display(),
            engine.resolved_path(&base_dir).is_file()
        );
    }
    if config.selected.len() < 2 {
        println!("\n提示：至少勾选两个引擎才能运行；可编辑配置的 selected 数组。");
    }
    Ok(())
}

fn validate_command(cli: &Cli) -> Result<()> {
    let (config, base_dir, path) = load_config(cli)?;
    config.validate_structure().map_err(|e| anyhow!(e))?;
    let resolved = config.resolve(&base_dir).map_err(|e| anyhow!(e))?;
    let schedule = resolved.schedule().map_err(|e| anyhow!(e))?;
    println!("配置有效：{}", path.display());
    println!(
        "总盘数 {}，棋规 {}，局时 {} 秒 + 每步 {} 秒，步时 {}，后台思考 {}",
        config.game.total_games,
        config.game.rule.label_zh(),
        config.game.game_time_sec,
        config.game.increment_sec,
        if config.game.move_time_sec == 0 {
            "不限".into()
        } else {
            format!("{} 秒", config.game.move_time_sec)
        },
        if config.game.ponder { "开" } else { "关" }
    );
    println!(
        "棋谱格式：{} ｜ 保存和棋：{}",
        config
            .game
            .record_formats
            .iter()
            .map(|format| format.code())
            .collect::<Vec<_>>()
            .join(" / "),
        if config.game.record_draws {
            "是"
        } else {
            "否"
        }
    );
    println!("红胜棋谱目录：{}", resolved.record_dirs.red_win.display());
    println!("黑胜棋谱目录：{}", resolved.record_dirs.black_win.display());
    println!("和棋棋谱目录：{}", resolved.record_dirs.draw.display());
    for game in &schedule {
        let red = resolved
            .engine(&game.red_id)
            .map(|e| e.name.as_str())
            .unwrap_or("?");
        let black = resolved
            .engine(&game.black_id)
            .map(|e| e.name.as_str())
            .unwrap_or("?");
        println!(
            "  第 {:>3} 盘（第 {} 轮）  {}（红） vs {}（黑）",
            game.number, game.round, red, black
        );
    }
    Ok(())
}

fn make_engine_id(path: &Path, existing: &[EngineConfig]) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "engine".into());
    let mut base: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if base.is_empty() {
        base = "engine".into();
    }
    let mut id = base.clone();
    let mut n = 2;
    while existing.iter().any(|e| e.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn init_command(args: InitArgs) -> Result<()> {
    let output = args.output.unwrap_or_else(|| PathBuf::from("config.json"));
    if output.exists() && !args.force {
        bail!(
            "{} 已存在；如需覆盖请加 --force（不会自动覆盖你的配置）",
            output.display()
        );
    }
    let base_dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    fs::create_dir_all(&base_dir)
        .with_context(|| format!("无法创建目录 {}", base_dir.display()))?;
    let config = if args.engines.is_empty() {
        AppConfig::default_for(&base_dir)
    } else {
        let mut config = AppConfig::default();
        for raw in &args.engines {
            if !raw.is_file() {
                bail!("引擎文件不存在：{}", raw.display());
            }
            let absolute = raw.canonicalize().unwrap_or_else(|_| raw.to_path_buf());
            let id = make_engine_id(&absolute, &config.engines);
            let name = id.clone();
            config.engines.push(EngineConfig {
                id,
                name,
                path: absolute.to_string_lossy().into_owned(),
                args: Vec::new(),
                protocol: "uci".into(),
                variant: "xiangqi".into(),
                threads: 1,
                hash_mb: 64,
                custom_options: BTreeMap::new(),
                known_options: Vec::new(),
                engine_name: String::new(),
                engine_author: String::new(),
            });
        }
        config.selected = config.engines.iter().map(|e| e.id.clone()).collect();
        config
    };
    if config.engines.is_empty() {
        println!(
            "已生成空白配置（本软件不内置引擎）。请用 `enginepk init --engine <EXE> --engine <EXE> --force` 登记至少两个自备 UCI 引擎，或在窗口中点“添加引擎…”。"
        );
    }
    config.save(&output).map_err(|e| anyhow!(e))?;
    println!("已写入配置：{}", output.display());
    println!(
        "已登记 {} 个引擎，已勾选 {} 个。下一步可运行 `enginepk --config {} validate` 或 `enginepk --config {} run`。",
        config.engines.len(),
        config.selected.len(),
        output.display(),
        output.display()
    );
    Ok(())
}

fn apply_run_overrides(config: &mut AppConfig, args: &RunArgs) -> Result<()> {
    if let Some(games) = args.games {
        config.game.total_games = games;
    }
    if let Some(rule) = args.rule {
        config.game.rule = rule.into();
    }
    if let Some(seconds) = args.game_time {
        config.game.game_time_sec = seconds;
    }
    if let Some(seconds) = args.increment {
        config.game.increment_sec = seconds;
    }
    if let Some(seconds) = args.move_time {
        config.game.move_time_sec = seconds;
    }
    if args.ponder {
        config.game.ponder = true;
    }
    if let Some(ids) = &args.engines {
        config.selected = ids.clone();
    }
    if let Some(dir) = &args.record_dir {
        let absolute = if dir.is_absolute() {
            dir.clone()
        } else {
            std::env::current_dir()
                .context("无法取得当前目录")?
                .join(dir)
        };
        config.output_dir = absolute.to_string_lossy().into_owned();
    }
    if let Some(fen) = &args.fen {
        config.game.initial_fen = Some(fen.clone());
    }
    if let Some(max_plies) = args.max_plies {
        config.game.max_plies = max_plies;
    }
    if let Some(formats) = &args.record_formats {
        let mut normalized: Vec<RecordFormat> =
            formats.iter().copied().map(RecordFormat::from).collect();
        normalized.sort();
        normalized.dedup();
        config.game.record_formats = normalized;
    }
    if args.no_draw_records {
        config.game.record_draws = false;
    }
    if args.no_engine_logs {
        config.game.engine_logs = false;
    }
    if args.force_change_move {
        config.game.force_change_move = true;
    }
    if args.flat_records {
        config.game.record_dirs = RecordDirs::flat(&config.output_dir);
    } else if args.record_dir.is_some() {
        config.game.record_dirs = RecordDirs::under(&config.output_dir);
    }
    if let Some(mode) = args.opening_mode {
        config.game.opening.mode = mode.into();
    }
    if let Some(path) = &args.opening_book {
        let absolute = if path.is_absolute() {
            path.clone()
        } else {
            std::env::current_dir()
                .context("无法取得当前目录")?
                .join(path)
        };
        config.game.opening.book_path = Some(absolute.to_string_lossy().into_owned());
        if args.opening_mode.is_none() {
            config.game.opening.mode = enginepk::opening::OpeningMode::Book;
        }
    }
    if let Some(plies) = args.random_plies {
        config.game.opening.random_plies = plies;
        if args.opening_mode.is_none() && args.opening_book.is_none() {
            config.game.opening.mode = enginepk::opening::OpeningMode::Random;
        }
    }
    if let Some(seed) = args.opening_seed {
        config.game.opening.seed = seed;
    }
    if args.sprt {
        config.game.sprt.enabled = true;
    }
    if let Some(value) = args.sprt_elo0 {
        config.game.sprt.elo0 = value;
    }
    if let Some(value) = args.sprt_elo1 {
        config.game.sprt.elo1 = value;
    }
    if let Some(value) = args.sprt_alpha {
        config.game.sprt.alpha = value;
    }
    if let Some(value) = args.sprt_beta {
        config.game.sprt.beta = value;
    }
    if let Some(value) = args.confidence {
        config.game.confidence = value;
    }
    if let Some(name) = &args.league_name {
        config.game.league.name = name.clone();
    }
    if let Some(legs) = args.league_legs {
        config.game.league.legs = legs;
    }
    if args.league {
        config.game.league.enabled = true;
    }
    if let Some(parallel) = args.parallel_games {
        config.game.parallel_games = parallel;
    }
    if config.game.league.enabled
        && (args.league || args.league_legs.is_some() || args.league_name.is_some())
    {
        config.game.league.validate().map_err(anyhow::Error::msg)?;
        let count = config.selected.len();
        if count >= 2 {
            config.game.total_games = config
                .game
                .league
                .total_games(count)
                .map_err(anyhow::Error::msg)?;
        }
    }
    Ok(())
}

fn run_command(cli: &Cli, args: RunArgs) -> Result<()> {
    let (mut config, base_dir, _) = load_config(cli)?;
    apply_run_overrides(&mut config, &args)?;
    config.validate_structure().map_err(|e| anyhow!(e))?;
    let resume_state: Option<ResumeState> = match &args.resume {
        Some(path) => {
            let text = fs::read_to_string(path)
                .with_context(|| format!("无法读取续赛状态 {}", path.display()))?;
            let state: ResumeState = serde_json::from_str(&text)
                .with_context(|| format!("续赛状态 JSON 无效 {}", path.display()))?;
            state
                .validate(config.game.total_games)
                .map_err(|e| anyhow!(e))?;
            Some(state)
        }
        None => None,
    };
    let rule_synced = enginepk::config::sync_rule_options(&mut config);
    let resolved = config.resolve(&base_dir).map_err(|e| anyhow!(e))?;
    let _ = resolved.schedule().map_err(|e| anyhow!(e))?;
    let (event_tx, event_rx) = mpsc::channel::<MatchEvent>();
    let (control_tx, control_rx) = mpsc::channel::<Control>();
    let jsonl = matches!(args.events, EventsFormat::Jsonl);
    if !jsonl && !rule_synced.is_empty() {
        for item in &rule_synced {
            println!(
                "已按当前棋规自动设置引擎选项：{} → {}={}",
                item.engine_name, item.option, item.value
            );
        }
    }

    // 控制线程：终端/窗口写入的 pause、resume、stop 或 quit。
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            let command = match line.trim().to_ascii_lowercase().as_str() {
                "pause" => Some(Control::Pause),
                "resume" => Some(Control::Resume),
                "stop" | "quit" => Some(Control::Stop),
                _ => None,
            };
            if let Some(command) = command {
                let stop = command == Control::Stop;
                if control_tx.send(command).is_err() || stop {
                    break;
                }
            }
        }
    });

    let printer = thread::spawn(move || {
        let stdout = io::stdout();
        let mut out = io::BufWriter::new(stdout.lock());
        while let Ok(event) = event_rx.recv() {
            if jsonl {
                if let Ok(line) = serde_json::to_string(&event) {
                    let _ = writeln!(out, "{line}");
                    let _ = out.flush();
                }
            } else {
                print_human_event(&mut out, &event);
                let _ = out.flush();
            }
        }
    });

    if !jsonl && io::stdin().is_terminal() {
        eprintln!("控制：在终端输入 pause / resume / stop 后回车。");
    }
    let variant = Xiangqi;
    let result = run_match_with_resume(
        &variant,
        &resolved,
        event_tx,
        control_rx,
        resume_state.as_ref(),
    );
    let _ = printer.join();
    match result {
        Ok(summary) => {
            if !jsonl {
                // 人类模式已在 MatchEnd 打印摘要；JSONL 模式 stdout 只含纯事件。
                let _ = summary;
            }
            Ok(())
        }
        Err(error) => Err(anyhow!(error)),
    }
}

fn clock_text(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn side_mark(side: Color) -> &'static str {
    match side {
        Color::Red => "红",
        Color::Black => "黑",
    }
}

fn print_human_event(out: &mut impl Write, event: &MatchEvent) {
    match event {
        MatchEvent::Status { message, .. } => {
            let _ = writeln!(out, "[状态] {message}");
        }
        MatchEvent::MatchStart {
            software,
            version,
            total_games,
            rule,
            time_control,
            engines,
            ..
        } => {
            let _ = writeln!(
                out,
                "════════ {software} {version} · 中国象棋引擎对战 ════════"
            );
            let _ = writeln!(
                out,
                "总盘数 {total_games} ｜ 棋规 {} ｜ 局时 {} 秒 + 加秒 {} 秒 ｜ 步时 {} ｜ 后台思考 {}",
                rule.label_zh(),
                time_control.game_time_ms / 1000,
                time_control.increment_ms / 1000,
                time_control
                    .move_time_ms
                    .map(|ms| format!("{} 秒", ms / 1000))
                    .unwrap_or_else(|| "不限".into()),
                if time_control.ponder { "开" } else { "关" }
            );
            let names: Vec<String> = engines
                .iter()
                .map(|e| format!("{}（{} 线程 / {} MB）", e.name, e.threads, e.hash_mb))
                .collect();
            let _ = writeln!(out, "参赛引擎（{}）：{}", engines.len(), names.join("、"));
        }
        MatchEvent::GameStart {
            game,
            total_games,
            round,
            red,
            black,
            rule,
            ..
        } => {
            let _ = writeln!(out);
            let _ = writeln!(
                out,
                "━━━━ 第 {game}/{total_games} 盘（第 {round} 轮） 红方：{}  vs  黑方：{} ｜ {} ━━━━",
                red.name,
                black.name,
                rule.label_zh()
            );
        }
        MatchEvent::EngineReady {
            side,
            name,
            author,
            option_count,
            threads,
            hash_mb,
            ponder_enabled,
            ..
        } => {
            let _ = writeln!(
                out,
                "  [{}] {name} 已就绪（作者 {}；{option_count} 个选项；Threads={threads}，Hash={hash_mb} MB，后台思考{}）",
                side_mark(*side),
                if author.is_empty() { "未知" } else { author.as_str() },
                if *ponder_enabled { "开" } else { "关" }
            );
        }
        MatchEvent::Thinking {
            side,
            name,
            summary,
            pondering,
            ..
        } => {
            let _ = writeln!(
                out,
                "[{}{}·{}] {}",
                side_mark(*side),
                if *pondering { "·后台" } else { "" },
                name,
                summary
            );
        }
        MatchEvent::TurnStart {
            move_number,
            side,
            remaining_ms,
            budget_ms,
            ponderhit,
            ..
        } => {
            let _ = writeln!(
                out,
                "  -- 第 {move_number} 回合 {} 行棋｜余 {}｜本步限 {} ms{}",
                side_mark(*side),
                clock_text(*remaining_ms),
                budget_ms,
                if *ponderhit {
                    "｜后台思考命中续算"
                } else {
                    ""
                }
            );
        }
        MatchEvent::MovePlayed {
            move_number,
            side,
            uci,
            notation,
            remaining_ms,
            elapsed_ms,
            captured,
            check,
            by_ponderhit,
            ..
        } => {
            let mut flags = Vec::new();
            if *captured {
                flags.push("吃");
            }
            if *check {
                flags.push("将");
            }
            if *by_ponderhit {
                flags.push("后台续算");
            }
            let _ = writeln!(
                out,
                "  {:>3}. {} {:<4} {:<10} {:<6} 用时 {:.2}s 余 {}",
                move_number,
                side_mark(*side),
                uci,
                notation,
                flags.join("·"),
                *elapsed_ms as f64 / 1000.0,
                clock_text(*remaining_ms)
            );
        }
        MatchEvent::GameEnd {
            result,
            reason_label,
            detail,
            plies,
            record_paths,
            record_dir,
            remaining_ms,
            ..
        } => {
            let _ = writeln!(
                out,
                "  结果：{} ｜ {} ｜ {} ｜ 共 {plies} 步 ｜ 余时 红 {} / 黑 {}",
                result.label_zh(),
                reason_label,
                detail,
                clock_text(remaining_ms[0]),
                clock_text(remaining_ms[1])
            );
            if record_paths.is_empty() {
                if *result == GameResult::Draw {
                    let _ = writeln!(out, "  本局和棋未保存棋谱（配置已关闭“保存和棋”）。");
                } else {
                    let _ = writeln!(out, "  警告：棋谱写入失败或未启用格式，请查看上方错误。");
                }
            } else {
                if let Some(directory) = record_dir {
                    let _ = writeln!(out, "  棋谱目录：{directory}");
                }
                for path in record_paths {
                    let _ = writeln!(out, "  棋谱已保存：{path}");
                }
            }
        }
        MatchEvent::Progress {
            finished_games,
            total_games,
            decided,
            draws,
            ..
        } => {
            let _ = writeln!(
                out,
                "  [进度] {finished_games}/{total_games} 盘完成：分胜负 {decided}，和棋 {draws}"
            );
        }
        MatchEvent::Log { level, message } => {
            if matches!(level.as_str(), "info" | "warn" | "error") {
                let _ = writeln!(out, "  [{}] {message}", level.to_ascii_uppercase());
            }
        }
        MatchEvent::MatchEnd {
            total_games,
            finished_games,
            decided,
            draws,
            aborted,
            records,
            scoreboard,
            elapsed_ms,
            stats,
            ..
        } => {
            let _ = writeln!(out);
            if *aborted {
                let _ = writeln!(
                    out,
                    "══ 对战已停止（完成 {finished_games}/{total_games} 盘） ══"
                );
            } else {
                let _ = writeln!(
                    out,
                    "══ 对战结束：{finished_games}/{total_games} 盘，分胜负 {decided}，和棋 {draws}，用时 {:.1}s ══",
                    *elapsed_ms as f64 / 1000.0
                );
            }
            if !scoreboard.is_empty() {
                let _ = writeln!(out, "积分榜（胜 1 · 和 0.5 · 负 0）：");
                for row in scoreboard {
                    let _ = writeln!(
                        out,
                        "  {:<22} 场 {:>2}  胜 {:>2}  和 {:>2}  负 {:>2}  积分 {:.1}",
                        row.name, row.games, row.wins, row.draws, row.losses, row.points
                    );
                }
            }
            if !records.is_empty() {
                let _ = writeln!(out, "已导出 {} 份棋谱：", records.len());
                for path in records {
                    let _ = writeln!(out, "  {path}");
                }
            }
            if let Some(stats) = stats {
                if !stats.engines.is_empty() {
                    let _ = writeln!(
                        out,
                        "批量统计（Elo 以 50% 为基准，{}% 置信区间）：",
                        (stats.confidence * 100.0).round()
                    );
                    for engine in &stats.engines {
                        let elo = match (engine.elo, engine.elo_low, engine.elo_high) {
                            (Some(elo), Some(lo), Some(hi)) => {
                                format!("{elo:+.1} [{lo:+.1}, {hi:+.1}]")
                            }
                            (Some(elo), _, _) => format!("{elo:+.1}"),
                            _ => "±∞".into(),
                        };
                        let _ = writeln!(
                            out,
                            "  {:<22} 场{:>3} 胜{:>3} 和{:>3} 负{:>3} 得分率 {:.1}% Elo {} LOS {:.1}%",
                            engine.name,
                            engine.games,
                            engine.wins,
                            engine.draws,
                            engine.losses,
                            engine.score_rate * 100.0,
                            elo,
                            engine.los
                        );
                    }
                    for pair in &stats.pairs {
                        let _ = writeln!(
                            out,
                            "  交手 {} vs {}：{}/{} 盘，a 胜{} 和{} 负{}，a 得分率 {:.1}%",
                            pair.a_name,
                            pair.b_name,
                            pair.games,
                            pair.games,
                            pair.a_wins,
                            pair.draws,
                            pair.b_wins,
                            pair.a_score_rate * 100.0
                        );
                    }
                    if let Some(sprt) = &stats.sprt {
                        let _ = writeln!(
                            out,
                            "  SPRT：ELO0={:.1} ELO1={:.1} α={:.2} β={:.2} LLR={:+.3} 边界 [{:.3}, {:.3}] → {}",
                            sprt.elo0,
                            sprt.elo1,
                            sprt.alpha,
                            sprt.beta,
                            sprt.llr,
                            sprt.lower,
                            sprt.upper,
                            sprt.decision.label_zh()
                        );
                    }
                }
            }
        }
        MatchEvent::Error { message, fatal } => {
            let _ = writeln!(
                out,
                "  [错误{}] {message}",
                if *fatal { "·致命" } else { "" }
            );
        }
        MatchEvent::EngineDiagnostic {
            side,
            name,
            log_path,
            crash_path,
            summary,
            ..
        } => {
            let _ = writeln!(
                out,
                "  [引擎日志·{}] {name}：{} 日志 {}",
                side_mark(*side),
                summary,
                log_path
            );
            if let Some(path) = crash_path {
                let _ = writeln!(out, "    崩溃诊断：{path}");
            }
        }
    }
}
