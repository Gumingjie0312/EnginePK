//! 多主题视觉系统：石墨 / 夜蓝 / 暖褐 / 浅色，以及舒适/紧凑两套密度。

use eframe::egui::{self, Color32, FontData, FontFamily, FontId, Stroke, TextStyle, Vec2};
use std::fs;
use std::sync::{Arc, OnceLock, RwLock};

pub const THEMES: [(&str, &str, &str); 4] = [
    ("ink", "石墨", "中性深灰 · 蓝灰强调"),
    ("midnight", "夜蓝", "冷灰蓝底 · 钢蓝强调"),
    ("cinnabar", "暖褐", "暖灰底 · 铜色强调"),
    ("paper", "浅色", "浅灰底 · 深蓝强调"),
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
            bg: rgb(18, 23, 31),
            header_bg: rgb(24, 30, 40),
            sidebar_bg: rgb(21, 27, 36),
            panel: rgb(29, 36, 47),
            panel_alt: rgb(23, 30, 40),
            card_alt: rgb(37, 45, 57),
            card_hover: rgb(46, 56, 70),
            card_selected: rgb(31, 45, 61),
            input_bg: rgb(18, 24, 33),
            border: rgb(52, 63, 78),
            border_hi: rgb(76, 90, 108),
            text: rgb(232, 238, 247),
            text_soft: rgb(196, 207, 221),
            muted: rgb(139, 155, 174),
            faint: rgb(94, 111, 132),
            jade: rgb(104, 157, 214),
            jade_dark: rgb(28, 44, 60),
            jade_dim: rgb(51, 82, 112),
            amber: rgb(204, 171, 115),
            amber_dim: rgb(71, 60, 43),
            red_soft: rgb(214, 122, 118),
            red_dim: rgb(68, 43, 48),
            on_accent: rgb(247, 250, 253),
            thought_pondering: rgb(178, 166, 137),
            thought_other: rgb(164, 181, 202),
            board_bg: rgb(34, 36, 46),
            board_line: rgb(137, 149, 169),
            board_piece_bg: rgb(226, 225, 214),
            board_red: rgb(172, 58, 56),
            board_black: rgb(39, 59, 75),
            board_gold: rgb(207, 174, 112),
            board_highlight: rgb(213, 184, 123),
        },
        "cinnabar" => Palette {
            dark: true,
            bg: rgb(27, 23, 21),
            header_bg: rgb(35, 30, 27),
            sidebar_bg: rgb(31, 27, 25),
            panel: rgb(42, 36, 32),
            panel_alt: rgb(35, 30, 27),
            card_alt: rgb(52, 45, 40),
            card_hover: rgb(65, 55, 48),
            card_selected: rgb(57, 49, 42),
            input_bg: rgb(25, 21, 19),
            border: rgb(73, 63, 54),
            border_hi: rgb(99, 86, 72),
            text: rgb(241, 234, 225),
            text_soft: rgb(211, 197, 180),
            muted: rgb(163, 147, 128),
            faint: rgb(116, 102, 88),
            jade: rgb(188, 148, 96),
            jade_dark: rgb(54, 43, 29),
            jade_dim: rgb(104, 82, 56),
            amber: rgb(207, 161, 93),
            amber_dim: rgb(79, 60, 35),
            red_soft: rgb(206, 115, 101),
            red_dim: rgb(70, 43, 36),
            on_accent: rgb(28, 21, 14),
            thought_pondering: rgb(190, 163, 119),
            thought_other: rgb(175, 164, 147),
            board_bg: rgb(48, 39, 32),
            board_line: rgb(188, 156, 115),
            board_piece_bg: rgb(235, 224, 199),
            board_red: rgb(167, 55, 41),
            board_black: rgb(47, 44, 41),
            board_gold: rgb(210, 171, 110),
            board_highlight: rgb(216, 181, 119),
        },
        "paper" => Palette {
            dark: false,
            bg: rgb(240, 241, 242),
            header_bg: rgb(230, 232, 235),
            sidebar_bg: rgb(235, 237, 239),
            panel: rgb(250, 250, 251),
            panel_alt: rgb(242, 244, 246),
            card_alt: rgb(233, 235, 238),
            card_hover: rgb(224, 228, 232),
            card_selected: rgb(220, 232, 242),
            input_bg: rgb(255, 255, 255),
            border: rgb(205, 210, 216),
            border_hi: rgb(168, 176, 186),
            text: rgb(30, 35, 40),
            text_soft: rgb(65, 75, 85),
            muted: rgb(104, 116, 128),
            faint: rgb(145, 154, 164),
            jade: rgb(44, 95, 143),
            jade_dark: rgb(220, 232, 243),
            jade_dim: rgb(143, 173, 202),
            amber: rgb(143, 96, 36),
            amber_dim: rgb(244, 231, 207),
            red_soft: rgb(163, 67, 61),
            red_dim: rgb(248, 224, 222),
            on_accent: rgb(255, 255, 255),
            thought_pondering: rgb(142, 105, 55),
            thought_other: rgb(85, 97, 110),
            board_bg: rgb(220, 205, 179),
            board_line: rgb(108, 88, 62),
            board_piece_bg: rgb(248, 239, 219),
            board_red: rgb(153, 48, 38),
            board_black: rgb(40, 55, 53),
            board_gold: rgb(155, 109, 56),
            board_highlight: rgb(202, 150, 77),
        },
        _ => Palette {
            dark: true,
            bg: rgb(24, 26, 29),
            header_bg: rgb(32, 35, 39),
            sidebar_bg: rgb(29, 32, 36),
            panel: rgb(38, 42, 47),
            panel_alt: rgb(31, 35, 40),
            card_alt: rgb(47, 52, 58),
            card_hover: rgb(58, 64, 72),
            card_selected: rgb(39, 52, 63),
            input_bg: rgb(26, 29, 33),
            border: rgb(62, 68, 76),
            border_hi: rgb(86, 94, 104),
            text: rgb(236, 239, 242),
            text_soft: rgb(201, 208, 215),
            muted: rgb(148, 158, 169),
            faint: rgb(102, 112, 122),
            jade: rgb(79, 141, 196),
            jade_dark: rgb(35, 49, 63),
            jade_dim: rgb(55, 86, 112),
            amber: rgb(207, 168, 100),
            amber_dim: rgb(77, 62, 40),
            red_soft: rgb(214, 116, 108),
            red_dim: rgb(73, 44, 44),
            on_accent: rgb(248, 250, 252),
            thought_pondering: rgb(171, 158, 128),
            thought_other: rgb(170, 183, 197),
            board_bg: rgb(42, 39, 35),
            board_line: rgb(165, 146, 118),
            board_piece_bg: rgb(225, 218, 202),
            board_red: rgb(162, 58, 47),
            board_black: rgb(37, 54, 59),
            board_gold: rgb(195, 164, 110),
            board_highlight: rgb(210, 177, 112),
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
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_corner_radius = egui::CornerRadius::same(6);
    visuals.menu_corner_radius = egui::CornerRadius::same(4);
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
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(3);
    }

    let compact = density == "compact";
    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = if compact {
        Vec2::new(6.0, 4.0)
    } else {
        Vec2::new(8.0, 6.0)
    };
    style.spacing.button_padding = if compact {
        Vec2::new(8.0, 3.0)
    } else {
        Vec2::new(10.0, 5.0)
    };
    style.spacing.interact_size = if compact {
        Vec2::new(32.0, 23.0)
    } else {
        Vec2::new(36.0, 26.0)
    };
    style.spacing.indent = if compact { 11.0 } else { 12.0 };
    let (body, button, small, heading) = if compact {
        (12.0, 11.5, 10.5, 17.5)
    } else {
        (13.0, 12.5, 11.0, 19.0)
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
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(14))
}
