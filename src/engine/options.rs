//! UCI `option` 描述，以及窗口可编辑的引擎自带选项。

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionType {
    Check,
    Spin,
    Combo,
    String,
    Button,
}

impl OptionType {
    pub fn label_zh(&self) -> &'static str {
        match self {
            OptionType::Check => "开关",
            OptionType::Spin => "整数",
            OptionType::Combo => "枚举",
            OptionType::String => "文本",
            OptionType::Button => "按钮",
        }
    }
}

/// 一项 UCI 引擎选项。字段保持原样，用于探测结果和离线界面渲染。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineOption {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: OptionType,
    #[serde(default)]
    pub default_value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vars: Vec<String>,
}

impl EngineOption {
    pub fn is_builtin(&self) -> bool {
        self.name.eq_ignore_ascii_case("Threads")
            || self.name.eq_ignore_ascii_case("Hash")
            || self.name.eq_ignore_ascii_case("Ponder")
    }

    /// 按 UCI 规则验证一个待发送值是否被引擎接受。
    pub fn validate(&self, value: &str) -> Result<(), String> {
        match self.kind {
            OptionType::Check => {
                if value == "true" || value == "false" {
                    Ok(())
                } else {
                    Err(format!(
                        "选项 '{}' 需要 true 或 false，得到 '{value}'",
                        self.name
                    ))
                }
            }
            OptionType::Spin => {
                let parsed: i128 = value
                    .parse()
                    .map_err(|_| format!("选项 '{}' 需要整数，得到 '{value}'", self.name))?;
                if let Some(min) = self.min {
                    if parsed < min as i128 {
                        return Err(format!("选项 '{}' 不能小于 {min}", self.name));
                    }
                }
                if let Some(max) = self.max {
                    if parsed > max as i128 {
                        return Err(format!("选项 '{}' 不能大于 {max}", self.name));
                    }
                }
                Ok(())
            }
            OptionType::Combo => {
                if self.vars.iter().any(|var| var == value) {
                    Ok(())
                } else {
                    Err(format!(
                        "选项 '{}' 的值 '{value}' 不在允许列表 [{}] 中",
                        self.name,
                        self.vars.join(", ")
                    ))
                }
            }
            OptionType::String => Ok(()),
            OptionType::Button => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineInfo {
    pub name: String,
    pub author: String,
    pub options: Vec<EngineOption>,
}
