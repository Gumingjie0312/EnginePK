//! 引擎协议层：能力探测、UCI 文本解析、子进程、内置模拟引擎。

pub mod mock;
pub mod options;
pub mod parser;
pub mod probe;
pub mod process;
pub mod protocol;

pub use options::{EngineInfo, EngineOption, OptionType};
pub use parser::{parse_bestmove, parse_option_line, parse_search_info, BestMove};
pub use probe::probe_engine;
pub use probe::probe_engine_with_protocol;
pub use process::{EnginePacket, PacketKind, UciEngine};
pub use protocol::Protocol;
