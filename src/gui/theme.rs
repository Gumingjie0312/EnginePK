//! 多主题视觉系统：墨玉 / 夜蓝 / 朱砂 / 宣纸，以及舒适/紧凑两套密度。

use eframe::egui::{self, Color32, FontData, FontFamily, FontId, Stroke, TextStyle, Vec2};
use std::fs;
use std::sync::{Arc, OnceLock, RwLock};

pub const THEMES: [(&str, &str, &str); 4] = [
    ("ink", "墨玉", "深墨绿底 · 玉色强调"),
    ("midnight", "夜蓝", "午夜蓝底 · 电光青强调"),
    ("cinnabar", "朱砂", "暖墨棕底 · 朱砂金强调"),
    ("paper", "宣纸", "浅宣纸底 · 墨绿强调"),
];

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub header_bg: Color32,
    pub sidebar_bg: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub card_alt: Color32,
    pub card_hover: Color32,
    pub card_selected: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub border_hi: Color32,
    pub text: Color32,
    pub text_soft: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub jade: Color32,
    pub jade_dark: Color32,
    pub jade_dim: Color32,
    pub amber: Color32,
    pub amber_dim: Color32,
    pub red_soft: Color32,
    pub red_dim: Color32,
    pub on_accent: Color32,
    pub thought_pondering: Color32,
    pub thought_other: Color32,
    pub board_bg: Color32,
    pub board_line: Color32,
    pub board_piece_bg: Color32,
    pub board_red: Color32,
    pub board_black: Color32,
    pub board_gold: Color32,
    pub board_highlight: Color32,
}

fn rgb(red: u8, green: u8, blue: u8) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

pub fn palette(name: &str) -> Palette {
    match name {
        "midnight" => Palette {
            dark: true,
            bg: rgb(8, 13, 25),
            header_bg: rgb(10, 17, 32),
            sidebar_bg: rgb(10, 16, 29),
            panel: rgb(17, 27, 46),
            panel_alt: rgb(13, 21, 36),
            card_alt: rgb(23, 36, 59),
            card_hover: rgb(30, 47, 76),
            card_selected: rgb(22, 42, 68),
            input_bg: rgb(9, 15, 28),
            border: rgb(33, 48, 78),
            border_hi: rgb(54, 77, 116),
            text: rgb(231, 238, 250),
            text_soft: rgb(187, 203, 226),
            muted: rgb(125, 149, 184),
            faint: rgb(79, 102, 139),
            jade: rgb(66, 201, 224),
            jade_dark: rgb(12, 41, 55),
            jade_dim: rgb(34, 103, 126),
            amber: rgb(248, 186, 92),
            amber_dim: rgb(80, 58, 30),
            red_soft: rgb(245, 122, 111),
            red_dim: rgb(76, 35, 46),
            on_accent: rgb(5, 23, 33),
            thought_pondering: rgb(196, 164, 116),
            thought_other: rgb(146, 177, 200),
            board_bg: rgb(27, 30, 43),
            board_line: rgb(144, 164, 198),
            board_piece_bg: rgb(230, 229, 218),
            board_red: rgb(196, 64, 64),
            board_black: rgb(35, 67, 88),
            board_gold: rgb(250, 200, 106),
            board_highlight: rgb(255, 223, 118),
        },
        "cinnabar" => Palette {
            dark: true,
            bg: rgb(22, 14, 13),
            header_bg: rgb(29, 18, 16),
            sidebar_bg: rgb(26, 16, 15),
            panel: rgb(40, 25, 22),
            panel_alt: rgb(32, 20, 18),
            card_alt: rgb(52, 33, 28),
            card_hover: rgb(68, 42, 34),
            card_selected: rgb(60, 29, 25),
            input_bg: rgb(24, 15, 14),
            border: rgb(70, 45, 37),
            border_hi: rgb(104, 67, 50),
            text: rgb(248, 235, 219),
            text_soft: rgb(224, 199, 175),
            muted: rgb(170, 136, 112),
            faint: rgb(118, 86, 70),
            jade: rgb(226, 176, 102),
            jade_dark: rgb(66, 42, 25),
            jade_dim: rgb(133, 93, 56),
            amber: rgb(247, 184, 99),
            amber_dim: rgb(85, 55, 30),
            red_soft: rgb(239, 112, 96),
            red_dim: rgb(84, 35, 34),
            on_accent: rgb(35, 19, 12),
            thought_pondering: rgb(212, 174, 128),
            thought_other: rgb(193, 169, 151),
            board_bg: rgb(50, 33, 26),
            board_line: rgb(204, 163, 113),
            board_piece_bg: rgb(241, 229, 202),
            board_red: rgb(178, 47, 37),
            board_black: rgb(40, 37, 36),
            board_gold: rgb(243, 190, 99),
            board_highlight: rgb(255, 223, 130),
        },
        "paper" => Palette {
            dark: false,
            bg: rgb(242, 238, 226),
            header_bg: rgb(233, 227, 211),
            sidebar_bg: rgb(237, 232, 219),
            panel: rgb(250, 247, 239),
            panel_alt: rgb(240, 235, 222),
            card_alt: rgb(233, 226, 209),
            card_hover: rgb(223, 214, 194),
            card_selected: rgb(216, 235, 226),
            input_bg: rgb(255, 253, 247),
            border: rgb(211, 201, 180),
            border_hi: rgb(174, 161, 137),
            text: rgb(32, 45, 42),
            text_soft: rgb(61, 82, 76),
            muted: rgb(105, 121, 113),
            faint: rgb(150, 162, 151),
            jade: rgb(24, 132, 108),
            jade_dark: rgb(212, 235, 225),
            jade_dim: rgb(96, 168, 147),
            amber: rgb(166, 100, 30),
            amber_dim: rgb(244, 226, 195),
            red_soft: rgb(176, 66, 58),
            red_dim: rgb(247, 223, 216),
            on_accent: rgb(255, 255, 255),
            thought_pondering: rgb(149, 104, 43),
            thought_other: rgb(100, 116, 109),
            board_bg: rgb(226, 205, 165),
            board_line: rgb(105, 79, 47),
            board_piece_bg: rgb(252, 242, 213),
            board_red: rgb(165, 42, 32),
            board_black: rgb(29, 52, 47),
            board_gold: rgb(186, 116, 28),
            board_highlight: rgb(230, 165, 64),
        },
        _ => Palette {
            dark: true,
            bg: rgb(9, 16, 19),
            header_bg: rgb(12, 22, 26),
            sidebar_bg: rgb(11, 20, 24),
            panel: rgb(19, 32, 37),
            panel_alt: rgb(15, 27, 31),
            card_alt: rgb(24, 40, 45),
            card_hover: rgb(31, 51, 56),
            card_selected: rgb(18, 35, 37),
            input_bg: rgb(10, 20, 24),
            border: rgb(34, 54, 60),
            border_hi: rgb(54, 81, 86),
            text: rgb(230, 239, 234),
            text_soft: rgb(188, 207, 200),
            muted: rgb(127, 154, 152),
            faint: rgb(82, 108, 108),
            jade: rgb(67, 206, 167),
            jade_dark: rgb(11, 43, 35),
            jade_dim: rgb(37, 103, 86),
            amber: rgb(241, 184, 100),
            amber_dim: rgb(82, 61, 33),
            red_soft: rgb(241, 121, 108),
            red_dim: rgb(76, 35, 35),
            on_accent: rgb(7, 28, 24),
            thought_pondering: rgb(169, 151, 112),
            thought_other: rgb(156, 184, 180),
            board_bg: rgb(35, 31, 26),
            board_line: rgb(176, 148, 104),
            board_piece_bg: rgb(234, 224, 200),
            board_red: rgb(177, 49, 37),
            board_black: rgb(24, 59, 52),
            board_gold: rgb(233, 185, 96),
            board_highlight: rgb(255, 214, 102),
        },
    }
}

static CURRENT: OnceLock<RwLock<Palette>> = OnceLock::new();

/// 当前生效的调色板。颜色按值 Copy 返回，调用处使用 `theme::p().jade` 等。
pub fn p() -> Palette {
    *CURRENT
        .get_or_init(|| RwLock::new(palette("ink")))
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn install_cjk_font(ctx: &egui::Context) {
    let mut candidates: Vec<String> = Vec::new();
    // 可用环境变量指定任意 CJK 字体（TTC/TTF/OTF），方便精简系统或自定义界面。
    if let Ok(custom) = std::env::var("ENGINEPK_FONT") {
        candidates.push(custom);
    }
    if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        for name in ["msyh.ttc", "simhei.ttf", "Deng.ttf", "simsun.ttc"] {
            candidates.push(format!("{windir}\\Fonts\\{name}"));
        }
    } else if cfg!(target_os = "macos") {
        for path in [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ] {
            candidates.push(path.to_string());
        }
    } else {
        for path in [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/arphic/uming.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            candidates.push(path.to_string());
        }
    }
    let mut fonts = egui::FontDefinitions::default();
    let mut extra: Vec<String> = Vec::new();
    let mut push_font = |key: &str, bytes: Vec<u8>, fonts: &mut egui::FontDefinitions| {
        let mut data = FontData::from_owned(bytes);
        data.index = 0;
        fonts.font_data.insert(key.to_owned(), Arc::new(data));
        extra.push(key.to_owned());
    };
    if let Some((path, bytes)) = candidates
        .iter()
        .find_map(|path| fs::read(path).ok().map(|bytes| (path, bytes)))
    {
        let _ = path;
        push_font("enginepk_cjk", bytes, &mut fonts);
    }
    // 日文/韩文/泰文/西里尔与越南语补充回退字体。只加载系统中实际存在的文件。
    let (_, multi) = if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let names = [
            "YuGothM.ttc",
            "meiryo.ttc",
            "malgun.ttf",
            "gulim.ttc",
            "leelawui.ttf",
            "LeelawUI.ttf",
            "tahoma.ttf",
            "segoeui.ttf",
            "arial.ttf",
        ];
        (
            (),
            names
                .into_iter()
                .map(|name| format!("{windir}\\Fonts\\{name}"))
                .collect::<Vec<_>>(),
        )
    } else if cfg!(target_os = "macos") {
        (
            (),
            [
                "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
                "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                "/System/Library/Fonts/Thonburi.ttc",
                "/Library/Fonts/Arial Unicode.ttf",
                "/System/Library/Fonts/Helvetica.ttc",
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>(),
        )
    } else {
        (
            (),
            [
                "/usr/share/fonts/opentype/noto/NotoSansCJKjp-Regular.otf",
                "/usr/share/fonts/opentype/noto/NotoSansCJKkr-Regular.otf",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>(),
        )
    };
    for (index, path) in multi.iter().enumerate() {
        if let Ok(bytes) = fs::read(path) {
            push_font(&format!("enginepk_fallback_{index}"), bytes, &mut fonts);
        }
    }
    if extra.is_empty() {
        eprintln!(
            "enginepk-gui: 未找到可用字体；请安装 Noto Sans CJK / 文泉驿，或设置 ENGINEPK_FONT 指向字体文件。"
        );
        return;
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        let mut chain = extra.clone();
        chain.extend(list.iter().cloned());
        *list = chain;
    }
    ctx.set_fonts(fonts);
}

/// 启动时调用一次：加载字体并设置初始主题。
pub fn configure(ctx: &egui::Context) {
    install_cjk_font(ctx);
    apply_theme(ctx, "ink", "comfortable");
}

/// 切换主题/密度：更新全局调色板，并按当前主题重建 egui 样式。
pub fn apply_theme(ctx: &egui::Context, theme_name: &str, density: &str) {
    let palette = palette(theme_name);
    let slot = CURRENT.get_or_init(|| RwLock::new(palette));
    if let Ok(mut guard) = slot.write() {
        *guard = palette;
    }
    let mut visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(palette.text);
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.panel;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border_hi);
    visuals.window_corner_radius = egui::CornerRadius::same(14);
    visuals.menu_corner_radius = egui::CornerRadius::same(8);
    visuals.extreme_bg_color = palette.input_bg;
    visuals.faint_bg_color = palette.panel_alt;
    visuals.hyperlink_color = palette.jade;
    visuals.warn_fg_color = palette.amber;
    visuals.error_fg_color = palette.red_soft;
    visuals.selection.bg_fill = palette.jade_dim;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.jade);
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.weak_bg_fill = palette.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.inactive.bg_fill = palette.card_alt;
    visuals.widgets.inactive.weak_bg_fill = palette.card_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.hovered.bg_fill = palette.card_hover;
    visuals.widgets.hovered.weak_bg_fill = palette.card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.border_hi);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.active.bg_fill = palette.card_hover;
    visuals.widgets.active.weak_bg_fill = palette.card_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.jade_dim);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.jade);
    visuals.widgets.open = visuals.widgets.hovered;

    let compact = density == "compact";
    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = if compact {
        Vec2::new(6.0, 5.0)
    } else {
        Vec2::new(8.0, 8.0)
    };
    style.spacing.button_padding = if compact {
        Vec2::new(9.0, 4.0)
    } else {
        Vec2::new(12.0, 6.0)
    };
    style.spacing.interact_size = if compact {
        Vec2::new(34.0, 24.0)
    } else {
        Vec2::new(40.0, 28.0)
    };
    style.spacing.indent = if compact { 11.0 } else { 14.0 };
    let (body, button, small, heading) = if compact {
        (12.5, 12.0, 10.8, 19.0)
    } else {
        (13.5, 13.0, 11.5, 21.0)
    };
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(body, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(button, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(small, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(heading, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

pub fn card() -> egui::Frame {
    let p = p();
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(16))
}
