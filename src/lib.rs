//! EnginePK（机斗）核心库。跨平台支持 Windows、Linux 与 macOS。
//!
//! 分层：
//! - [`variant`]：棋种规则、记谱、棋谱和裁决。当前实现中国象棋，接口可扩展到国际象棋等。
//! - [`engine`]：UCI 引擎进程、能力探测、内置模拟引擎。
//! - [`schedule`]：多引擎总盘数编排与先后手轮换。
//! - [`match_runner`]：时间、后台思考、棋规裁决、日志事件与导出。
//! - [`config`] / [`events`]：CLI 与窗口之间的稳定配置/事件契约。

pub mod cloud;
pub mod config;
pub mod engine;
pub mod engine_log;
pub mod events;
pub mod gui;
pub mod i18n;
pub mod import;
pub mod match_runner;
pub mod opening;
pub mod record_view;
pub mod schedule;
pub mod session;
pub mod stats;
pub mod thinking_arrow;
pub mod update;
pub mod variant;

pub use config::{AppConfig, GameConfig, ResolvedConfig};
pub use events::MatchEvent;
pub use variant::RuleSet;
