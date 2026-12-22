//! 主页模块、左上角设置菜单、可交互棋盘、棋谱导入与云库界面。

use super::super::platform::pick_record_folder;
use super::*;
use crate::i18n;

/// 原生设置面板中的分组卡片：统一标题层级、内边距和描边，替代散落的标签+分隔线。
fn settings_section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let p = theme::p();
    egui::Frame::new()
        .fill(p.panel_alt)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(11.0).strong().color(p.muted));
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(6.0);
}

impl GuiApp {
    // ───────────────────────── 左上角菜单栏（设置统一入口） ─────────────────────────

    fn menu_button(text: &str, active: bool, width: f32) -> egui::Button<'static> {
        let p = theme::p();
        egui::Button::new(RichText::new(text.to_string()).size(12.5).color(if active {
            p.text
        } else {
            p.text_soft
        }))
        .fill(if active {
            p.card_selected
        } else {
            Color32::TRANSPARENT
        })
        .stroke(if active { Stroke::NONE } else { Stroke::NONE })
        .corner_radius(4.0)
        .min_size(Vec2::new(width, 28.0))
    }

    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut toggle = None;
        let mut start_clicked = false;
        let mut pause_clicked = false;
        let mut stop_clicked = false;
        let phase = self.phase;
        let selected_count = self.config.selected.len();
        let total_games = if self.total_games > 0 {
            self.total_games
        } else {
            self.config.game.total_games
        };
        let running = self.running.is_some();
        let locked = self.is_locked();
        let pause_requested = self.pause_requested_ui;
        let show_controls = matches!(
            phase,
            Phase::Initializing | Phase::Running | Phase::Pausing | Phase::Paused | Phase::Stopping
        );
        ui.horizontal(|ui| {
            // EnginePK 品牌直接放在设置栏内；上方不再有单独的标题/品牌行。
            let (mark_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            // 直接绘制随程序嵌入的 assets/icon.png，而不是另画一套近似矢量图。
            ui.painter().image(
                self.icon_texture.id(),
                mark_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            ui.add_space(2.0);
            ui.label(RichText::new("EnginePK").size(17.0).strong().color(p.text));
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("v{}", crate::update::CURRENT_VERSION))
                    .size(10.0)
                    .color(p.muted),
            )
            .on_hover_text(i18n::pick(
                format!(
                    "当前版本 EnginePK {} · 在“系统”菜单可检查更新",
                    crate::update::CURRENT_VERSION
                ),
                format!(
                    "Current version EnginePK {} · Check for updates in the System menu",
                    crate::update::CURRENT_VERSION
                ),
            ));
            ui.add_space(3.0);
            ui.separator();
            ui.add_space(2.0);
            for kind in MenuKind::ALL {
                let active = self.open_menu == Some(kind);
                let resp = ui.add(Self::menu_button(kind.label(), active, 66.0));
                if active {
                    let y = resp.rect.bottom() - 2.0;
                    ui.painter().line_segment(
                        [
                            egui::pos2(resp.rect.left() + 8.0, y),
                            egui::pos2(resp.rect.right() - 8.0, y),
                        ],
                        Stroke::new(2.0_f32, p.jade),
                    );
                }
                if resp.clicked() {
                    toggle = Some(kind);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if show_controls {
                    if ui
                        .add_enabled(
                            phase != Phase::Stopping,
                            danger_button(i18n::t("停止", "Stop"), 68.0),
                        )
                        .on_hover_text(i18n::t(
                            "停止前会弹出确认框；确认后保存已完成盘次的成绩/棋谱与当前任务进度，下次可继续",
                            "Stop asks for confirmation, then saves finished results/records plus the resumable task progress",
                        ))
                        .clicked()
                    {
                        stop_clicked = true;
                    }
                    let paused = matches!(phase, Phase::Paused) || pause_requested;
                    if ui
                        .add_enabled(
                            matches!(phase, Phase::Running | Phase::Pausing | Phase::Paused),
                            secondary_button(
                                if paused {
                                    i18n::t("继续", "Resume")
                                } else {
                                    i18n::t("暂停", "Pause")
                                },
                                76.0,
                            ),
                        )
                        .clicked()
                    {
                        pause_clicked = true;
                    }
                } else if ui
                    .add_enabled(
                        selected_count >= 2 && !running && !locked,
                        primary_button(i18n::t("开始对战", "Start Match"), 108.0),
                    )
                    .on_hover_text(i18n::t(
                        "保存配置快照并调用 enginepk run --events jsonl",
                        "Save the configuration snapshot and run enginepk run --events jsonl",
                    ))
                    .clicked()
                {
                    start_clicked = true;
                }
                ui.add_space(8.0);
                // 对局进度与状态从原顶部品牌行移到设置栏右侧。
                let (fg, bg) = phase.colors();
                let status = egui::Frame::new()
                    .fill(bg)
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 3.5, fg);
                            ui.label(RichText::new(phase.label()).size(12.0).color(fg));
                        });
                    });
                status.response.on_hover_text(i18n::pick(
                    format!(
                        "对局 {}/{}：已分胜负 {}，和棋 {}；已导出棋谱 {} 份",
                        self.finished_games,
                        total_games,
                        self.decided,
                        self.draws,
                        self.records.len()
                    ),
                    format!(
                        "Games {}/{}: {} decisive, {} draws; {} record files exported",
                        self.finished_games,
                        total_games,
                        self.decided,
                        self.draws,
                        self.records.len()
                    ),
                ));
                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::pick(
                        format!("对局 {} / {}", self.finished_games, total_games),
                        format!("Games {} / {}", self.finished_games, total_games),
                    ))
                        .size(12.5)
                        .color(p.text_soft),
                );
                ui.add_space(8.0);
                let hint = if selected_count < 2 {
                    i18n::t(
                        "请添加并勾选至少 2 个引擎",
                        "Add and select at least 2 engines",
                    )
                    .to_string()
                } else {
                    i18n::pick(
                        format!(
                            "{} · {} 秒 + {} 秒",
                            i18n::rule_short(self.config.game.rule),
                            self.config.game.game_time_sec,
                            self.config.game.increment_sec
                        ),
                        format!(
                            "{} · {}s + {}s",
                            i18n::rule_short(self.config.game.rule),
                            self.config.game.game_time_sec,
                            self.config.game.increment_sec
                        ),
                    )
                };
                if ui.available_width() > 100.0 {
                    ui.label(RichText::new(hint).size(11.0).color(if selected_count < 2 {
                        p.amber
                    } else {
                        p.muted
                    }));
                }
            });
        });
        if let Some(kind) = toggle {
            self.open_menu = if self.open_menu == Some(kind) {
                None
            } else {
                Some(kind)
            };
        }
        if pause_clicked {
            if matches!(phase, Phase::Paused) || pause_requested {
                if self.send_control("resume") {
                    self.pause_requested_ui = false;
                }
            } else if self.send_control("pause") {
                self.pause_requested_ui = true;
            }
        }
        if stop_clicked {
            self.stop_confirm_open = true;
        }
        if start_clicked {
            self.open_menu = None;
            self.start_match();
        }
    }

    /// 顶部菜单对应的设置页，占满顶部栏以下的主区域；高度跟随窗口并整体
    /// 可滚动，不再受浮层可用高度限制，也不会把下方选项截断。
    pub(super) fn draw_settings_page(&mut self, ui: &mut Ui) {
        let Some(menu) = self.open_menu else {
            return;
        };
        let p = theme::p();
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border_hi))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(18, 14));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(match menu {
                        MenuKind::Engines => i18n::t("引擎设置", "Engine settings"),
                        MenuKind::Match => i18n::t("对战设置", "Match settings"),
                        MenuKind::League => i18n::t("联赛编排", "League scheduling"),
                        MenuKind::Records => i18n::t("棋谱设置", "Record settings"),
                        MenuKind::Board => i18n::t("棋盘设置", "Board settings"),
                        MenuKind::Theme => i18n::t("主题设置", "Theme settings"),
                        MenuKind::Modules => i18n::t("模块设置", "Module settings"),
                        MenuKind::System => i18n::t("系统设置", "System settings"),
                    })
                    .size(16.0)
                    .strong()
                    .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(i18n::t("收起设置", "Close settings"))
                                    .size(11.5)
                                    .color(p.muted),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.separator();
            let scroll_max = (ui.available_height() - 10.0).max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("enginepk_settings_scroll")
                .max_height(scroll_max)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match menu {
                        MenuKind::Engines => self.menu_engines(ui),
                        MenuKind::Match => self.menu_match(ui),
                        MenuKind::League => self.menu_league(ui),
                        MenuKind::Records => self.menu_records(ui),
                        MenuKind::Board => self.menu_board(ui),
                        MenuKind::Theme => self.menu_theme(ui),
                        MenuKind::Modules => self.menu_modules(ui),
                        MenuKind::System => self.menu_system(ui),
                    }
                });
        });
        if close {
            self.open_menu = None;
        }
    }

    /// 停止对战前的确认框：确认后保存可续赛的任务存档，再通知 CLI 停止。
    pub(super) fn stop_confirm_window(&mut self, ctx: &egui::Context) {
        if !self.stop_confirm_open {
            return;
        }
        if self.running.is_none()
            || !matches!(
                self.phase,
                Phase::Initializing | Phase::Running | Phase::Pausing | Phase::Paused
            )
        {
            self.stop_confirm_open = false;
            return;
        }
        let p = theme::p();
        let mut cancel = false;
        let mut confirm = false;
        let mut discard = false;
        egui::Window::new(i18n::t("确认停止对战", "Confirm stop"))
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(560.0)
            .frame(
                egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border_hi))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.label(
                    RichText::new(i18n::t(
                        "停止对战？",
                        "Stop the match?",
                    ))
                    .size(15.0)
                    .strong()
                    .color(p.text),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::t(
                            "确认后会立即停止所有正在思考的引擎（包括并行批次中的每一盘）。\n• 停止并保存进度：保存已完成成绩与当前正在进行的棋谱（着法、盘面、剩余时间、评估），下次“继续上次对局”直接从当前盘面接着下。\n• 停止对战并不保存记录：丢弃当前任务存档与未完成棋谱，已归档的完整棋谱文件仍保留。",
                            "Confirming immediately stops every thinking engine, including each game in a parallel batch.\n• Stop & save progress: save finished results plus every in-progress game (moves, board, remaining clocks, evaluations); Resume last match continues directly from the current positions.\n• Stop without saving: discard the task session and unfinished games; complete records already archived stay on disk.",
                        ))
                        .size(11.5)
                        .color(p.text_soft),
                    )
                    .wrap(),
                );
                ui.add_space(7.0);
                egui::Frame::new()
                    .fill(p.panel_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(i18n::t(
                                "提示：未完成棋谱不会作为完整棋谱归档；但保存的进度在续赛时会从当前盘面和剩余时间接着下，完成后再照常导出完整棋谱。",
                                "Note: an unfinished game is not archived as a complete record, but its saved progress resumes from the current position and clocks and is exported normally once finished.",
                            ))
                            .size(10.8)
                            .color(p.muted),
                        );
                });
                ui.add_space(9.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(danger_button(
                                i18n::t("停止并保存进度", "Stop & save progress"),
                                158.0,
                            ))
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .add(secondary_button(
                                i18n::t(
                                    "停止对战并不保存记录",
                                    "Stop without saving",
                                ),
                                202.0,
                            ))
                            .clicked()
                        {
                            discard = true;
                        }
                        if ui
                            .add(secondary_button(i18n::t("继续对战", "Keep playing"), 98.0))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
        if cancel {
            self.stop_confirm_open = false;
        }
        if confirm {
            self.stop_confirm_open = false;
            self.perform_stop(true);
        }
        if discard {
            self.stop_confirm_open = false;
            self.perform_stop(false);
        }
    }

    fn menu_engines(&mut self, ui: &mut Ui) {
        let p = theme::p();
        ui.label(
            RichText::new(i18n::t(
                "每次对局都为红黑双方启动独立 UCI 进程。可添加任意支持中国象棋 UCI 的引擎；右侧/左侧“引擎管理”模块可勾选与移除。",
                "Each game launches separate UCI processes for Red and Black. Add any Chinese-chess UCI engine; manage it in the Engines & Parameters module.",
            ))
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.is_locked(),
                    primary_button(i18n::t("＋ 添加引擎…", "+ Add engine…"), 132.0),
                )
                .clicked()
            {
                self.add_form = AddForm {
                    open: true,
                    ..Default::default()
                };
                self.open_menu = None;
            }
            if ui
                .add_enabled(
                    !self.is_locked(),
                    secondary_button(i18n::t("重新探测全部", "Probe all"), 124.0),
                )
                .clicked()
            {
                let ids: Vec<String> = self
                    .config
                    .engines
                    .iter()
                    .map(|engine| engine.id.clone())
                    .collect();
                for id in ids {
                    self.probe_status.remove(&id);
                    self.start_probe(&id);
                }
            }
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(i18n::pick(
                format!(
                    "当前登记 {} 个引擎，已勾选 {} 个。勾选至少 2 个后可开始。",
                    self.config.engines.len(),
                    self.config.selected.len()
                ),
                format!(
                    "{} engines registered, {} selected. Select at least 2 to start.",
                    self.config.engines.len(),
                    self.config.selected.len()
                ),
            ))
            .size(11.0)
            .color(p.text_soft),
        );
    }

    fn menu_board(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let locked = self.is_locked();
        ui.label(
            RichText::new(i18n::t(
                "棋盘支持实况同步、自由走棋/悔棋、摆棋修改、设为起始局面。导入棋谱或云库结果可在“棋谱导入与云库”模块载入。",
                "Live sync during games, free legal play/undo, position editing, and custom starting positions. Import or cloud results can be loaded in the Import & Cloud DB module.",
            ))
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !locked && self.board_mode != BoardMode::Play,
                    secondary_button(i18n::t("走棋模式", "Play mode"), 96.0),
                )
                .clicked()
            {
                self.apply_board_action(BoardAction::ModePlay);
            }
            if ui
                .add_enabled(
                    !locked && self.board_mode != BoardMode::Edit,
                    secondary_button(i18n::t("摆棋模式", "Edit mode"), 96.0),
                )
                .clicked()
            {
                self.apply_board_action(BoardAction::ModeEdit);
            }
            if ui
                .add_enabled(!locked, secondary_button(i18n::t("撤销", "Undo"), 66.0))
                .clicked()
            {
                self.apply_board_action(BoardAction::Undo);
            }
            if ui
                .add_enabled(!locked, secondary_button(i18n::t("重置", "Reset"), 66.0))
                .clicked()
            {
                self.apply_board_action(BoardAction::Reset);
            }
        });
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !locked,
                    primary_button(i18n::t("设为对战起始局面", "Use as start position"), 148.0),
                )
                .clicked()
            {
                self.apply_board_action(BoardAction::SetStart);
            }
            if ui
                .add_enabled(
                    !locked && self.config.game.initial_fen.is_some(),
                    secondary_button(i18n::t("清除自定义起始", "Clear custom start"), 124.0),
                )
                .clicked()
            {
                self.apply_board_action(BoardAction::ClearStart);
            }
        });
        ui.add_space(6.0);
        let fen = self.board_position.to_fen();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(i18n::t("当前 FEN", "Current FEN"))
                    .size(11.0)
                    .color(p.muted),
            );
            if ui.small_button(i18n::t("复制", "Copy")).clicked() {
                ui.ctx().copy_text(fen.clone());
            }
        });
        let mut shown = fen.clone();
        ui.add(
            egui::TextEdit::multiline(&mut shown)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .interactive(false),
        );
        if let Some(message) = &self.board_message {
            ui.add_space(3.0);
            ui.add(egui::Label::new(RichText::new(message).size(11.0).color(p.text_soft)).wrap());
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(i18n::pick(
                format!(
                    "配置中的对战起始局面：{}",
                    self.config
                        .game
                        .initial_fen
                        .as_deref()
                        .unwrap_or("标准初始局面")
                ),
                format!(
                    "Configured starting position: {}",
                    self.config
                        .game
                        .initial_fen
                        .as_deref()
                        .unwrap_or("standard initial position")
                ),
            ))
            .size(10.5)
            .color(p.faint),
        );
    }

    fn menu_match(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let locked = self.is_locked();
        let mut game = self.config.game.clone();
        let mut changed = false;
        let mut rule_changed = false;
        ui.add_enabled_ui(!locked, |ui| {
            settings_section(ui, i18n::t("赛制", "Match format"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    field_label(ui, i18n::t("总盘数", "Games"), |ui| {
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.total_games)
                                    .range(1..=100_000)
                                    .speed(1.0),
                            )
                            .on_hover_text(i18n::t(
                                "所有已选引擎合计恰好进行这么多盘（启用联赛时由赛制自动计算）",
                                "Play exactly this many games across all selected engines (computed automatically in league mode)",
                            ))
                            .changed();
                    });
                    field_label(ui, i18n::t("并行盘数", "Parallel games"), |ui| {
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.parallel_games)
                                    .range(1..=8)
                                    .speed(1.0),
                            )
                            .on_hover_text(i18n::t(
                                "1 = 顺序对弈。2～8 = 同时进行这么多盘（同样适用于联赛和两引擎对战）；任何一盘结束后立即开始赛程里的下一盘，成绩按赛程顺序统一记分、显示进度。SPRT 在按顺序提交后判定。",
                                "1 = sequential. 2–8 = run this many games simultaneously in each batch (for both leagues and two-engine matches). A batch is committed to the scoreboard in schedule order after every game finishes. SPRT is evaluated after the whole batch.",
                            ))
                            .changed();
                    });
                    field_label(ui, i18n::t("循环棋规", "Rule set"), |ui| {
                        let previous = game.rule;
                        egui::ComboBox::from_id_salt("menu_rule_combo")
                            .selected_text(i18n::rule_label(game.rule))
                            .width(168.0)
                            .show_ui(ui, |ui| {
                                for rule in RuleSet::all() {
                                    ui.selectable_value(
                                        &mut game.rule,
                                        rule,
                                        i18n::rule_label(rule),
                                    )
                                    .on_hover_text(i18n::rule_summary(rule));
                                }
                            });
                        rule_changed |= previous != game.rule;
                        changed |= previous != game.rule;
                    });
                });
            });

            settings_section(ui, i18n::t("开局方式", "Opening"), |ui| {
                let previous_mode = game.opening.mode;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t("模式", "Mode"))
                            .size(11.0)
                            .color(p.muted),
                    );
                    for (mode, zh, en) in [
                        (
                            crate::opening::OpeningMode::Off,
                            "关闭（初始局面）",
                            "Off (initial position)",
                        ),
                        (
                            crate::opening::OpeningMode::Book,
                            "开局库",
                            "Opening book",
                        ),
                        (
                            crate::opening::OpeningMode::Random,
                            "随机开局",
                            "Random opening",
                        ),
                    ] {
                        ui.selectable_value(&mut game.opening.mode, mode, i18n::t(zh, en));
                    }
                });
                changed |= previous_mode != game.opening.mode;
                match game.opening.mode {
                    crate::opening::OpeningMode::Off => {
                        ui.label(
                            RichText::new(i18n::t(
                                "每盘从自定义起始 FEN；未设置时从标准初始局面开始。",
                                "Start every game from the custom FEN, or the standard position when unset.",
                            ))
                            .size(10.5)
                            .color(p.muted),
                        );
                    }
                    crate::opening::OpeningMode::Book => {
                        ui.horizontal_wrapped(|ui| {
                            field_label(ui, i18n::t("开局库文件", "Book file"), |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(
                                        game.opening.book_path.get_or_insert_with(String::new),
                                    )
                                    .desired_width(300.0)
                                    .hint_text(i18n::t(
                                        "XQB / OBK / 文本 FEN·moves；相对配置目录",
                                        "XQB / OBK / text FEN or moves; relative to config dir",
                                    )),
                                )
                                .on_hover_text(i18n::t(
                                    "文本：每行一个 FEN（可带 # 名称）或 moves h2e2 h9g7 ...；XQB：标准 SQLite book 表（完整局面键）；OBK：bhobk 表（按 Zobrist 从起始局面遍历，仅支持未加密 vmove）",
                                    "Text: one FEN per line (optional # name) or moves h2e2 h9g7 ...; XQB: standard SQLite book table (full position keys); OBK: bhobk table (traversed from the start position via Zobrist; unencrypted vmove only)",
                                ));
                            });
                            if ui.small_button(i18n::t("选择…", "Choose…")).clicked() {
                                if let Some(path) = super::super::platform::pick_opening_book_file() {
                                    game.opening.book_path =
                                        Some(path.to_string_lossy().into_owned());
                                    changed = true;
                                }
                            }
                        });
                        if game.opening.book_path.as_deref().map(str::trim).unwrap_or("").is_empty() {
                            ui.label(
                                RichText::new(i18n::t(
                                    "请选择或填写开局库文本文件，否则开始对战时会被校验拦下。",
                                    "Choose or enter a book file; otherwise validation blocks the start.",
                                ))
                                .size(10.5)
                                .color(p.amber),
                            );
                        }
                    }
                    crate::opening::OpeningMode::Random => {
                        ui.horizontal_wrapped(|ui| {
                            field_label(ui, i18n::t("随机半回合数", "Random plies"), |ui| {
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut game.opening.random_plies)
                                            .range(1..=40)
                                            .speed(1.0),
                                    )
                                    .changed();
                            });
                            field_label(ui, i18n::t("种子", "Seed"), |ui| {
                                changed |= ui
                                    .add(egui::DragValue::new(&mut game.opening.seed).speed(1.0))
                                    .changed();
                            });
                        });
                    }
                }
                if game.opening.mode == crate::opening::OpeningMode::Book {
                    ui.horizontal_wrapped(|ui| {
                        field_label(ui, i18n::t("种子", "Seed"), |ui| {
                            changed |= ui
                                .add(egui::DragValue::new(&mut game.opening.seed).speed(1.0))
                                .changed();
                        });
                    });
                }
                ui.label(
                    RichText::new(i18n::t(
                        "顺序模式按盘号确定性抽取；并行批次内统一开局或统一随机种子（按批首盘号抽取），同配置可复现、续赛一致；修改后下一场对战生效。",
                        "Sequential games are deterministic per game number; a parallel batch shares one opening or random seed (drawn from the batch's first game number). Reproducible by config and stable across resume; changes apply to the next match.",
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
            });

            settings_section(ui, i18n::t("时间控制", "Time control"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    field_label(ui, i18n::t("局时（秒 / 方）", "Base time (s)"), |ui| {
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.game_time_sec)
                                    .range(1..=86_400)
                                    .speed(5.0),
                            )
                            .on_hover_text(i18n::t("每方初始思考时间", "Initial clock per side"))
                            .changed();
                    });
                    field_label(ui, i18n::t("每步加秒", "Increment (s)"), |ui| {
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.increment_sec)
                                    .range(0..=3_600)
                                    .speed(1.0),
                            )
                            .on_hover_text(i18n::t(
                                "每走完一步，给走子方加回的时间",
                                "Seconds added to the mover's clock after each move",
                            ))
                            .changed();
                    });
                    field_label(ui, i18n::t("步时上限（秒）", "Move time (s)"), |ui| {
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.move_time_sec)
                                    .range(0..=86_400)
                                    .speed(1.0),
                            )
                            .on_hover_text(i18n::t(
                                "单步硬上限；0 表示不额外限制，只受局时约束",
                                "Per-move hard limit; 0 = no extra limit, clock only",
                            ))
                            .changed();
                    });
                });
            });

            settings_section(ui, i18n::t("对局选项", "Game options"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui
                        .checkbox(&mut game.ponder, i18n::t("后台思考", "Ponder"))
                        .on_hover_text(i18n::t(
                            "完整的 UCI 后台思考流程：预测对手应着、命中后继算、预测错误则停止重算",
                            "Full UCI pondering: predict the reply, continue on ponderhit, stop and restart if wrong",
                        ))
                        .changed();
                    ui.add_space(12.0);
                    changed |= ui
                        .checkbox(
                            &mut game.swap_colors_each_game,
                            i18n::t("每局交换红黑方", "Swap colors each game"),
                        )
                        .on_hover_text(i18n::t(
                            "同一对引擎再次相遇时交换先后手（两引擎时即每局交换）。关闭后始终由选中顺序靠前者执红",
                            "Swap sides whenever the same pair meets again (every game with two engines). When off, the first selected engine always plays Red.",
                        ))
                        .changed();
                    ui.add_space(12.0);
                    changed |= ui
                        .checkbox(
                            &mut game.engine_logs,
                            i18n::t("记录引擎日志", "Record engine logs"),
                        )
                        .on_hover_text(i18n::t(
                            "开启（默认）：每盘每个引擎的原始通信写入 输出目录/logs，异常时写 logs/crashes 崩溃诊断。关闭：新对局不产生任何引擎日志或诊断文件。",
                            "On (default): raw per-engine communication goes to <output>/logs and failures write crash reports to logs/crashes. Off: new games create no engine logs or crash-report files.",
                        ))
                        .changed();
                    ui.add_space(12.0);
                    changed |= ui
                        .checkbox(
                            &mut game.force_change_move,
                            i18n::t(
                                "若犯规则强行变招",
                                "Force a different move on rule violation",
                            ),
                        )
                        .on_hover_text(i18n::t(
                            "开启后：长将 / 长捉等循环违例不直接判负，而是拒绝该着并让犯例方另选合法着法（通过 go searchmoves 限制；不支持该参数的 UCCI 引擎仍按原规则判负）。关闭（默认）：按棋规直接判负。",
                            "On: a repetition violation (perpetual check / chase) is not an immediate loss; the move is rejected and the same side must choose another legal move (restricted via go searchmoves; UCCI engines without searchmoves support fall back to the normal loss). Off (default): adjudicate the loss immediately.",
                        ))
                        .changed();
                });
            });
        });
        ui.add_space(2.0);
        egui::Frame::new()
            .fill(p.panel_alt)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(i18n::t("当前棋规说明", "Current rule summary"))
                        .size(11.0)
                        .strong()
                        .color(p.muted),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::rule_summary(game.rule))
                            .size(11.5)
                            .color(p.text_soft),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(i18n::t(
                        "所有规则均为可程序化简化版本：共同处理将死/困毙、60 回合自然限着、无进攻子力和安全步数上限。实际裁决由本软件独立完成。",
                        "All rule sets are deterministic simplified versions covering mate/stalemate, the 60-move rule, no attacking material and a safety ply limit. EnginePK adjudicates independently of engine preferences.",
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
            });
        if locked {
            ui.add_space(4.0);
            ui.label(
                RichText::new(i18n::t(
                    "对局进行中，对战设置已锁定；可先停止或等待结束。",
                    "Match settings are locked while a match is running. Stop it or wait for it to finish.",
                ))
                .size(11.0)
                .color(p.amber),
            );
        }
        if changed {
            self.config.game = game;
            self.dirty = true;
        }
        if rule_changed && !locked {
            let synced = crate::config::sync_rule_options(&mut self.config);
            if !synced.is_empty() {
                self.dirty = true;
                self.set_notice(
                    i18n::pick(
                        format!(
                            "已按「{}」自动设置引擎规则选项：{}",
                            i18n::rule_short(self.config.game.rule),
                            rule_sync_summary(&synced)
                        ),
                        format!(
                            "Auto-selected engine rule options for {}: {}",
                            i18n::rule_short(self.config.game.rule),
                            rule_sync_summary(&synced)
                        ),
                    ),
                    false,
                );
            }
        }
    }

    /// 顶部“联赛”设置选项卡：联赛编排立即生效（无需再点“应用”）。
    fn menu_league(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let locked = self.is_locked();
        let mut league = self.config.game.league.clone();
        let mut parallel = self.config.game.parallel_games;
        let mut changed = false;
        let mut start = false;
        let count = self.config.selected.len();
        let legs_label = |legs: u32| -> String {
            match legs {
                1 => i18n::t(
                    "单循环（每对 1 盘）",
                    "Single round robin (1 game per pair)",
                )
                .into(),
                2 => i18n::t(
                    "双循环（每对 2 盘）",
                    "Double round robin (2 games per pair)",
                )
                .into(),
                3 => i18n::t(
                    "三循环（每对 3 盘）",
                    "Triple round robin (3 games per pair)",
                )
                .into(),
                4 => i18n::t(
                    "四循环（每对 4 盘）",
                    "Quadruple round robin (4 games per pair)",
                )
                .into(),
                other => format!("{other} 次循环"),
            }
        };
        ui.add_enabled_ui(!locked, |ui| {
            settings_section(ui, i18n::t("赛事编排", "League scheduling"), |ui| {
                changed |= ui
                    .checkbox(
                        &mut league.enabled,
                        i18n::t(
                            "启用联赛轮转编排（圆桌轮转）",
                            "Enable round-robin league scheduling",
                        ),
                    )
                    .on_hover_text(i18n::t(
                        "点击后立即生效：选中的引擎按圆桌轮转分组，总盘数自动改为 循环次数 × 组合数；每位棋手每轮至多一盘。",
                        "Applies immediately: selected engines are grouped by circle-method rounds; total games becomes legs × pairs, and each engine plays at most once per round.",
                    ))
                    .changed();
                if league.enabled {
                    ui.add_space(5.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        field_label(ui, i18n::t("联赛名称", "League name"), |ui| {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut league.name)
                                        .desired_width(180.0)
                                        .hint_text(i18n::t("例如：春季联赛", "e.g. Spring League")),
                                )
                                .changed();
                        });
                        field_label(ui, i18n::t("赛制", "Format"), |ui| {
                            let before = league.legs;
                            egui::ComboBox::from_id_salt("top_menu_league_legs")
                                .selected_text(legs_label(league.legs))
                                .width(195.0)
                                .show_ui(ui, |ui| {
                                    for legs in 1..=4 {
                                        ui.selectable_value(
                                            &mut league.legs,
                                            legs,
                                            legs_label(legs),
                                        );
                                    }
                                });
                            changed |= before != league.legs;
                        });
                        field_label(ui, i18n::t("同时对局", "Parallel"), |ui| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut parallel)
                                        .range(1..=8)
                                        .speed(1.0),
                                )
                                .on_hover_text(i18n::t(
                                    "同时进行 1～8 盘；一盘结束立即补下一盘，成绩按赛程顺序统一记分。",
                                    "Run 1–8 games per batch; the batch is committed in schedule order.",
                                ))
                                .changed();
                        });
                    });
                    if count >= 2 {
                        let rounds = {
                            let per_leg = if count % 2 == 0 {
                                count as u32 - 1
                            } else {
                                count as u32
                            };
                            per_leg * league.legs
                        };
                        match league.validate().and_then(|_| league.total_games(count)) {
                            Ok(expected) => {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!(
                                            "已启用：{count} 位棋手 · {rounds} 轮 · 共 {expected} 场 · 并行 {parallel} 盘（总盘数将自动设为 {expected}）"
                                        ),
                                        format!(
                                            "Enabled: {count} players · {rounds} rounds · {expected} games · {parallel} per batch (total games set to {expected})"
                                        ),
                                    ))
                                    .size(11.0)
                                    .color(p.text_soft),
                                );
                                ui.add_space(6.0);
                                if ui
                                    .add_enabled(
                                        !locked,
                                        primary_button(
                                            i18n::t("开始联赛", "Start league"),
                                            118.0,
                                        ),
                                    )
                                    .on_hover_text(i18n::t(
                                        "按当前设置开始对战；顶部“开始对战”效果相同",
                                        "Start with these settings (same as Start Match at the top)",
                                    ))
                                    .clicked()
                                {
                                    start = true;
                                }
                            }
                            Err(error) => {
                                ui.label(
                                    RichText::new(format!(
                                        "{}：{error}",
                                        i18n::t("无法启用联赛", "Cannot enable league")
                                    ))
                                    .size(11.0)
                                    .color(p.amber),
                                );
                            }
                        }
                    } else {
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(i18n::t(
                                "启用已记录，但还需要在左侧“引擎管理与参数”中勾选至少两个引擎才能开赛。",
                                "Enabled, but select at least two engines under Engines & Parameters before starting.",
                            ))
                            .size(11.0)
                            .color(p.amber),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new(i18n::t(
                            "关闭时使用“对战”设置里的总盘数与自定义循环；勾选上方开关即立即切换为联赛轮转编排。",
                            "When off, the custom total and schedule from Match settings are used. Tick the switch above to switch immediately to round-robin league scheduling.",
                        ))
                        .size(10.8)
                        .color(p.muted),
                    );
                }
            });
            ui.label(
                RichText::new(i18n::t(
                    "启用后不需要再点“应用”：本设置立即写入配置。积分榜、对战关系图与分轮赛程仍在主区域的“引擎联赛”模块查看。",
                    "No extra Apply step: enabling writes the configuration immediately. Standings, the match graph and fixtures remain in the main Engine League module.",
                ))
                .size(10.5)
                .color(p.faint),
            );
        });
        if locked {
            ui.add_space(6.0);
            ui.label(
                RichText::new(i18n::t(
                    "对局进行中，联赛编排设置已锁定。",
                    "League scheduling is locked while a match is running.",
                ))
                .size(11.0)
                .color(p.amber),
            );
        }
        if changed {
            self.config.game.league = league.clone();
            self.config.game.parallel_games = parallel;
            if league.enabled {
                if let Ok(expected) = league.total_games(count) {
                    self.config.game.total_games = expected;
                }
            }
            self.match_schedule.clear();
            self.dirty = true;
            if league.enabled && count < 2 {
                self.set_notice("已启用联赛编排：请先勾选至少两个引擎，再开始联赛。", false);
            } else if league.enabled {
                self.set_notice(
                    format!(
                        "联赛编排已启用并生效：{} 位棋手，循环 {} 次，总盘数已自动设为 {}。",
                        count, league.legs, self.config.game.total_games
                    ),
                    false,
                );
            } else {
                self.set_notice("联赛编排已关闭：使用自定义总盘数循环赛。", false);
            }
        }
        if start && league.enabled && count >= 2 && league.validate().is_ok() {
            self.config.game.league = league;
            self.config.game.parallel_games = parallel;
            if let Ok(expected) = self.config.game.league.total_games(count) {
                self.config.game.total_games = expected;
            }
            self.open_menu = None;
            self.start_match();
        }
    }

    /// 返回 (文本是否被编辑, 是否点了“选择…”)。
    /// 文本编辑同样要算作 changed，否则每帧从 config 克隆出来的临时值会把输入丢掉。
    fn dir_picker_row(ui: &mut Ui, label: &str, value: &mut String) -> (bool, bool) {
        let mut clicked = false;
        let mut edited = false;
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(88.0, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(RichText::new(label).size(11.5).color(theme::p().muted));
                },
            );
            edited |= ui
                .add(
                    egui::TextEdit::singleline(value)
                        .desired_width(430.0)
                        .hint_text(i18n::t(
                            "输出文件夹（相对 config.json 所在目录）",
                            "Output folder (relative to config.json)",
                        )),
                )
                .changed();
            if ui
                .add(secondary_button(i18n::t("选择…", "Choose…"), 68.0))
                .clicked()
            {
                clicked = true;
            }
        });
        (edited, clicked)
    }

    fn menu_records(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let locked = self.is_locked();
        let mut game = self.config.game.clone();
        let mut changed = false;
        let mut choose: Option<usize> = None;
        ui.label(
            RichText::new(i18n::t(
                "红胜、黑胜、和棋分别写入你指定的三个文件夹；每盘可同时导出多种格式。",
                "Red wins, Black wins and draws each go to a folder you choose; every game can export several formats.",
            ))
                .size(11.5)
                .color(p.muted),
        );
        ui.add_space(6.0);
        ui.add_enabled_ui(!locked, |ui| {
            let (edited, picked) = Self::dir_picker_row(
                ui,
                i18n::t("红胜文件夹", "Red-win folder"),
                &mut game.record_dirs.red_win,
            );
            changed |= edited;
            if picked {
                choose = Some(0);
            }
            let (edited, picked) = Self::dir_picker_row(
                ui,
                i18n::t("黑胜文件夹", "Black-win folder"),
                &mut game.record_dirs.black_win,
            );
            changed |= edited;
            if picked {
                choose = Some(1);
            }
            let (edited, picked) = Self::dir_picker_row(
                ui,
                i18n::t("和棋文件夹", "Draw folder"),
                &mut game.record_dirs.draw,
            );
            changed |= edited;
            if picked {
                choose = Some(2);
            }
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(
                    RichText::new(i18n::t("导出格式", "Formats"))
                        .size(11.5)
                        .color(p.muted),
                );
                for format in RecordFormat::all() {
                    let mut checked = game.record_formats.contains(&format);
                    let short = match format {
                        RecordFormat::Pgn => "PGN",
                        RecordFormat::Txt => "TXT",
                        RecordFormat::Json => "JSON",
                    };
                    if ui
                        .checkbox(&mut checked, short)
                        .on_hover_text(format.label_zh())
                        .changed()
                    {
                        if checked {
                            if !game.record_formats.contains(&format) {
                                game.record_formats.push(format);
                            }
                        } else {
                            game.record_formats.retain(|item| *item != format);
                        }
                        game.record_formats.sort();
                        changed = true;
                    }
                }
                ui.add_space(6.0);
                changed |= ui
                    .checkbox(
                        &mut game.record_draws,
                        i18n::t("保存和棋棋谱", "Save draw records"),
                    )
                    .on_hover_text(i18n::t(
                        "默认开启：和棋也按格式写入和棋文件夹；关闭后只计统计",
                        "On by default: draws are written to the draw folder like decisive games; off = statistics only",
                    ))
                    .changed();
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(i18n::t(
                "PGN：ICCS 坐标 + 中文注释；TXT：中文纵线记谱、可直接阅读；JSON：含逐着 ICCS、中文记谱、FEN 与结果的结构化数据。",
                "PGN: ICCS moves plus Chinese annotations; TXT: readable Chinese notation; JSON: structured per-move ICCS, Chinese notation, FEN and result.",
            ))
            .size(10.8)
            .color(p.muted),
        );
        if let Some(index) = choose {
            let current = match index {
                0 => game.record_dirs.red_win.clone(),
                1 => game.record_dirs.black_win.clone(),
                _ => game.record_dirs.draw.clone(),
            };
            if let Some(path) = pick_record_folder(&current) {
                let path = path.to_string_lossy().into_owned();
                match index {
                    0 => game.record_dirs.red_win = path,
                    1 => game.record_dirs.black_win = path,
                    _ => game.record_dirs.draw = path,
                }
                changed = true;
            }
        }
        if changed {
            self.config.game = game;
            self.dirty = true;
        }
    }

    fn menu_theme(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut theme_name = self.config.ui.theme.clone();
        let mut density = self.config.ui.density.clone();
        let mut changed = false;
        for (id, label, description) in theme::THEMES {
            let selected = theme_name == id;
            let pal = theme::palette(id);
            let response = egui::Frame::new()
                .fill(if selected {
                    p.card_selected
                } else {
                    p.panel_alt
                })
                .stroke(Stroke::new(
                    if selected { 1.5_f32 } else { 1.0_f32 },
                    if selected { p.jade } else { p.border },
                ))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        for color in [pal.bg, pal.jade, pal.amber, pal.red_soft, pal.text] {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 7.5, color);
                            ui.painter().circle_stroke(
                                rect.center(),
                                7.5,
                                Stroke::new(1.0_f32, p.border_hi),
                            );
                        }
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            let (label, description) = match id {
                                "ink" => (
                                    i18n::t("石墨", "Graphite"),
                                    i18n::t(
                                        "中性深灰 · 蓝灰强调",
                                        "Neutral dark grey · slate-blue accent",
                                    ),
                                ),
                                "midnight" => (
                                    i18n::t("夜蓝", "Midnight"),
                                    i18n::t(
                                        "冷灰蓝底 · 钢蓝强调",
                                        "Cool blue-grey · steel-blue accent",
                                    ),
                                ),
                                "cinnabar" => (
                                    i18n::t("暖褐", "Warm Umber"),
                                    i18n::t("暖灰底 · 铜色强调", "Warm grey · muted copper accent"),
                                ),
                                "paper" => (
                                    i18n::t("浅色", "Light"),
                                    i18n::t("浅灰底 · 深蓝强调", "Light grey · deep-blue accent"),
                                ),
                                _ => (label, description),
                            };
                            ui.label(RichText::new(label).size(13.0).strong().color(p.text));
                            ui.label(RichText::new(description).size(10.8).color(p.muted));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if selected {
                                ui.label(
                                    RichText::new(i18n::t("当前", "Current"))
                                        .size(11.0)
                                        .color(p.jade),
                                );
                            }
                        });
                    });
                })
                .response;
            let response = ui.interact(
                response.rect,
                ui.id().with(("enginepk_theme_card", id)),
                Sense::click(),
            );
            if response.clicked() && theme_name != id {
                theme_name = id.to_string();
                changed = true;
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(i18n::t("界面密度 / 样式", "Density / style"))
                    .size(11.5)
                    .color(p.muted),
            );
            changed |= ui
                .selectable_value(
                    &mut density,
                    "comfortable".into(),
                    i18n::t("舒适", "Comfortable"),
                )
                .changed();
            changed |= ui
                .selectable_value(&mut density, "compact".into(), i18n::t("紧凑", "Compact"))
                .changed();
        });
        ui.label(
            RichText::new(i18n::t(
                "颜色主题与密度即时生效并保存；四套主题均为低饱和中性色，强调色只用于主要操作与状态。",
                "Theme and density apply immediately and are saved. All four themes use low-saturation neutrals with accents reserved for primary actions and state.",
            ))
            .size(10.8)
            .color(p.muted),
        );
        if changed {
            self.config.ui.theme = theme_name;
            self.config.ui.density = density;
            theme::apply_theme(&self.ctx, &self.config.ui.theme, &self.config.ui.density);
            self.dirty = true;
        }
    }

    fn menu_system(&mut self, ui: &mut Ui) {
        let p = theme::p();
        ui.label(
            RichText::new(i18n::t(
                "界面语言 / Interface language",
                "Interface language / 界面语言",
            ))
            .size(11.5)
            .strong()
            .color(p.text_soft),
        );
        ui.horizontal_wrapped(|ui| {
            let mut language = self.config.ui.language.clone();
            for (code, label) in i18n::LANGUAGES {
                ui.selectable_value(&mut language, code.to_string(), label);
            }
            if language != self.config.ui.language {
                self.config.ui.language = language;
                i18n::set_language(&self.config.ui.language);
                self.dirty = true;
                self.set_notice(
                    i18n::t("界面语言已切换。", "Interface language changed."),
                    false,
                );
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(
            RichText::new(i18n::t(
                "控制 EnginePK 运行期间的系统行为。此处的设置会保存到 config.json 的 ui 配置。",
                "System behavior while EnginePK is running. These settings are saved in config.json under ui.",
            ))
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(8.0);
        let mut prevent = self.config.ui.prevent_sleep;
        let changed = ui
            .checkbox(
                &mut prevent,
                i18n::t("阻止设备睡眠", "Prevent device sleep"),
            )
            .on_hover_text(i18n::t(
                "开启后，EnginePK 运行期间阻止系统因空闲自动睡眠；退出程序或在菜单关闭本项即恢复",
                "While EnginePK is running, prevent idle system sleep. Turning this off or exiting restores your power settings.",
            ))
            .changed();
        ui.add_space(4.0);
        ui.label(
            RichText::new(if self.sleep_guard.is_active() {
                i18n::t(
                    "当前状态：已启用（窗口运行期间生效）",
                    "Status: enabled (active while this window is open)",
                )
            } else {
                i18n::t("当前状态：未启用", "Status: disabled")
            })
            .size(11.0)
            .color(if self.sleep_guard.is_active() {
                p.jade
            } else {
                p.muted
            }),
        );
        if changed {
            match self.sleep_guard.set(prevent) {
                Ok(()) => {
                    self.config.ui.prevent_sleep = prevent;
                    self.dirty = true;
                    self.set_notice(
                        if prevent {
                            i18n::t(
                                "已开启“阻止设备睡眠”：EnginePK 运行期间系统不会因空闲自动睡眠。",
                                "Prevent device sleep is on: the system will not idle-sleep while EnginePK runs.",
                            )
                        } else {
                            i18n::t(
                                "已关闭“阻止设备睡眠”，系统恢复原来的空闲睡眠策略。",
                                "Prevent device sleep is off; your normal idle-sleep policy is restored.",
                            )
                        },
                        false,
                    );
                }
                Err(error) => {
                    self.config.ui.prevent_sleep = false;
                    let _ = self.sleep_guard.set(false);
                    self.set_notice(format!("{error}；“阻止设备睡眠”未启用。"), true);
                }
            }
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(i18n::t(
                "实现：Windows 使用 SetThreadExecutionState；macOS 使用 caffeinate；Linux 使用 systemd-inhibit。\n不会阻止手动睡眠，也不强制关闭显示器。本选项只在 EnginePK 运行期间生效。",
                "Implementation: SetThreadExecutionState on Windows, caffeinate on macOS, systemd-inhibit on Linux.\nIt never blocks manual sleep or forces the display off, and only applies while EnginePK is running.",
            ))
            .size(10.8)
            .color(p.muted),
        );
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        self.about_and_update_section(ui);
    }

    /// “系统”菜单底部：当前版本显示 + GitHub Releases 检查更新。
    /// 更新请求在后台线程发往 api.github.com（不阻塞 UI）；只查询与展示，不自动下载/安装。
    fn about_and_update_section(&mut self, ui: &mut Ui) {
        let p = theme::p();
        ui.horizontal(|ui| {
            let (brand_rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            ui.painter().image(
                self.icon_texture.id(),
                brand_rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(i18n::t("关于与更新", "About & Updates"))
                        .size(11.5)
                        .strong()
                        .color(p.text_soft),
                );
                ui.label(
                    RichText::new(i18n::t("EnginePK · 机斗", "EnginePK"))
                        .size(11.5)
                        .strong()
                        .color(p.text),
                );
            });
        });
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(i18n::pick(
                    format!("EnginePK 当前版本 v{}", crate::update::CURRENT_VERSION),
                    format!("EnginePK version v{}", crate::update::CURRENT_VERSION),
                ))
                .size(11.5)
                .strong()
                .color(p.text),
            );
            ui.label(
                RichText::new(crate::update::REPO_URL)
                    .size(10.5)
                    .color(p.muted),
            );
            if ui
                .small_button(i18n::t("复制仓库链接", "Copy repo link"))
                .clicked()
            {
                ui.ctx().copy_text(crate::update::REPO_URL.to_string());
                self.set_notice(
                    i18n::t(
                        "已复制 GitHub 仓库链接。",
                        "Repository link copied to the clipboard.",
                    ),
                    false,
                );
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.update_checking,
                    secondary_button(i18n::t("检查更新", "Check for updates"), 96.0),
                )
                .on_hover_text(i18n::t(
                    "从 GitHub Releases 获取 EnginePK 的最新发布，并与当前版本比较",
                    "Fetch the latest EnginePK release from GitHub Releases and compare it with this version",
                ))
                .clicked()
            {
                self.start_update_check();
            }
            if self.update_checking {
                ui.add(egui::Spinner::new().size(12.0).color(p.jade));
                ui.label(
                    RichText::new(i18n::t(
                        "正在从 GitHub Releases 获取最新版本…",
                        "Checking GitHub Releases…",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
            } else if self.update_result.is_none() {
                ui.label(
                    RichText::new(i18n::t(
                        "尚未检查更新。",
                        "Not checked yet.",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
            }
        });
        match self.update_result.clone() {
            Some(Ok(info)) if info.update_available => {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(i18n::pick(
                        format!(
                            "发现新版本 {}（当前 v{}）",
                            info.latest_tag, info.current_version
                        ),
                        format!(
                            "New version {} available (current v{})",
                            info.latest_tag, info.current_version
                        ),
                    ))
                    .size(12.0)
                    .strong()
                    .color(p.jade),
                );
                if !info.published_at.trim().is_empty() {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("发布时间：{}", info.published_at),
                            format!("Published: {}", info.published_at),
                        ))
                        .size(10.5)
                        .color(p.muted),
                    );
                }
                if !info.notes.trim().is_empty() {
                    let excerpt = info.notes.lines().take(6).collect::<Vec<_>>().join("\n");
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&excerpt, 420))
                                .size(10.8)
                                .color(p.text_soft),
                        )
                        .wrap(),
                    );
                }
                let download = info.download_url.clone();
                let target_download = download.clone().unwrap_or_else(|| info.release_url.clone());
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(primary_button(
                            if download.is_some() {
                                i18n::t("下载新版本", "Download")
                            } else {
                                i18n::t("打开发布页面", "Open release page")
                            },
                            108.0,
                        ))
                        .on_hover_text(&target_download)
                        .clicked()
                    {
                        self.open_external_url(&target_download);
                    }
                    if download.is_some()
                        && ui
                            .add(secondary_button(
                                i18n::t("打开发布页面", "Release page"),
                                100.0,
                            ))
                            .clicked()
                    {
                        self.open_external_url(&info.release_url);
                    }
                    if ui
                        .add(secondary_button(i18n::t("复制下载链接", "Copy link"), 96.0))
                        .clicked()
                    {
                        ui.ctx().copy_text(target_download.clone());
                        self.set_notice(
                            i18n::t(
                                "已复制新版本下载链接。",
                                "Download link copied to the clipboard.",
                            ),
                            false,
                        );
                    }
                });
            }
            Some(Ok(info)) => {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(i18n::pick(
                        format!(
                            "已是最新版本（当前 v{}；GitHub 最新发布 {}）",
                            info.current_version, info.latest_tag
                        ),
                        format!(
                            "You're up to date (current v{}; latest release {})",
                            info.current_version, info.latest_tag
                        ),
                    ))
                    .size(11.5)
                    .color(p.jade),
                );
                if ui
                    .small_button(i18n::t("打开 Releases 页面", "Open releases page"))
                    .clicked()
                {
                    self.open_external_url(&info.release_url);
                }
            }
            Some(Err(error)) => {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::pick(
                            format!("检查更新失败：{error}"),
                            format!("Update check failed: {error}"),
                        ))
                        .size(11.0)
                        .color(p.red_soft),
                    )
                    .wrap(),
                );
                ui.label(
                    RichText::new(i18n::t(
                        "可稍后重试，或直接打开 GitHub Releases 页面手动查看。",
                        "Try again later, or open the GitHub Releases page manually.",
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
            }
            None => {}
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(i18n::t(
                "检查更新通过 GitHub Releases API（api.github.com）获取最新正式发布；只查询，不会自动下载或安装。",
                "Update checks query the GitHub Releases API (api.github.com) for the latest stable release; nothing is downloaded or installed automatically.",
            ))
            .size(10.2)
            .color(p.faint),
        );
    }

    fn menu_modules(&mut self, ui: &mut Ui) {
        let p = theme::p();
        ui.label(
            RichText::new(i18n::t(
                "每个模块都可单独开启，并选择放在左侧栏、主区域或右侧栏；调整即时生效并写入配置。",
                "Each module can be enabled separately and placed in the left sidebar, main area or right sidebar. Changes apply immediately and are saved.",
            ))
            .size(11.5)
            .color(p.muted),
        );
        ui.add_space(6.0);
        let mut changed = false;
        let mut reset = false;
        for index in 0..self.config.ui.modules.len() {
            let id = self.config.ui.modules[index].id.clone();
            ui.horizontal(|ui| {
                let pref = &mut self.config.ui.modules[index];
                changed |= ui
                    .checkbox(&mut pref.enabled, i18n::module_label(&id))
                    .changed();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let previous = pref.zone;
                    egui::ComboBox::from_id_salt(("module_zone", &id))
                        .selected_text(zone_label(previous))
                        .width(86.0)
                        .show_ui(ui, |ui| {
                            for zone in [ModuleZone::Left, ModuleZone::Main, ModuleZone::Right] {
                                ui.selectable_value(&mut pref.zone, zone, zone_label(zone));
                            }
                        });
                    changed |= previous != pref.zone;
                    ui.label(
                        RichText::new(i18n::t("位置", "Placement"))
                            .size(10.5)
                            .color(p.muted),
                    );
                });
            });
            if index + 1 < self.config.ui.modules.len() {
                ui.separator();
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add(secondary_button(
                    i18n::t("恢复默认布局", "Reset default layout"),
                    124.0,
                ))
                .clicked()
            {
                reset = true;
            }
            ui.label(
                RichText::new(i18n::t(
                    "提示：关闭全部模块后仍可通过左上角菜单操作。",
                    "Tip: all settings remain available from the top menus even if every module is disabled.",
                ))
                    .size(10.8)
                    .color(p.muted),
            );
        });
        if reset {
            self.config.ui.modules = crate::config::default_module_prefs();
            changed = true;
        }
        if changed {
            self.dirty = true;
        }
    }

    // ───────────────────────── 模块渲染与区域 ─────────────────────────

    pub(super) fn render_side_zone(&mut self, ui: &mut Ui, zone: ModuleZone) {
        let ids: Vec<String> = self
            .config
            .ui
            .modules
            .iter()
            .filter(|pref| pref.enabled && pref.zone == zone)
            .map(|pref| pref.id.clone())
            .collect();
        let zone_name = zone_label(zone);
        ScrollArea::vertical()
            .id_salt(("enginepk_zone_scroll", zone_name))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ids.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(36.0);
                        ui.label(
                            RichText::new(i18n::pick(
                                format!("{zone_name}暂无启用的模块"),
                                format!("No enabled modules in {zone_name}"),
                            ))
                            .size(12.0)
                            .color(theme::p().muted),
                        );
                        ui.label(
                            RichText::new(i18n::t(
                                "打开左上角「模块」菜单可开启模块并移动位置",
                                "Use the Modules menu to enable or move modules",
                            ))
                            .size(11.0)
                            .color(theme::p().faint),
                        );
                    });
                    return;
                }
                for (index, id) in ids.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(10.0);
                        ui.separator();
                    }
                    self.render_module(ui, id);
                }
                ui.add_space(10.0);
            });
    }

    fn render_module(&mut self, ui: &mut Ui, id: &str) {
        match id {
            "engines" => self.module_engines(ui),
            "board" => self.board_module(ui),
            "thoughts" => self.thoughts_module(ui),
            "league" => self.league_module(ui),
            "stats" => self.stats_module(ui),
            "diagnostics" => self.diagnostics_module(ui),
            "history" => self.history_card(ui),
            "records" => self.records_module(ui),
            _ => {}
        }
    }

    fn module_engines(&mut self, ui: &mut Ui) {
        Self::sidebar_heading(
            ui,
            i18n::t("引擎管理与参数", "Engines & Parameters"),
            &i18n::pick(
                format!("{} 个配置", self.config.engines.len()),
                format!("{} configured", self.config.engines.len()),
            ),
        );
        let collapsed = self.section_collapsed("engines.list");
        let mut toggle = false;
        ui.horizontal_wrapped(|ui| {
            if collapse_toggle_button(ui, collapsed) {
                toggle = true;
            }
            if collapsed {
                ui.label(
                    RichText::new(i18n::pick(
                        format!("{} 个引擎配置已收起", self.config.engines.len()),
                        format!("{} engine profiles collapsed", self.config.engines.len()),
                    ))
                    .size(10.8)
                    .color(theme::p().muted),
                );
            }
        });
        if !collapsed {
            ui.label(
                RichText::new(i18n::t(
                    "勾选至少两个引擎。三个及以上自动两两轮战，先后手交替。",
                    "Select at least two engines. Three or more play a round robin; colors alternate between meetings.",
                ))
                .size(11.0)
                .color(theme::p().muted),
            );
            ui.add_space(4.0);
            if self.config.engines.is_empty() {
                self.empty_engines(ui);
            } else {
                let mut index = 0;
                while index < self.config.engines.len() {
                    self.engine_card(ui, index);
                    ui.add_space(5.0);
                    index += 1;
                }
            }
            let locked = self.is_locked();
            let add_width = ui.available_width();
            if ui
                .add_enabled(
                    !locked,
                    secondary_button(i18n::t("＋  添加引擎", "+ Add engine"), add_width),
                )
                .on_hover_text(i18n::t(
                    "选择本机其他 UCI 引擎；添加后自动探测选项",
                    "Choose a UCI engine executable; its options are probed after adding",
                ))
                .clicked()
            {
                self.add_form = AddForm {
                    open: true,
                    ..Default::default()
                };
            }
        }
        if toggle {
            self.toggle_section("engines.list");
        }
    }

    pub(super) fn transport_strip(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let notice = self.notice.as_ref().map(|n| (n.text.clone(), n.error));
        let phase = self.phase;
        let progress = if self.total_games > 0 {
            self.finished_games as f32 / self.total_games as f32
        } else {
            0.0
        };
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n::t("对战控制台", "Match console"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                if let Some(game_no) = self.current_game {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!(
                                "第 {game_no} / {} 盘 · 第 {} 轮",
                                self.total_games, self.round
                            ),
                            format!(
                                "Game {game_no} / {} · Round {}",
                                self.total_games, self.round
                            ),
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                } else {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!(
                                "{} · {} 盘 · {} 秒 + {} 秒 · {}",
                                i18n::rule_label(self.config.game.rule),
                                self.config.game.total_games,
                                self.config.game.game_time_sec,
                                self.config.game.increment_sec,
                                if self.config.game.ponder {
                                    "后台思考 开"
                                } else {
                                    "后台思考 关"
                                }
                            ),
                            format!(
                                "{} · {} games · {}s + {}s · {}",
                                i18n::rule_label(self.config.game.rule),
                                self.config.game.total_games,
                                self.config.game.game_time_sec,
                                self.config.game.increment_sec,
                                if self.config.game.ponder {
                                    "Pondering on"
                                } else {
                                    "Pondering off"
                                }
                            ),
                        ))
                        .size(11.2)
                        .color(p.muted),
                    );
                }
            });
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                if self.is_active_phase() {
                    if matches!(phase, Phase::Initializing | Phase::Running | Phase::Pausing) {
                        ui.add(egui::Spinner::new().size(13.0).color(p.jade));
                    }
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(if self.status_message.is_empty() {
                            phase.label()
                        } else {
                            &self.status_message
                        })
                        .size(11.5)
                        .color(p.text_soft),
                    )
                    .truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!(
                                "已完成 {} / {} · 分胜负 {} · 和棋 {} · 棋谱 {} 份",
                                self.finished_games,
                                self.total_games,
                                self.decided,
                                self.draws,
                                self.records.len()
                            ),
                            format!(
                                "Finished {} / {} · Decisive {} · Draws {} · Records {}",
                                self.finished_games,
                                self.total_games,
                                self.decided,
                                self.draws,
                                self.records.len()
                            ),
                        ))
                        .size(11.0)
                        .color(p.muted),
                    );
                });
            });
            thin_progress(ui, progress);
            if let Some((text, error)) = notice {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(if error { p.red_dim } else { p.jade_dark })
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(RichText::new(text).size(11.2).color(if error {
                                p.red_soft
                            } else {
                                p.jade
                            }))
                            .wrap(),
                        );
                    });
            }
        });
    }

    fn is_active_phase(&self) -> bool {
        self.running.is_some()
            || matches!(
                self.phase,
                Phase::Initializing
                    | Phase::Running
                    | Phase::Pausing
                    | Phase::Paused
                    | Phase::Stopping
            )
    }

    pub(super) fn main_zone(&mut self, ui: &mut Ui) {
        let outer_width = ui.available_width();
        ScrollArea::vertical()
            .id_salt("enginepk_main_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(outer_width);
                ui.set_width(outer_width);
                self.resume_banner(ui);
                self.transport_strip(ui);
                let ids: Vec<String> = self
                    .config
                    .ui
                    .modules
                    .iter()
                    .filter(|pref| pref.enabled && pref.zone == ModuleZone::Main)
                    .map(|pref| pref.id.clone())
                    .collect();
                for id in ids {
                    ui.add_space(10.0);
                    self.render_module(ui, &id);
                }
                ui.add_space(14.0);
            });
    }

    /// 主区域顶部的“继续上次对局”提示条：有未下完的任务存档时显示。
    fn resume_banner(&mut self, ui: &mut Ui) {
        if self.running.is_some() || self.is_locked() || !self.session_can_resume() {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let finished = session.finished_games;
        let total = session.total_games;
        let remaining = session.remaining_games();
        let saved_at = session.saved_at.clone();
        let next_game = session.next_game_number();
        let p = theme::p();
        let mut resume = false;
        let mut abandon = false;
        egui::Frame::new()
            .fill(p.amber_dim)
            .stroke(Stroke::new(1.0_f32, p.amber))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t("上次对局未完成", "Unfinished match"))
                            .size(13.0)
                            .strong()
                            .color(p.amber),
                    );
                    ui.label(
                        RichText::new(i18n::pick(
                            format!(
                                "已完成 {finished} / {total} 盘，还剩 {remaining} 盘。继续后从第 {next_game} 盘开始；被中断的那一盘未计入成绩。"
                            ),
                            format!(
                                "{finished} / {total} games finished, {remaining} remaining. Resume starts from game {next_game}; the interrupted game was not counted."
                            ),
                        ))
                        .size(11.5)
                        .color(p.text_soft),
                    );
                    if !saved_at.is_empty() {
                        ui.label(
                            RichText::new(format!("· {saved_at}"))
                                .size(10.5)
                                .color(p.muted),
                        );
                    }
                });
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(primary_button(
                            i18n::t("继续上次对局", "Resume last match"),
                            116.0,
                        ))
                        .on_hover_text(i18n::t(
                            "沿用上次任务的引擎、棋规、局时与棋谱目录，接着下完剩余盘次",
                            "Continue the remaining games with the saved engines, rules, clocks and record folders",
                        ))
                        .clicked()
                    {
                        resume = true;
                    }
                    if ui
                        .add(secondary_button(
                            i18n::t("放弃续赛", "Discard resume"),
                            86.0,
                        ))
                        .on_hover_text(i18n::t(
                            "不再提示继续；已导出的棋谱文件不会被删除",
                            "Stop offering to resume; exported record files are kept",
                        ))
                        .clicked()
                    {
                        abandon = true;
                    }
                });
            });
        ui.add_space(8.0);
        if resume {
            self.resume_last_match();
        }
        if abandon {
            self.abandon_session();
        }
    }

    fn thoughts_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let collapsed = self.section_collapsed("thoughts.panels");
        let mut toggle = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(i18n::t("思考过程", "Thinking"))
                    .size(13.0)
                    .strong()
                    .color(p.text),
            );
            if collapse_toggle_button(ui, collapsed) {
                toggle = true;
            }
            if collapsed {
                ui.label(
                    RichText::new(i18n::t(
                        "思考流已收起；展开可查看双方思考过程。",
                        "Thinking streams are collapsed; expand to see both sides.",
                    ))
                    .size(10.8)
                    .color(p.muted),
                );
            }
        });
        if !collapsed {
            let available = ui.available_width();
            if available < 620.0 {
                let height = if self.config.ui.density == "compact" {
                    236.0
                } else {
                    276.0
                };
                self.thought_panel(ui, Color::Red, available, height);
                ui.add_space(8.0);
                self.thought_panel(ui, Color::Black, available, height);
            } else {
                let gap = 12.0;
                let width = ((available - gap) / 2.0).floor();
                let height = if self.config.ui.density == "compact" {
                    236.0
                } else {
                    276.0
                };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for side in [Color::Red, Color::Black] {
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(width);
                                ui.set_max_width(width);
                                self.thought_panel(ui, side, width, height);
                            },
                        );
                    }
                });
            }
        }
        if toggle {
            self.toggle_section("thoughts.panels");
        }
    }

    // ───────────────────────── 棋盘模块 ─────────────────────────

    fn board_module(&mut self, ui: &mut Ui) {
        if let Some(game) = self.parallel_overview(ui) {
            self.focus_parallel_game(game);
        }
        let p = theme::p();
        let locked = self.is_locked();
        let mut action = BoardAction::None;
        let mut click = (None, None);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("棋盘", "Board"))
                        .size(15.5)
                        .strong()
                        .color(p.text),
                );
                let (badge, badge_color, badge_bg) = if locked {
                    (i18n::t("实况同步", "Live sync"), p.jade, p.jade_dark)
                } else {
                    match self.board_mode {
                        BoardMode::Play => (i18n::t("自由走棋", "Free play"), p.jade, p.jade_dark),
                        BoardMode::Edit => {
                            (i18n::t("摆棋编辑", "Position editor"), p.amber, p.amber_dim)
                        }
                    }
                };
                egui::Frame::new()
                    .fill(badge_bg)
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(badge).size(10.5).color(badge_color));
                    });
                let valid = self.board_valid();
                let side = valid
                    .as_ref()
                    .map(|position| position.side_to_move())
                    .unwrap_or(self.board_position.side_to_move());
                ui.label(
                    RichText::new(i18n::pick(
                        format!("轮到{}行棋", side.label_zh()),
                        format!(
                            "{} to move",
                            if side == Color::Red { "Red" } else { "Black" }
                        ),
                    ))
                    .size(11.5)
                    .color(p.text_soft),
                );
                if let Some(valid) = &valid {
                    if valid.is_in_check_for(side) {
                        ui.label(
                            RichText::new(i18n::t("将军！", "Check!"))
                                .size(11.5)
                                .strong()
                                .color(p.red_soft),
                        );
                    }
                }
                for item in self.displayed_arrows() {
                    let (label, _) = self.arrow_badge(item.side, item.arrow, item.secondary);
                    let color = if item.side == Color::Red {
                        p.red_soft
                    } else {
                        p.jade
                    };
                    egui::Frame::new()
                        .fill(p.panel_alt)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            let row = ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 3.0, color);
                                ui.label(RichText::new(label).size(10.2).color(p.text_soft));
                            });
                            row.response.on_hover_text(i18n::t(
                                "实线：当前行棋方正在搜索的首选着；虚线：另一方的上一手首选（若在后台思考，则是其预测应着）。",
                                "Solid: the side to move's current top PV move; dashed: the other engine's previous top move (or its predicted reply while pondering).",
                            ));
                        });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if locked {
                        ui.label(
                            RichText::new(i18n::t(
                                "对局中只读 · 跟随 CLI 事件",
                                "Read-only during a game · follows CLI events",
                            ))
                            .size(10.5)
                            .color(p.muted),
                        );
                    } else {
                        ui.label(
                            RichText::new(i18n::t(
                                "点击棋子 → 点击目标格；右键取消/擦除",
                                "Click a piece, then a target square; right-click cancels/erases",
                            ))
                            .size(10.5)
                            .color(p.muted),
                        );
                    }
                });
            });
            ui.add_space(2.0);
            if !locked {
                ui.horizontal_wrapped(|ui| {
                    let in_play = self.board_mode == BoardMode::Play;
                    if ui
                        .add(if in_play {
                            primary_button(i18n::t("走棋", "Play"), 74.0)
                        } else {
                            secondary_button(i18n::t("走棋", "Play"), 74.0)
                        })
                        .clicked()
                    {
                        action = BoardAction::ModePlay;
                    }
                    if ui
                        .add(if in_play {
                            secondary_button(i18n::t("摆棋", "Edit"), 74.0)
                        } else {
                            primary_button(i18n::t("摆棋", "Edit"), 74.0)
                        })
                        .on_hover_text(
                            "自由放置/擦除棋子并可切换行棋方；仅影响当前棋盘，不自动写入对战",
                        )
                        .clicked()
                    {
                        action = BoardAction::ModeEdit;
                    }
                    ui.separator();
                    if ui
                        .add(secondary_button(i18n::t("撤销", "Undo"), 64.0))
                        .clicked()
                    {
                        action = BoardAction::Undo;
                    }
                    if ui
                        .add(secondary_button(i18n::t("重置", "Reset"), 64.0))
                        .clicked()
                    {
                        action = BoardAction::Reset;
                    }
                    if ui
                        .add(secondary_button(
                            i18n::t("设为起始局面", "Set as start"),
                            116.0,
                        ))
                        .on_hover_text(
                            "把当前合法局面写入 config.json 的 initial_fen，下一场对战从该局面开始",
                        )
                        .clicked()
                    {
                        action = BoardAction::SetStart;
                    }
                    if ui
                        .add_enabled(
                            self.config.game.initial_fen.is_some(),
                            secondary_button(i18n::t("清除起始", "Clear start"), 84.0),
                        )
                        .clicked()
                    {
                        action = BoardAction::ClearStart;
                    }
                });
                ui.add_space(3.0);
            }
            let start_x = ui.cursor().min.x;
            let max_width = ui.available_width();
            let canvas_size = (max_width / 10.2).clamp(27.0, 42.0).floor() * 10.0;
            ui.horizontal(|ui| {
                ui.add_space(((max_width - canvas_size) * 0.5).max(0.0));
                click = self.draw_board_canvas(ui);
            });
            let _ = start_x;
            ui.add_space(3.0);
            if self.board_mode == BoardMode::Edit && !locked {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t("摆棋棋子", "Palette"))
                            .size(11.0)
                            .color(p.muted),
                    );
                    for color in [Color::Red, Color::Black] {
                        for kind in [
                            PieceKind::General,
                            PieceKind::Advisor,
                            PieceKind::Elephant,
                            PieceKind::Horse,
                            PieceKind::Rook,
                            PieceKind::Cannon,
                            PieceKind::Pawn,
                        ] {
                            let piece = Piece::new(color, kind);
                            let selected = !self.edit_erase && self.edit_piece == Some(piece);
                            let mut text = RichText::new(piece_short_name(piece)).size(12.5);
                            if color == Color::Red {
                                text = text.color(p.board_red);
                            } else {
                                text = text.color(p.board_black);
                            }
                            if ui
                                .selectable_label(selected, text)
                                .on_hover_text(format!(
                                    "{}·{}",
                                    color.label_zh(),
                                    piece_short_name(piece)
                                ))
                                .clicked()
                            {
                                self.edit_piece = Some(piece);
                                self.edit_erase = false;
                            }
                        }
                        ui.separator();
                    }
                    if ui
                        .selectable_label(self.edit_erase, i18n::t("擦除", "Erase"))
                        .on_hover_text("选中后点击格子清空；任何模式下右键格子也可清空")
                        .clicked()
                    {
                        self.edit_erase = true;
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(i18n::t("行棋方", "Side to move"))
                            .size(11.0)
                            .color(p.muted),
                    );
                    ui.selectable_value(
                        &mut self.board_position.side_to_move,
                        Color::Red,
                        i18n::t("红方走", "Red to move"),
                    );
                    ui.selectable_value(
                        &mut self.board_position.side_to_move,
                        Color::Black,
                        i18n::t("黑方走", "Black to move"),
                    );
                });
            }
            if let Some(message) = &self.board_message {
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(RichText::new(message).size(11.0).color(p.text_soft)).wrap(),
                );
            }
            let valid = self.board_valid();
            let shown_fen = valid
                .as_ref()
                .map(|position| position.to_fen())
                .unwrap_or_else(|| self.board_position.to_fen());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if valid.is_some() {
                        i18n::t("当前局面 FEN", "Current FEN")
                    } else {
                        i18n::t(
                            "局面不合法（暂存 FEN，切回走棋前需修正）",
                            "Invalid position (fix it before playing)",
                        )
                    })
                    .size(10.5)
                    .color(if valid.is_some() { p.muted } else { p.amber }),
                );
                if ui.small_button(i18n::t("复制", "Copy")).clicked() {
                    ui.ctx().copy_text(shown_fen.clone());
                }
                let initial_label = if self.config.game.initial_fen.is_some() {
                    i18n::t("对战起始：自定义局面", "Start: custom position")
                } else {
                    i18n::t("对战起始：标准初始局面", "Start: standard initial position")
                };
                ui.label(RichText::new(initial_label).size(10.5).color(p.faint));
            });
            let mut fen_display = shown_fen;
            ui.add(
                egui::TextEdit::singleline(&mut fen_display)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .interactive(false),
            );
        });
        if click.0.is_some() || click.1.is_some() {
            self.handle_board_click(click.0, click.1);
        }
        self.apply_board_action(action);
    }

    // ───────────────────────── 棋谱导入与云库模块 ─────────────────────────

    fn records_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut import_single = false;
        let mut import_multi = false;
        let mut clear_imports = false;
        let mut query_current = false;
        let mut query_batch = false;
        let mut load_import: Option<(usize, bool)> = None;
        let mut load_cloud: Option<usize> = None;
        let mut preview_import: Option<usize> = None;
        let mut preview_archive: Option<usize> = None;
        let mut refresh_archive = false;
        let mut threshold = self.config.ui.cloud_score_threshold;
        let archive_collapsed = self.section_collapsed("records.archive");
        let imported_collapsed = self.section_collapsed("records.imported");
        let cloud_collapsed = self.section_collapsed("records.cloud");
        let mut toggle_cloud = false;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("棋谱导入与云库", "Import & Cloud DB"))
                        .size(15.5)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(i18n::t(
                        "导入初始棋谱 / 局面；在棋盘上修改；再到云库按分差筛选不平衡局面",
                        "Import games/positions, edit them on the board, then filter unbalanced positions with the cloud database",
                    ))
                        .size(10.8)
                        .color(p.muted),
                );
            });
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(secondary_button(
                        i18n::t("导入单个棋谱…", "Import file…"),
                        128.0,
                    ))
                    .on_hover_text(i18n::t(
                        "支持 .pgn（可多局）、.json、.fen、.txt，以及 .xqb / .obk 开局库",
                        "Supports .pgn (multiple games), .json, .fen, .txt, plus .xqb / .obk opening books",
                    ))
                    .clicked()
                {
                    import_single = true;
                }
                if ui
                    .add(primary_button(i18n::t("批量导入…", "Import many…"), 104.0))
                    .on_hover_text(i18n::t(
                        "一次选择多个棋谱/局面文件并合并到下方列表",
                        "Choose several game/position files at once and append them to the list",
                    ))
                    .clicked()
                {
                    import_multi = true;
                }
                if ui
                    .add_enabled(
                        !self.imported_positions.is_empty(),
                        secondary_button(i18n::t("清空列表", "Clear list"), 84.0),
                    )
                    .clicked()
                {
                    clear_imports = true;
                }
                ui.label(
                    RichText::new(i18n::pick(
                        format!("已载入 {} 个局面/棋谱", self.imported_positions.len()),
                        format!("{} positions/games loaded", self.imported_positions.len()),
                    ))
                    .size(11.0)
                    .color(p.text_soft),
                );
                if collapse_toggle_button(ui, imported_collapsed) {
                    self.toggle_section("records.imported");
                }
            });
            ui.label(
                RichText::new(i18n::t(
                    "支持：PGN（ICCS 坐标，可多局/Root FEN）、JSON（机斗棋谱或 FEN 数组）、FEN（每行一个）、TXT（机斗文本棋谱或 FEN 行）；XQB / OBK 开局库（解码出的每个局面作为一条导入项）。",
                    "Supported: PGN (ICCS, multiple games / InitialFEN), JSON (Game records or FEN arrays), FEN (one per line), TXT (text records or FEN lines); XQB / OBK opening books (each decoded position becomes one entry).",
                ))
                    .size(10.5)
                    .color(p.faint),
            );
            if !self.import_errors.is_empty() {
                ui.add_space(2.0);
                for error in self.import_errors.iter().take(3) {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("导入错误：{error}")).size(11.0).color(p.red_soft),
                        )
                        .wrap(),
                    );
                }
            }
            if !imported_collapsed && !self.imported_positions.is_empty() {
                ui.add_space(3.0);
                ScrollArea::vertical()
                    .id_salt("enginepk_import_list")
                    .max_height(138.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for index in 0..self.imported_positions.len() {
                            let position = &self.imported_positions[index];
                            ui.horizontal(|ui| {
                                let prefix = position
                                    .result
                                    .as_deref()
                                    .map(|result| format!("[{result}] "))
                                    .unwrap_or_default();
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{prefix}{} · {} 着",
                                            position.display_name(),
                                            position.moves.len()
                                        ))
                                        .size(11.4)
                                        .color(p.text_soft),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "{}\n起始：{}\n终局：{}\n来源：{}",
                                    position.display_name(),
                                    position.start_fen,
                                    position.final_fen,
                                    position.source
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("终局").on_hover_text("把终局局面载入棋盘（可在棋盘上修改）").clicked() {
                                        load_import = Some((index, true));
                                    }
                                    if ui.small_button("初始").on_hover_text("把初始局面载入棋盘").clicked() {
                                        load_import = Some((index, false));
                                    }
                                    if ui
                                        .small_button(i18n::t("预览", "View"))
                                        .on_hover_text(i18n::t(
                                            "在窗口内打开并预览这局棋谱，可逐步回放",
                                            "Open the record preview and step through the moves",
                                        ))
                                        .clicked()
                                    {
                                        preview_import = Some(index);
                                    }
                                });
                            });
                        }
                    });
            }
            ui.add_space(5.0);
            ui.separator();
            ui.add_space(3.0);
            // ── 历史棋谱：直接扫描配置的棋谱目录，无需先导入即可打开预览 ──
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("历史棋谱", "Archived records"))
                        .size(13.5)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(i18n::pick(
                        format!("棋谱目录中找到 {} 份", self.archive_records.len()),
                        format!("{} files in record folders", self.archive_records.len()),
                    ))
                    .size(10.5)
                    .color(p.faint),
                );
                if collapse_toggle_button(ui, archive_collapsed) {
                    self.toggle_section("records.archive");
                }
                if ui
                    .small_button(i18n::t("刷新", "Refresh"))
                    .on_hover_text(i18n::t(
                        "重新扫描“棋谱”菜单配置的红胜 / 黑胜 / 和棋文件夹",
                        "Rescan the Red-win / Black-win / Draw folders from the Records menu",
                    ))
                    .clicked()
                {
                    refresh_archive = true;
                }
            });
            if !archive_collapsed {
            ui.label(
                RichText::new(i18n::t(
                    "来自“棋谱”菜单里配置的红胜 / 黑胜 / 和棋文件夹；点“查看”即可在窗口内打开预览（PGN / JSON / TXT），无需先导入。",
                    "Files in the Red-win / Black-win / Draw folders configured under the Records menu. Click “View” to open the in-app preview (PGN / JSON / TXT) without importing first.",
                ))
                .size(10.5)
                .color(p.faint),
            );
            if self.archive_records.is_empty() {
                ui.label(
                    RichText::new(i18n::t(
                        "暂无历史棋谱。对局结束后导出的棋谱会出现在这里。",
                        "No archived records yet. Records exported after a game will appear here.",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("enginepk_archive_list")
                    .max_height(144.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (index, record) in self.archive_records.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("[{}]", record.category))
                                        .size(10.5)
                                        .color(p.jade),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(truncate_chars(&record.file_name, 30))
                                            .size(11.0)
                                            .color(p.text_soft),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!(
                                    "{}\n{}\n{} 字节",
                                    record.file_name,
                                    record.path.display(),
                                    record.size
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .small_button(i18n::t("查看", "View"))
                                        .on_hover_text(i18n::t(
                                            "在窗口内打开并预览这份历史棋谱",
                                            "Open this archived record in the in-app preview",
                                        ))
                                        .clicked()
                                    {
                                        preview_archive = Some(index);
                                    }
                                });
                            });
                        }
                    });
            }
            }
            ui.add_space(5.0);
            ui.separator();
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("云库不平衡局面", "Cloud DB: unbalanced positions"))
                        .size(13.5)
                        .strong()
                        .color(p.text),
                );
                ui.label(RichText::new("数据源：中国象棋云库 chessdb.cn").size(10.5).color(p.faint));
            });
            ui.label(
                RichText::new(i18n::t(
                    "给定红方视角分差阈值 |score_red|；查询当前棋盘，或批量查询导入局面的终局，只列出达到阈值的局面。云库的 score 为行棋方视角，已换算为红方视角。",
                    "Set a threshold on |score_red| (Red perspective). Query the current board or all imported final positions; only positions reaching the threshold are listed. Cloud scores are side-to-move perspective and converted to Red perspective.",
                ))
                    .size(10.8)
                    .color(p.muted),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("分数差阈值", "Score gap threshold"))
                        .size(11.5)
                        .color(p.text_soft),
                );
                ui.add(
                    egui::DragValue::new(&mut threshold)
                        .range(0..=30_000)
                        .speed(10.0),
                )
                .on_hover_text("只保留 |红方视角分数| >= 阈值的局面；0 表示列出云库有记录的全部局面");
                if ui
                    .add_enabled(
                        !self.cloud_running,
                        primary_button(i18n::t("查询当前棋盘", "Query board"), 128.0),
                    )
                    .clicked()
                {
                    query_current = true;
                }
                if ui
                    .add_enabled(
                        !self.cloud_running && !self.imported_positions.is_empty(),
                        secondary_button(i18n::t("筛选导入局面", "Filter imported"), 124.0),
                    )
                    .on_hover_text(format!(
                        "对导入列表中的终局逐一查询云库（每批最多 {} 个，按阈值筛选）",
                        cloud::MAX_CLOUD_BATCH
                    ))
                    .clicked()
                {
                    query_batch = true;
                }
                if self.cloud_running {
                    ui.add(egui::Spinner::new().size(13.0).color(p.jade));
                }
                ui.label(RichText::new(&self.cloud_status).size(10.8).color(p.text_soft));
            });
            ui.label(
                RichText::new("阈值单位与云库 score 一致；将杀分数为 ±29999。只查询列表中的现有局面，不遍历云库搜索所有可能局面。")
                    .size(10.2)
                    .color(p.faint),
            );
            let filtered: Vec<(usize, &CloudResult)> = self
                .cloud_results
                .iter()
                .enumerate()
                .filter(|(_, result)| {
                    result.status == CloudStatus::Found && result.advantage >= threshold
                })
                .collect();
            if !self.cloud_results.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "达到阈值的不平衡局面：{} / {}（|红方视角分数| ≥ {}）",
                        filtered.len(),
                        self.cloud_results.len(),
                        threshold
                    ))
                    .size(11.2)
                    .color(if filtered.is_empty() { p.muted } else { p.jade }),
                );
                if collapse_toggle_button(ui, cloud_collapsed) {
                    toggle_cloud = true;
                }
                if cloud_collapsed {
                    ui.label(
                        RichText::new(i18n::t(
                            "云库结果已收起；展开可查看不平衡局面并载入棋盘。",
                            "Cloud results are collapsed; expand to see unbalanced positions and load them.",
                        ))
                        .size(10.8)
                        .color(p.faint),
                    );
                } else if !filtered.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("enginepk_cloud_results")
                        .max_height(152.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (result_index, result) in filtered {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "红方视角 {:>6} ｜ 分差 {:>5} ｜ 推测步 {}",
                                            result.advantage_text(),
                                            result.advantage,
                                            result
                                                .best_move_chinese
                                                .as_deref()
                                                .unwrap_or("—")
                                        ))
                                        .size(11.2)
                                        .monospace()
                                        .color(p.text_soft),
                                    )
                                    .on_hover_text(format!(
                                        "{}\n{}\nFEN：{}\n{}",
                                        result.source,
                                        result.status.label_zh(),
                                        result.fen,
                                        result.detail
                                    ));
                                    ui.label(
                                        RichText::new(truncate_chars(&result.source, 20))
                                            .size(10.6)
                                            .color(p.muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .small_button("载入棋盘")
                                            .on_hover_text("把此云库局面的 FEN 载入棋盘，可继续修改或设为起始局面")
                                            .clicked()
                                        {
                                            load_cloud = Some(result_index);
                                        }
                                    });
                                });
                            }
                        });
                } else if !self.cloud_results.is_empty() {
                    ui.label(
                        RichText::new("本批局面没有达到当前分差阈值；可降低阈值再点击查询。")
                            .size(10.8)
                            .color(p.muted),
                    );
                }
            }
        });
        if toggle_cloud {
            self.toggle_section("records.cloud");
        }
        if threshold != self.config.ui.cloud_score_threshold {
            self.config.ui.cloud_score_threshold = threshold;
            self.dirty = true;
        }
        if import_single {
            self.import_dialog(false);
        }
        if import_multi {
            self.import_dialog(true);
        }
        if clear_imports {
            self.imported_positions.clear();
            self.import_errors.clear();
            self.cloud_results.clear();
            self.cloud_status = "尚未查询云库".into();
        }
        if let Some((index, use_final)) = load_import {
            self.load_imported_position(index, use_final);
        }
        if query_current {
            self.start_cloud_query(false);
        }
        if query_batch {
            self.start_cloud_query(true);
        }
        if let Some(index) = load_cloud {
            self.load_cloud_result(index);
        }
        if refresh_archive {
            self.refresh_archive_records();
        }
        if let Some(index) = preview_import {
            self.open_imported_preview(index);
        }
        if let Some(index) = preview_archive {
            if let Some(path) = self
                .archive_records
                .get(index)
                .map(|record| record.path.clone())
            {
                self.open_record_file(&path);
            }
        }
    }

    // ───────────────────────── 棋谱预览窗口 ─────────────────────────

    /// 棋谱预览窗口：显示红黑方、结果与终止原因，逐步回放棋盘与中文记谱。
    /// 只读预览，不修改主棋盘/正在进行的对局；可把当前预览局面载入棋盘。
    pub(super) fn record_preview_window(&mut self, ctx: &egui::Context) {
        let Some(mut preview) = self.preview.take() else {
            return;
        };
        let p = theme::p();
        let mut open = true;
        let mut close_requested = false;
        let mut load_to_board: Option<String> = None;
        let view_count = preview.views.len();
        egui::Window::new(format!(
            "{} · {}",
            i18n::t("棋谱预览", "Record preview"),
            // 标题过长会把 egui 窗口撑得比屏幕还宽；窗口内另有完整文件名（悬停可见）。
            truncate_chars(&preview.opened_from, 22)
        ))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(620.0)
        .default_height(760.0)
        .min_width(480.0)
        .anchor(Align2::CENTER_CENTER, Vec2::new(0.0, 14.0))
        .frame(theme::card())
        .show(ctx, |ui| {
            ui.set_width(600.0);
            ui.horizontal_wrapped(|ui| {
                let view = preview.view();
                ui.label(
                    RichText::new(format!("{}  vs  {}", view.red, view.black))
                        .size(14.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!(
                        "{}  {}",
                        view.result_label,
                        if view.result.is_empty() {
                            String::new()
                        } else {
                            format!("({})", view.result)
                        }
                    ))
                    .size(12.5)
                    .strong()
                    .color(p.jade),
                );
                if !view.termination.is_empty() {
                    ui.label(
                        RichText::new(format!("· {}", view.termination))
                            .size(11.5)
                            .color(p.text_soft),
                    );
                }
            });
            if view_count > 1 {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("文件内第 {} / {} 局", preview.view_index + 1, view_count),
                            format!("Game {} / {} in file", preview.view_index + 1, view_count),
                        ))
                        .size(11.0)
                        .color(p.muted),
                    );
                    if ui
                        .add_enabled(preview.view_index > 0, egui::Button::new("◀"))
                        .clicked()
                    {
                        preview.view_index -= 1;
                        preview.step = 0;
                        preview.auto_play = false;
                    }
                    if ui
                        .add_enabled(preview.view_index + 1 < view_count, egui::Button::new("▶"))
                        .clicked()
                    {
                        preview.view_index += 1;
                        preview.step = 0;
                        preview.auto_play = false;
                    }
                });
            }
            let view = preview.view().clone();
            let mut meta_parts: Vec<String> = Vec::new();
            if !view.event.is_empty() {
                meta_parts.push(view.event.clone());
            }
            if !view.date.is_empty() {
                meta_parts.push(view.date.clone());
            }
            if !view.rule.is_empty() {
                meta_parts.push(view.rule.clone());
            }
            if !meta_parts.is_empty() {
                ui.label(
                    RichText::new(meta_parts.join(" · "))
                        .size(10.8)
                        .color(p.muted),
                );
            }
            if !view.detail.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("说明：{}", view.detail))
                            .size(10.8)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            // 棋盘（只读预览）
            let step = preview.step.min(view.step_count());
            let position = view.position_at(step);
            let last_move = view.last_move_at(step);
            let board_width = ui.available_width();
            ui.horizontal(|ui| {
                ui.add_space(((board_width - 400.0) * 0.5).max(0.0));
                Self::draw_board_canvas_inner(
                    ui,
                    position,
                    None,
                    &[],
                    last_move,
                    &[],
                    None,
                    false,
                    34.0,
                );
            });
            ui.add_space(4.0);
            // 评估曲线与复盘：显示棋谱内保存的每步前台评估；点击曲线下方的
            // 转折点可直接跳到该步。
            if !view.evaluations.is_empty() {
                ui.label(
                    RichText::new(i18n::t(
                        "双视角局势图（红 / 黑各自视角，正值为该方占优）· 悬停查看双方评分与最佳着法",
                        "Dual-perspective graph (Red and Black views; positive = that side is better) · hover for both scores and best move",
                    ))
                    .size(11.5)
                    .strong()
                    .color(p.text_soft),
                );
                if let Some(target_step) = Self::draw_evaluation_chart(
                    ui,
                    view.evaluations.clone(),
                    Some(step as u32),
                    true,
                ) {
                    preview.step = (target_step as usize).min(view.step_count());
                    preview.auto_play = false;
                }
                // 找出相邻评估变化最大的转折点，提供“复盘跳转”。
                if let Some((ply, swing)) = biggest_evaluation_swing(&view.evaluations) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(i18n::pick(
                                format!("最大转折：第 {ply} 步（波动 {swing:.2}）"),
                                format!("Largest swing: ply {ply} ({swing:.2})"),
                            ))
                            .size(10.8)
                            .color(p.amber),
                        );
                        if ui.small_button(i18n::t("跳到转折点", "Jump to swing")).clicked() {
                            preview.step = ply as usize;
                            preview.auto_play = false;
                        }
                    });
                }
                if let Some(point) = view.evaluations.iter().find(|pt| pt.ply == step as u32) {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!(
                                "本步评估：{} · 最佳：{}",
                                point.display(),
                                point
                                    .best_notation
                                    .as_deref()
                                    .or(point.best_move.as_deref())
                                    .unwrap_or("—")
                            ),
                            format!(
                                "Evaluation: {} · best: {}",
                                point.display(),
                                point
                                    .best_notation
                                    .as_deref()
                                    .or(point.best_move.as_deref())
                                    .unwrap_or("—")
                            ),
                        ))
                        .size(10.8)
                        .color(p.text_soft),
                    );
                }
                ui.add_space(4.0);
            }
            // 回放控制
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(step > 0, egui::Button::new("⏮"))
                    .on_hover_text(i18n::t("起始局面", "Starting position"))
                    .clicked()
                {
                    preview.step = 0;
                    preview.auto_play = false;
                }
                if ui
                    .add_enabled(step > 0, egui::Button::new("◀"))
                    .on_hover_text(i18n::t("上一步（←）", "Previous move (←)"))
                    .clicked()
                {
                    preview.step = step.saturating_sub(1);
                    preview.auto_play = false;
                }
                if ui
                    .add_enabled(
                        preview.auto_play,
                        egui::Button::new(i18n::t("⏸ 暂停", "⏸ Pause")),
                    )
                    .clicked()
                {
                    preview.auto_play = false;
                }
                if ui
                    .add_enabled(
                        !preview.auto_play && step < view.step_count(),
                        egui::Button::new(i18n::t("▶ 自动播放", "▶ Auto play")),
                    )
                    .clicked()
                {
                    preview.auto_play = true;
                    preview.last_tick = None;
                    if preview.step >= view.step_count() {
                        preview.step = 0;
                    }
                }
                if ui
                    .add_enabled(step < view.step_count(), egui::Button::new("▶"))
                    .on_hover_text(i18n::t("下一步（→）", "Next move (→)"))
                    .clicked()
                {
                    preview.step = (step + 1).min(view.step_count());
                    preview.auto_play = false;
                }
                if ui
                    .add_enabled(step < view.step_count(), egui::Button::new("⏭"))
                    .on_hover_text(i18n::t("终局局面", "Final position"))
                    .clicked()
                {
                    preview.step = view.step_count();
                    preview.auto_play = false;
                }
                ui.label(
                    RichText::new(format!(
                        "{} {step} / {}",
                        i18n::t("步数", "Ply"),
                        view.step_count()
                    ))
                    .size(11.5)
                    .color(p.text_soft),
                );
                if step > 0 {
                    if let Some(notation) = view.notations.get(step - 1) {
                        ui.label(
                            RichText::new(format!("{} {}", i18n::t("当前着：", "Move:"), notation))
                                .size(11.5)
                                .strong()
                                .color(p.amber),
                        );
                    }
                }
            });
            preview.clamp_step();
            let step = preview.step;
            ui.add_space(4.0);
            // 预览操作按钮放在靠上位置，屏幕较矮时也无需滚动即可点到。
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(secondary_button(
                        i18n::t("把当前局面载入棋盘", "Load position to board"),
                        156.0,
                    ))
                    .on_hover_text(i18n::t(
                        "把预览中这一步之后的局面载入主棋盘，可继续摆棋/走棋",
                        "Load the previewed position onto the main board for free play or editing",
                    ))
                    .clicked()
                {
                    load_to_board = Some(preview.view().position_at(step).to_fen());
                }
                if ui
                    .add(secondary_button(i18n::t("关闭预览", "Close"), 84.0))
                    .clicked()
                {
                    close_requested = true;
                }
                ui.label(
                    RichText::new(truncate_chars(&preview.view().source, 44))
                        .size(10.0)
                        .color(p.faint),
                )
                .on_hover_text(&preview.view().source);
            });
            // 中文记谱列表（可点击跳到该着之后）
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n::t("着法（点击跳到该步）", "Moves (click to jump)"))
                        .size(11.5)
                        .strong()
                        .color(p.text_soft),
                );
            });
            if view.step_count() == 0 {
                ui.label(
                    RichText::new(i18n::t(
                        "这份棋谱没有可回放的着法（只有局面/FEN）。",
                        "This record has no replayable moves (position/FEN only).",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
            } else {
                let notations = view.notations.clone();
                let total = notations.len();
                ScrollArea::vertical()
                    .id_salt("record_preview_moves")
                    .auto_shrink([false, false])
                    .max_height(130.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::Grid::new("record_preview_moves_grid")
                            .num_columns(3)
                            .spacing([10.0, 2.0])
                            .show(ui, |ui| {
                                let mut index = 0usize;
                                while index < total {
                                    ui.label(
                                        RichText::new(format!("{}.", index / 2 + 1))
                                            .size(11.0)
                                            .monospace()
                                            .color(p.faint),
                                    );
                                    let red_selected = step == index + 1;
                                    let mut response = ui.selectable_label(
                                        red_selected,
                                        RichText::new(&notations[index]).size(12.0),
                                    );
                                    if let Some(fen) = view
                                        .positions
                                        .get(index + 1)
                                        .map(XiangqiPosition::to_fen)
                                    {
                                        let title = i18n::pick(
                                            format!("第 {} 步 · {} 之后的局面", index + 1, notations[index]),
                                            format!("Ply {} · after {}", index + 1, notations[index]),
                                        );
                                        response = response.on_hover_ui(|ui| {
                                            Self::hover_position_preview(ui, &title, &fen);
                                        }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                    }
                                    if response.clicked() {
                                        preview.step = index + 1;
                                        preview.auto_play = false;
                                    }
                                    if index + 1 < total {
                                        let black_selected = step == index + 2;
                                        let mut response = ui.selectable_label(
                                            black_selected,
                                            RichText::new(&notations[index + 1]).size(12.0),
                                        );
                                        if let Some(fen) = view
                                            .positions
                                            .get(index + 2)
                                            .map(XiangqiPosition::to_fen)
                                        {
                                            let title = i18n::pick(
                                                format!(
                                                    "第 {} 步 · {} 之后的局面",
                                                    index + 2,
                                                    notations[index + 1]
                                                ),
                                                format!(
                                                    "Ply {} · after {}",
                                                    index + 2,
                                                    notations[index + 1]
                                                ),
                                            );
                                            response = response.on_hover_ui(|ui| {
                                                Self::hover_position_preview(ui, &title, &fen);
                                            }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                        if response.clicked() {
                                            preview.step = index + 2;
                                            preview.auto_play = false;
                                        }
                                    } else {
                                        ui.label("");
                                    }
                                    ui.end_row();
                                    index += 2;
                                }
                            });
                    });
            }
        });
        if let Some(fen) = load_to_board {
            let label = preview.view().title.clone();
            self.load_board_position(&fen, format!("来自棋谱预览：{label}"));
            // 载入棋盘后关闭预览，避免遮挡主界面。
            self.preview = None;
        } else if open && !close_requested {
            self.preview = Some(preview);
        }
    }

    // ───────────────────────── 批量统计、评估曲线与引擎日志 ─────────────────────────

    fn stats_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut chart_jump: Option<u32> = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("批量测试统计", "Batch statistics"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(i18n::pick(
                        format!(
                            "Elo 差 · {:.0}% 置信区间 · 胜率优势概率 LOS · SPRT",
                            self.config.game.confidence * 100.0
                        ),
                        format!(
                            "Elo difference · {:.0}% confidence interval · LOS · SPRT",
                            self.config.game.confidence * 100.0
                        ),
                    ))
                    .size(10.8)
                    .color(p.muted),
                );
            });
            if !self.is_locked() {
                self.stats_settings_ui(ui);
            }
            // 实时评估曲线在首盘进行中也显示（不依赖已完成统计）。
            if !self.evaluation_points.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(i18n::t(
                        "当前盘双视角局势图（红方 / 黑方）",
                        "Current game graph (Red / Black perspectives)",
                    ))
                    .size(11.5)
                    .strong()
                    .color(p.text_soft),
                );
                if let Some(target_step) = Self::draw_evaluation_chart(
                    ui,
                    self.evaluation_points.values().cloned().collect(),
                    Some(self.last_moves.len() as u32),
                    true,
                ) {
                    chart_jump = Some(target_step);
                }
            }
            let Some(stats) = self.match_stats.clone() else {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(i18n::t(
                        "完成至少一盘后，这里显示各引擎 Elo 差、置信区间、逐对交手统计与 SPRT 判定。",
                        "After at least one game, Elo difference, confidence intervals, head-to-head results and SPRT decisions appear here.",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
                return;
            };
            if stats.engines.is_empty() {
                return;
            }
            ui.add_space(4.0);
            egui::Grid::new("stats_engines_grid")
                .striped(true)
                .num_columns(5)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for header in [
                        i18n::t("引擎", "Engine"),
                        i18n::t("场/胜/和/负", "G/W/D/L"),
                        i18n::t("得分率", "Score"),
                        i18n::t("Elo 差", "Elo diff"),
                        i18n::t("LOS", "LOS"),
                    ] {
                        ui.label(RichText::new(header).size(10.8).color(p.muted));
                    }
                    ui.end_row();
                    for engine in &stats.engines {
                        ui.label(
                            RichText::new(&engine.name)
                                .size(11.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}/{}/{}/{}",
                                engine.games, engine.wins, engine.draws, engine.losses
                            ))
                            .size(11.0)
                            .monospace()
                            .color(p.text_soft),
                        );
                        ui.label(
                            RichText::new(format!("{:.1}%", engine.score_rate * 100.0))
                                .size(11.0)
                                .monospace()
                                .color(p.text_soft),
                        );
                        let elo_text = match (engine.elo, engine.elo_low, engine.elo_high) {
                            (Some(elo), Some(lo), Some(hi)) => format!(
                                "{elo:+.1}  [{lo:+.1}, {hi:+.1}]  ±{:.1}",
                                engine.elo_error.unwrap_or((hi - lo) * 0.5)
                            ),
                            (Some(elo), _, _) => format!("{elo:+.1}  (区间超出 ±∞)"),
                            _ => "±∞（全胜/全负）".to_string(),
                        };
                        ui.label(
                            RichText::new(elo_text)
                                .size(11.0)
                                .monospace()
                                .color(if engine.elo.unwrap_or(0.0) >= 0.0 {
                                    p.jade
                                } else {
                                    p.red_soft
                                }),
                        );
                        ui.label(
                            RichText::new(format!("{:.1}%", engine.los))
                                .size(11.0)
                                .monospace()
                                .color(p.text_soft),
                        );
                        ui.end_row();
                    }
                });
            if !stats.pairs.is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(i18n::t("逐对交手（a 视角）", "Head-to-head (from a's view)"))
                        .size(11.5)
                        .strong()
                        .color(p.text_soft),
                );
                for pair in &stats.pairs {
                    let elo = match (pair.elo, pair.elo_low, pair.elo_high) {
                        (Some(elo), Some(lo), Some(hi)) => {
                            format!("{elo:+.1} [{lo:+.1}, {hi:+.1}]")
                        }
                        (Some(elo), _, _) => format!("{elo:+.1}"),
                        _ => "±∞".into(),
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} vs {}：{}/{} 盘  a 胜{} 和{} 负{}  得分 {:.1}%  Elo {}  LOS {:.1}%",
                            pair.a_name,
                            pair.b_name,
                            pair.games,
                            pair.games,
                            pair.a_wins,
                            pair.draws,
                            pair.b_wins,
                            pair.a_score_rate * 100.0,
                            elo,
                            pair.los
                        ))
                        .size(11.0)
                        .color(p.text_soft),
                    );
                }
            }
            if let Some(sprt) = &stats.sprt {
                ui.add_space(5.0);
                let (label, color) = match sprt.decision {
                    crate::stats::SprtDecision::Continue => (
                        i18n::t("继续对局", "Continue playing"),
                        p.text_soft,
                    ),
                    crate::stats::SprtDecision::AcceptH0 => (
                        i18n::t("接受 H0（无显著优势）", "Accept H0 (no significant advantage)"),
                        p.amber,
                    ),
                    crate::stats::SprtDecision::AcceptH1 => (
                        i18n::t("接受 H1（显著优势）", "Accept H1 (significant advantage)"),
                        p.jade,
                    ),
                };
                ui.label(
                    RichText::new(format!(
                        "SPRT：ELO0={:.1}  ELO1={:.1}  α={:.2}  β={:.2}  LLR={:+.3}  边界 [{:.3}, {:.3}]  → {}",
                        sprt.elo0, sprt.elo1, sprt.alpha, sprt.beta, sprt.llr, sprt.lower, sprt.upper, label
                    ))
                    .size(11.0)
                    .monospace()
                    .color(color),
                );
            }
        });
        if let Some(target_step) = chart_jump {
            self.open_current_game_review_at(target_step as usize);
        }
    }

    /// 批量统计设置：置信水平与 SPRT 参数（对局运行中不显示，避免中途改假设）。
    /// 并行批次总览：每盘一行（盘号、红黑、最后一步、状态）；点击“查看”只切换
    /// 聚焦盘，不复制或改写任何棋步。显示在主棋盘上方，方便同时观察多盘。
    fn parallel_overview(&mut self, ui: &mut Ui) -> Option<u32> {
        if self.config.game.parallel_games <= 1 || self.parallel_games.len() <= 1 {
            return None;
        }
        let p = theme::p();
        let collapsed = self.section_collapsed("board.parallel");
        let in_progress_count = self
            .parallel_games
            .values()
            .filter(|state| !state.finished)
            .count();
        let completed_count = self.parallel_games.len().saturating_sub(in_progress_count);
        let mut toggle = false;
        let mut focus = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("并行对局", "Parallel games"))
                        .size(13.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(i18n::pick(
                        format!(
                            "● 进行中 {} 盘 · ✓ 已完成 {} 盘 · 并行 {} 路 · 结束一盘立即补位",
                            in_progress_count, completed_count, self.config.game.parallel_games
                        ),
                        format!(
                            "● {} in progress · ✓ {} finished · {} parallel slots",
                            in_progress_count, completed_count, self.config.game.parallel_games
                        ),
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
                if collapse_toggle_button(ui, collapsed) {
                    toggle = true;
                }
            });
            if collapsed {
                ui.label(
                    RichText::new(i18n::t(
                        "并行对局已收起；展开可查看并切换每盘棋谱/盘面。",
                        "Parallel games are collapsed; expand to view and switch each game.",
                    ))
                    .size(10.8)
                    .color(p.faint),
                );
            } else {
                // 按盘号列出本次对局任务里的全部对局（含已完成的旧盘）：
                // 进行中带琥珀色“进行中”徽标，已完成带“✓ 已完成”徽标与结果。
                let mut states: Vec<&ParallelGameState> = self.parallel_games.values().collect();
                states.sort_by_key(|state| state.game);
                for state in states {
                    let is_focus = self.current_game == Some(state.game);
                    let done = state.finished;
                    let (badge, badge_color) = if done {
                        ("✓ 已完成", p.jade)
                    } else {
                        ("● 进行中", p.amber)
                    };
                    egui::Frame::new()
                        .fill(if is_focus {
                            p.card_selected
                        } else if done {
                            p.panel_alt
                        } else {
                            p.panel
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_focus {
                                p.jade
                            } else if done {
                                p.border
                            } else {
                                p.amber
                            },
                        ))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(6, 3))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{:02}", state.game))
                                        .size(10.5)
                                        .monospace()
                                        .color(if is_focus { p.jade } else { p.faint }),
                                );
                                ui.label(
                                    RichText::new(badge).size(10.2).strong().color(badge_color),
                                );
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!("第 {} 轮", state.round),
                                        format!("R{}", state.round),
                                    ))
                                    .size(10.0)
                                    .color(p.faint),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{}  vs  {}",
                                            state.red.name, state.black.name
                                        ))
                                        .size(11.0)
                                        .color(p.text_soft),
                                    )
                                    .truncate(),
                                );
                                if let Some(last) = state.last_moves.last() {
                                    ui.label(
                                        RichText::new(&last.notation).size(10.5).color(p.muted),
                                    );
                                }
                                let side_to_move = state.board_position.side_to_move();
                                let (status, status_color) = if done {
                                    (state.result_label.clone(), p.text_soft)
                                } else {
                                    (
                                        i18n::pick(
                                            format!("{}行棋", side_to_move.label_zh()),
                                            format!(
                                                "{} to move",
                                                if side_to_move == Color::Red {
                                                    "Red"
                                                } else {
                                                    "Black"
                                                }
                                            ),
                                        ),
                                        p.text_soft,
                                    )
                                };
                                ui.label(RichText::new(status).size(10.5).color(status_color));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if is_focus {
                                        ui.label(
                                            RichText::new(i18n::t("当前查看", "Viewing"))
                                                .size(10.0)
                                                .color(p.jade),
                                        );
                                    } else if ui.small_button(i18n::t("查看", "View")).clicked() {
                                        focus = Some(state.game);
                                    }
                                });
                            });
                        });
                }
            }
        });
        if toggle {
            self.toggle_section("board.parallel");
        }
        focus
    }

    fn league_display_schedule(&self) -> Vec<ScheduledSummary> {
        if let Ok(games) = self.config.schedule() {
            return games
                .into_iter()
                .map(|game| ScheduledSummary {
                    game: game.number,
                    round: game.round,
                    red: self
                        .config
                        .engines
                        .iter()
                        .find(|engine| engine.id == game.red_id)
                        .map(|engine| engine.name.clone())
                        .unwrap_or_else(|| game.red_id.clone()),
                    black: self
                        .config
                        .engines
                        .iter()
                        .find(|engine| engine.id == game.black_id)
                        .map(|engine| engine.name.clone())
                        .unwrap_or_else(|| game.black_id.clone()),
                })
                .collect();
        }
        self.match_schedule.clone()
    }

    /// 引擎联赛关系图：候选引擎为节点、每场对局为一条边（同一对多循环用弧线错开）。
    /// 边按已赛/进行中/待赛着色；悬停显示盘号与结果，点击返回盘号打开该盘。
    fn league_relation_graph(
        &self,
        ui: &mut Ui,
        schedule: &[ScheduledSummary],
        results: &HashMap<u32, (GameResult, String)>,
        live_games: &HashSet<u32>,
        points_by_name: &HashMap<String, f64>,
    ) -> Option<u32> {
        let p = theme::p();
        let mut names: Vec<String> = Vec::new();
        for fixture in schedule {
            for name in [&fixture.red, &fixture.black] {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        if names.len() < 2 {
            return None;
        }
        let index_of: HashMap<String, usize> = names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), index))
            .collect();
        let count = names.len();
        let width = ui.available_width().max(520.0);
        let height = if count <= 2 {
            178.0
        } else if count <= 4 {
            300.0
        } else {
            350.0
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(4), p.panel_alt);
        painter.rect_stroke(
            rect.shrink(0.5),
            egui::CornerRadius::same(4),
            Stroke::new(1.0_f32, p.border),
            egui::StrokeKind::Inside,
        );
        let node_w = (width * 0.22).clamp(96.0, 172.0);
        let node_h = 44.0;
        let gx = ((rect.width() - node_w) * 0.5 - 22.0).max(48.0);
        let gy = ((rect.height() - node_h) * 0.5 - 30.0).max(34.0);
        let mut nodes: Vec<egui::Pos2> = Vec::with_capacity(count);
        for i in 0..count {
            let angle = if count == 2 {
                std::f32::consts::PI * i as f32
            } else {
                -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / count as f32
            };
            nodes.push(rect.center() + Vec2::new(angle.cos() * gx, angle.sin() * gy));
        }
        let mut pairs: std::collections::BTreeMap<(usize, usize), Vec<&ScheduledSummary>> =
            std::collections::BTreeMap::new();
        for fixture in schedule {
            let (Some(&red), Some(&black)) =
                (index_of.get(&fixture.red), index_of.get(&fixture.black))
            else {
                continue;
            };
            let pair = if red < black {
                (red, black)
            } else {
                (black, red)
            };
            pairs.entry(pair).or_default().push(fixture);
        }
        let mut edges: Vec<(u32, Vec<egui::Pos2>)> = Vec::new();
        for ((a, b), fixtures) in &pairs {
            let start = nodes[*a];
            let end = nodes[*b];
            let mid = start + (end - start) * 0.5;
            let delta = end - start;
            let length = delta.length();
            let perp = if length > 1.0 {
                Vec2::new(-delta.y / length, delta.x / length)
            } else {
                Vec2::ZERO
            };
            let legs = fixtures.len();
            for (leg_index, fixture) in fixtures.iter().enumerate() {
                let bend: f32 = if legs <= 1 {
                    0.0
                } else {
                    (leg_index as f32 - (legs as f32 - 1.0) * 0.5_f32) * 26.0_f32
                };
                let control = mid + perp * bend;
                let points: Vec<egui::Pos2> = (0..=24)
                    .map(|step| {
                        let t = step as f32 / 24.0;
                        let inv = 1.0 - t;
                        start + (control - start) * (2.0 * inv * t) + (end - start) * (t * t)
                    })
                    .collect();
                let result = results.get(&fixture.game).map(|(result, _)| *result);
                let live = live_games.contains(&fixture.game);
                let color = match result {
                    Some(GameResult::RedWin) => p.red_soft.gamma_multiply(0.72),
                    Some(GameResult::BlackWin) => p.jade.gamma_multiply(0.8),
                    Some(GameResult::Draw) => p.muted,
                    None if live => p.jade,
                    None => p.border_hi,
                };
                let stroke = Stroke::new(
                    if live {
                        2.2_f32
                    } else if result.is_some() {
                        1.6_f32
                    } else {
                        1.2_f32
                    },
                    color,
                );
                painter.add(egui::Shape::line(points.clone(), stroke));
                edges.push((fixture.game, points));
            }
        }
        let pointer = response.hover_pos();
        let mut hovered: Option<u32> = None;
        if let Some(pointer) = pointer {
            let mut nearest = 10.0_f32;
            for (game, points) in &edges {
                for segment in points.windows(2) {
                    let distance = point_to_segment_distance(pointer, segment[0], segment[1]);
                    if distance < nearest {
                        nearest = distance;
                        hovered = Some(*game);
                    }
                }
            }
        }
        if let Some(game) = hovered {
            if let Some((_, points)) = edges.iter().find(|(game_number, _)| *game_number == game) {
                painter.add(egui::Shape::line(
                    points.clone(),
                    Stroke::new(3.0_f32, p.text_soft.gamma_multiply(0.65)),
                ));
            }
        }
        for (index, center) in nodes.iter().enumerate() {
            let node_rect = egui::Rect::from_center_size(*center, Vec2::new(node_w, node_h));
            painter.rect_filled(node_rect, egui::CornerRadius::same(5), p.panel);
            painter.rect_stroke(
                node_rect,
                egui::CornerRadius::same(5),
                Stroke::new(1.0_f32, p.border_hi),
                egui::StrokeKind::Inside,
            );
            painter.text(
                *center + Vec2::new(0.0, -6.0),
                Align2::CENTER_CENTER,
                truncate_chars(&names[index], 16),
                FontId::proportional(11.5),
                p.text,
            );
            if let Some(points) = points_by_name.get(&names[index]) {
                painter.text(
                    *center + Vec2::new(0.0, 10.0),
                    Align2::CENTER_CENTER,
                    i18n::pick(format!("{points:.1} 分"), format!("{points:.1} pts")),
                    FontId::proportional(9.5),
                    p.muted,
                );
            }
        }
        if let Some(game) = hovered {
            if let Some(fixture) = schedule.iter().find(|fixture| fixture.game == game) {
                let state = if let Some((result, detail)) = results.get(&game) {
                    i18n::pick(
                        format!("已结束 · {}（{}）", result.label_zh(), detail),
                        format!("Finished · {} ({detail})", result.pgn()),
                    )
                } else if live_games.contains(&game) {
                    i18n::t("进行中", "Live").to_string()
                } else {
                    i18n::t("待赛", "Scheduled").to_string()
                };
                response.clone().on_hover_text(i18n::pick(
                    format!(
                        "第 {} 盘 · 第 {} 轮\n红：{}  vs  黑：{}\n{}\n点击查看该盘",
                        game, fixture.round, fixture.red, fixture.black, state
                    ),
                    format!(
                        "Game {} · round {}\nRed: {}  vs  Black: {}\n{}\nClick to view this game",
                        game, fixture.round, fixture.red, fixture.black, state
                    ),
                ));
            }
        }
        if response.clicked() {
            return hovered;
        }
        None
    }

    fn league_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let standings_collapsed = self.section_collapsed("league.standings");
        let fixtures_collapsed = self.section_collapsed("league.fixtures");
        let locked = self.is_locked();
        let mut draft = self.config.game.league.clone();
        let mut apply = false;
        let mut start = false;
        let engine_count = self.config.selected.len();
        let applied_league = self.config.game.league.clone();
        let applied_total = self.config.game.total_games;
        let applied_parallel = self.config.game.parallel_games;
        let mut parallel_draft = applied_parallel;
        let schedule = self.league_display_schedule();
        let mut standings = self.scoreboard.clone();
        standings.sort_by(|a, b| {
            b.points
                .partial_cmp(&a.points)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.wins.cmp(&a.wins))
                .then_with(|| a.losses.cmp(&b.losses))
                .then_with(|| a.name.cmp(&b.name))
        });
        let results: std::collections::HashMap<u32, (GameResult, String)> = self
            .history
            .iter()
            .map(|row| (row.game, (row.result, row.reason_label.clone())))
            .collect();
        let points_by_name: std::collections::HashMap<String, f64> = standings
            .iter()
            .map(|row| (row.name.clone(), row.points))
            .collect();
        let current_game = self.current_game;
        let phase = self.phase;
        let match_active = matches!(
            phase,
            Phase::Initializing | Phase::Running | Phase::Pausing | Phase::Paused | Phase::Stopping
        );
        let mut live_games: std::collections::HashSet<u32> = if match_active {
            self.parallel_games
                .iter()
                .filter(|(_, state)| !state.finished)
                .map(|(game, _)| *game)
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        if let Some(game) = current_game {
            if match_active {
                live_games.insert(game);
            }
        }
        let finished_games = self.finished_games;
        let total_games = self.total_games;
        let legs_label = |legs: u32| -> String {
            match legs {
                1 => i18n::t(
                    "单循环（每对 1 盘）",
                    "Single round robin (1 game per pair)",
                )
                .into(),
                2 => i18n::t(
                    "双循环（每对 2 盘）",
                    "Double round robin (2 games per pair)",
                )
                .into(),
                3 => i18n::t(
                    "三循环（每对 3 盘）",
                    "Triple round robin (3 games per pair)",
                )
                .into(),
                4 => i18n::t(
                    "四循环（每对 4 盘）",
                    "Quadruple round robin (4 games per pair)",
                )
                .into(),
                other => format!("{other} 次循环"),
            }
        };
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("引擎联赛", "Engine League"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                let (status, status_color) = match phase {
                    Phase::Running | Phase::Initializing | Phase::Pausing | Phase::Paused
                    | Phase::Stopping => (i18n::t("进行中", "Live"), p.jade),
                    Phase::Finished => (i18n::t("已结束", "Finished"), p.text_soft),
                    Phase::Idle if finished_games > 0 && finished_games < total_games => {
                        (i18n::t("未完成", "Unfinished"), p.amber)
                    }
                    Phase::Idle => (i18n::t("筹备中", "Setup"), p.muted),
                };
                ui.label(RichText::new(format!("· {status}")).size(11.5).color(status_color));
                let applied = applied_league.enabled;
                ui.label(
                    RichText::new(if applied {
                        i18n::t("联赛轮转编排", "Round-robin league")
                    } else {
                        i18n::t("自定义循环", "Custom schedule")
                    })
                    .size(10.5)
                    .color(p.faint),
                );
            });
            ui.label(
                RichText::new(i18n::t(
                    "赛事流程：① 勾选至少 2 个引擎　② 设置联赛名称与循环次数　③ 应用联赛设置　④ 开始对战，积分榜与赛程自动更新。",
                    "Flow: 1) select at least two engines  2) name the league and choose legs  3) apply the league setup  4) start and follow the live table and fixtures.",
                ))
                .size(10.8)
                .color(p.muted),
            );
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(5.0);
            if locked {
                ui.label(
                    RichText::new(i18n::pick(
                        format!(
                            "当前联赛：{}　·　并行 {} 盘",
                            applied_league.name, applied_parallel
                        ),
                        format!(
                            "Current league: {}  ·  {} parallel games",
                            applied_league.name, applied_parallel
                        ),
                    ))
                    .size(11.5)
                    .color(p.text_soft),
                );
            } else {
                ui.checkbox(
                    &mut draft.enabled,
                    i18n::t("启用联赛轮转编排", "Enable round-robin league schedule"),
                )
                .on_hover_text(i18n::t(
                    "启用后总盘数固定为 每对引擎循环次数 × 组合数，并按轮编排；关闭则恢复自定义总盘数的普通循环。",
                    "When enabled, total games = legs × pairs and fixtures are grouped into proper rounds. Turn off to use the custom schedule again.",
                ));
                if draft.enabled {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(i18n::t("联赛名称", "League name"))
                                .size(11.0)
                                .color(p.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut draft.name)
                                .desired_width(170.0)
                                .hint_text(i18n::t("例如：春季联赛", "e.g. Spring League")),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(i18n::t("赛制", "Format"))
                                .size(11.0)
                                .color(p.muted),
                        );
                        egui::ComboBox::from_id_salt("league_legs_combo")
                            .selected_text(legs_label(draft.legs))
                            .width(190.0)
                            .show_ui(ui, |ui| {
                                for legs in 1..=4 {
                                    ui.selectable_value(&mut draft.legs, legs, legs_label(legs));
                                }
                            });
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(i18n::t("同时对局", "Parallel"))
                                .size(11.0)
                                .color(p.muted),
                        );
                        ui.add(
                            egui::DragValue::new(&mut parallel_draft)
                                .range(1..=8)
                                .speed(1.0),
                        )
                        .on_hover_text(i18n::t(
                            "同时进行 1～8 盘；一盘结束立即补下一盘，各盘独立局面/引擎，成绩按赛程顺序统一记分。",
                            "Run 1–8 games per batch; each game has its own board/engines, and the whole batch is committed in schedule order afterwards.",
                        ));
                    });
                    let expected = (engine_count >= 2)
                        .then(|| draft.total_games(engine_count).ok())
                        .flatten();
                    let rounds = if engine_count >= 2 {
                        let per_leg = if engine_count % 2 == 0 {
                            engine_count as u32 - 1
                        } else {
                            engine_count as u32
                        };
                        per_leg * draft.legs
                    } else {
                        0
                    };
                    match expected {
                        Some(expected) => {
                            ui.label(
                                RichText::new(i18n::pick(
                                    format!(
                                        "{engine_count} 位棋手 · {rounds} 轮 · 共 {expected} 场（当前总盘数 {applied_total}）"
                                    ),
                                    format!(
                                        "{engine_count} players · {rounds} rounds · {expected} games (current total {applied_total})"
                                    ),
                                ))
                                .size(11.0)
                                .color(if applied_league.enabled && applied_total == expected {
                                    p.text_soft
                                } else {
                                    p.amber
                                }),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new(i18n::t(
                                    "请先在左侧勾选至少两个引擎，再应用联赛设置。",
                                    "Select at least two engines on the left before applying the league setup.",
                                ))
                                .size(11.0)
                                .color(p.amber),
                            );
                        }
                    }
                } else {
                    ui.label(
                        RichText::new(i18n::t(
                            "未启用联赛编排：当前仍按“对战设置”的总盘数循环。启用后会按圆桌轮转分组，每轮每位棋手最多一盘。",
                            "Round-robin scheduling is off: the match uses the custom total from Match settings. Enable it to group fixtures into rounds with each player appearing at most once per round.",
                        ))
                        .size(10.8)
                        .color(p.muted),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let can_apply = !draft.enabled
                        || (engine_count >= 2
                            && draft.validate().is_ok()
                            && draft.total_games(engine_count).is_ok());
                    if ui
                        .add_enabled(
                            can_apply,
                            primary_button(
                                if draft.enabled {
                                    i18n::t("应用联赛设置", "Apply league setup")
                                } else {
                                    i18n::t("保存并退出联赛编排", "Save & leave league mode")
                                },
                                150.0,
                            ),
                        )
                        .on_hover_text(i18n::t(
                            "应用后会按当前勾选引擎与循环次数重写总盘数，并生成轮转赛程；下一场开始时生效。",
                            "Apply rewrites total games from the selected engines and legs and generates round-robin fixtures for the next match.",
                        ))
                        .clicked()
                    {
                        apply = true;
                    }
                    let league_ready = applied_league.enabled
                        && engine_count >= 2
                        && applied_league
                            .total_games(engine_count)
                            .ok()
                            .is_some_and(|expected| expected == applied_total)
                        && draft == applied_league
                        && parallel_draft == applied_parallel;
                    if ui
                        .add_enabled(!locked && league_ready, secondary_button(i18n::t("开始联赛", "Start league"), 110.0))
                        .on_hover_text(i18n::t(
                            "使用已应用的联赛赛程开始对战（顶部“开始对战”效果相同）",
                            "Start with the applied league schedule (same as Start Match at the top)",
                        ))
                        .clicked()
                    {
                        start = true;
                    }
                    if draft != applied_league && !apply {
                        ui.label(
                            RichText::new(i18n::t("有尚未应用的修改", "Unapplied changes"))
                                .size(10.5)
                                .color(p.amber),
                        );
                    }
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("积分榜", "Standings"))
                        .size(13.0)
                        .strong()
                        .color(p.text_soft),
                );
                if collapse_toggle_button(ui, standings_collapsed) {
                    self.toggle_section("league.standings");
                }
                ui.label(
                    RichText::new(i18n::t("胜 1 · 和 0.5 · 负 0", "Win 1 · Draw 0.5 · Loss 0"))
                        .size(10.5)
                        .color(p.faint),
                );
                if finished_games > 0 {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("已赛 {finished_games} / {total_games}"),
                            format!("Played {finished_games} / {total_games}"),
                        ))
                        .size(10.5)
                        .color(p.muted),
                    );
                }
                if phase == Phase::Finished
                    && finished_games >= total_games
                    && !standings.is_empty()
                {
                    let champion = standings[0].name.clone();
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("冠军：{champion}"),
                            format!("Champion: {champion}"),
                        ))
                        .size(11.5)
                        .strong()
                        .color(p.amber),
                    );
                }
            });
            if standings.is_empty() {
                ui.label(
                    RichText::new(i18n::t(
                        "尚无积分。应用联赛设置并开始对战后，这里实时显示排名、胜和负与积分。",
                        "No standings yet. Apply a league setup and start playing to see rank, wins/draws/losses and points here.",
                    ))
                    .size(11.0)
                    .color(p.muted),
                );
            } else if !standings_collapsed {
                egui::Grid::new("league_standings_grid")
                    .striped(true)
                    .num_columns(7)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        for header in [
                            "#",
                            i18n::t("引擎", "Engine"),
                            i18n::t("场", "P"),
                            i18n::t("胜", "W"),
                            i18n::t("和", "D"),
                            i18n::t("负", "L"),
                            i18n::t("积分", "Pts"),
                        ] {
                            ui.label(
                                RichText::new(header)
                                    .size(10.3)
                                    .strong()
                                    .color(p.muted),
                            );
                        }
                        ui.end_row();
                        for (index, row) in standings.iter().enumerate() {
                            let rank = index + 1;
                            ui.label(
                                RichText::new(rank.to_string())
                                    .size(11.5)
                                    .strong()
                                    .color(if rank == 1 { p.amber } else { p.muted }),
                            );
                            ui.label(
                                RichText::new(&row.name)
                                    .size(11.8)
                                    .strong()
                                    .color(p.text),
                            );
                            for value in [row.games, row.wins, row.draws, row.losses] {
                                ui.label(
                                    RichText::new(value.to_string())
                                        .size(11.5)
                                        .monospace()
                                        .color(p.text_soft),
                                );
                            }
                            ui.label(
                                RichText::new(format!("{:.1}", row.points))
                                    .size(11.8)
                                    .strong()
                                    .monospace()
                                    .color(p.jade),
                            );
                            ui.end_row();
                        }
                    });
            }
            if schedule.len() >= 2 {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t("对战关系图", "Match graph"))
                            .size(13.0)
                            .strong()
                            .color(p.text_soft),
                    );
                    ui.label(
                        RichText::new(i18n::t(
                            "节点=引擎，连线=一场对局（多循环以弧线错开）；点击连线查看该盘",
                            "Nodes = engines, lines = games (legs are separate arcs); click a line to view that game",
                        ))
                        .size(10.5)
                        .color(p.faint),
                    );
                });
                if let Some(game) = self.league_relation_graph(
                    ui,
                    &schedule,
                    &results,
                    &live_games,
                    &points_by_name,
                ) {
                    self.open_game_view(game);
                }
                ui.label(
                    RichText::new(i18n::t(
                        "连线：红/蓝=红胜/黑胜，灰=和棋，亮蓝=进行中，暗灰=待赛；悬停看盘号与结果。已归档的盘点击后打开棋谱预览，内存中的盘切换主棋盘。",
                        "Lines: red/blue = Red/Black win, grey = draw, bright blue = live, dim = upcoming. Hover for game details; archived games open the record preview, in-memory games switch the main board.",
                    ))
                    .size(9.8)
                    .color(p.muted),
                );
            }
            if !schedule.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(5.0);
                let rounds_count = schedule.iter().map(|game| game.round).max().unwrap_or(0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t("赛程与结果", "Fixtures & results"))
                            .size(13.0)
                            .strong()
                            .color(p.text_soft),
                    );
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("{rounds_count} 轮 · {} 场", schedule.len()),
                            format!("{rounds_count} rounds · {} games", schedule.len()),
                        ))
                        .size(10.5)
                        .color(p.faint),
                    );
                    if collapse_toggle_button(ui, fixtures_collapsed) {
                        self.toggle_section("league.fixtures");
                    }
                });
                if !fixtures_collapsed {
                ScrollArea::vertical()
                    .id_salt("league_fixture_scroll")
                    .auto_shrink([false, false])
                    .max_height(250.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut current_round = 0;
                        for fixture in &schedule {
                            if fixture.round != current_round {
                                current_round = fixture.round;
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!("第 {} 轮", current_round),
                                        format!("Round {}", current_round),
                                    ))
                                    .size(10.5)
                                    .strong()
                                    .color(p.muted),
                                );
                            }
                            let live = live_games.contains(&fixture.game);
                            let (state, state_color) = if let Some((result, _detail)) =
                                results.get(&fixture.game)
                            {
                                let label = match result {
                                    GameResult::RedWin => i18n::t("红胜", "Red win"),
                                    GameResult::BlackWin => i18n::t("黑胜", "Black win"),
                                    GameResult::Draw => i18n::t("和棋", "Draw"),
                                };
                                (label.to_string(), p.text_soft)
                            } else if live {
                                (i18n::t("进行中", "Live").to_string(), p.jade)
                            } else if fixture.game <= finished_games {
                                (i18n::t("已结束", "Finished").to_string(), p.muted)
                            } else {
                                (i18n::t("待赛", "Scheduled").to_string(), p.faint)
                            };
                            egui::Frame::new()
                                .fill(if live { p.card_selected } else { Color32::TRANSPARENT })
                                .corner_radius(3.0)
                                .inner_margin(egui::Margin::symmetric(5, 2))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("#{:02}", fixture.game))
                                                .size(10.5)
                                                .monospace()
                                                .color(p.faint),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&fixture.red)
                                                    .size(11.0)
                                                    .color(p.red_soft),
                                            )
                                            .truncate(),
                                        );
                                        ui.label(RichText::new("vs").size(10.0).color(p.faint));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&fixture.black)
                                                    .size(11.0)
                                                    .color(p.jade),
                                            )
                                            .truncate(),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let response = ui.label(
                                                RichText::new(state)
                                                    .size(10.2)
                                                    .monospace()
                                                    .color(state_color),
                                            );
                                            if let Some((_result, detail)) =
                                                results.get(&fixture.game)
                                            {
                                                response.on_hover_text(detail);
                                            }
                                        });
                                    });
                                });
                        }
                    });
                }
            }
        });
        // 模块内的控件同样即时生效：勾选“启用联赛轮转编排”或改名称/赛制/
        // 并行盘数后，本帧立即写回配置并计算总盘数，不再要求额外点“应用”。
        if !locked && (draft != applied_league || parallel_draft != applied_parallel) {
            apply = true;
        }
        if apply {
            let count = self.config.selected.len();
            if draft.enabled {
                match draft.validate().and_then(|_| draft.total_games(count)) {
                    Ok(expected) => {
                        self.config.game.league = draft.clone();
                        self.config.game.total_games = expected;
                        self.config.game.parallel_games = parallel_draft;
                        self.match_schedule.clear();
                        self.dirty = true;
                        self.set_notice(
                            format!(
                                "已应用联赛设置「{}」：{} 位棋手，循环 {} 次，共 {} 场，并行 {} 盘；点击“开始联赛”开赛。",
                                draft.name.trim(),
                                count,
                                draft.legs,
                                expected,
                                parallel_draft
                            ),
                            false,
                        );
                    }
                    Err(error) => self.set_notice(format!("无法应用联赛设置：{error}"), true),
                }
            } else {
                self.config.game.league = draft.clone();
                self.config.game.parallel_games = parallel_draft;
                self.match_schedule.clear();
                self.dirty = true;
                self.set_notice(
                    "已保存并退出联赛编排；当前恢复为自定义总盘数循环赛。",
                    false,
                );
            }
        }
        if start {
            self.start_match();
        }
    }

    fn stats_settings_ui(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut game = self.config.game.clone();
        let mut changed = false;
        ui.separator();
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            field_label(ui, i18n::t("置信水平", "Confidence"), |ui| {
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut game.confidence)
                            .range(0.5..=0.999)
                            .speed(0.005)
                            .fixed_decimals(3),
                    )
                    .on_hover_text(i18n::t(
                        "Elo 置信区间使用的置信水平（默认 0.95 即 95%）",
                        "Confidence level for Elo intervals (0.95 = 95%)",
                    ))
                    .changed();
            });
            changed |= ui
                .checkbox(&mut game.sprt.enabled, i18n::t("启用 SPRT 提前停止", "Enable SPRT early stop"))
                .on_hover_text(i18n::t(
                    "恰好两个引擎时，LLR 越过下界/上界就提前结束整场对战",
                    "With exactly two engines, stop the whole match early once LLR crosses a boundary",
                ))
                .changed();
            if game.sprt.enabled {
                field_label(ui, "ELO0", |ui| {
                    changed |= ui
                        .add(egui::DragValue::new(&mut game.sprt.elo0).range(-1000.0..=1000.0).speed(0.5))
                        .changed();
                });
                field_label(ui, "ELO1", |ui| {
                    changed |= ui
                        .add(egui::DragValue::new(&mut game.sprt.elo1).range(-1000.0..=1000.0).speed(0.5))
                        .changed();
                });
                field_label(ui, "α", |ui| {
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut game.sprt.alpha)
                                .range(0.000_001..=0.2)
                                .speed(0.005)
                                .fixed_decimals(3),
                        )
                        .changed();
                });
                field_label(ui, "β", |ui| {
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut game.sprt.beta)
                                .range(0.000_001..=0.2)
                                .speed(0.005)
                                .fixed_decimals(3),
                        )
                        .changed();
                });
            }
        });
        ui.label(
            RichText::new(i18n::t(
                "Elo 以 50% 为基准，正值为相对对手有优势；全胜/全负时置信区间显示 ±∞。SPRT 仅恰好两个引擎时可用。",
                "Elo is relative to 50% and positive favors the engine; all wins/losses show ±∞. SPRT requires exactly two engines.",
            ))
            .size(10.5)
            .color(p.muted),
        );
        if changed {
            if let Err(error) = game.sprt.validate() {
                self.set_notice(error, true);
            } else if game.sprt.enabled && self.config.selected.len() != 2 {
                self.set_notice(
                    i18n::t(
                        "SPRT 仅在恰好选中两个引擎时可用；请先调整已选引擎。",
                        "SPRT requires exactly two selected engines; adjust your selection first.",
                    ),
                    true,
                );
            } else {
                self.config.game = game;
                self.dirty = true;
            }
        }
    }

    /// 双视角局势图：同一张图、同一组步数，同时画出红方视角与黑方视角两条
    /// 折线（互为镜像）。红线上扬=红优，蓝线（黑方视角）上扬=黑优；悬停查看
    /// 双方的评分、差值倍率与最佳着法。实时统计面板与棋谱复盘共用此函数。
    pub(super) fn draw_evaluation_chart(
        ui: &mut Ui,
        mut points: Vec<crate::events::EvaluationPoint>,
        current_step: Option<u32>,
        clickable: bool,
    ) -> Option<u32> {
        if points.is_empty() {
            return None;
        }
        // 外部导入的 JSON 可能不按步数排序；先按 ply 归一化，避免折线来回
        // 穿插形成的“锯齿”以及同一 x 上出现多个节点。
        points.sort_by_key(|point| point.ply);
        points.dedup_by_key(|point| point.ply);
        let p = theme::p();
        let desired = Vec2::new(ui.available_width().max(240.0), 172.0);
        let sense = if clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(desired, sense);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(4), p.panel_alt);
        painter.rect_stroke(
            rect.shrink(0.5),
            egui::CornerRadius::same(4),
            Stroke::new(1.0_f32, p.border),
            egui::StrokeKind::Inside,
        );
        let plot = egui::Rect::from_min_max(
            rect.min + Vec2::new(12.0, 26.0),
            rect.max - Vec2::new(12.0, 10.0),
        );
        let mid_y = plot.center().y;
        // 原生图表式网格：四等分水平参考线与中线。
        for (frac, stroke) in [
            (0.0, Stroke::new(1.0_f32, p.border)),
            (0.25, Stroke::new(0.7_f32, p.border.gamma_multiply(0.55))),
            (0.5, Stroke::new(1.0_f32, p.border_hi)),
            (0.75, Stroke::new(0.7_f32, p.border.gamma_multiply(0.55))),
            (1.0, Stroke::new(1.0_f32, p.border)),
        ] {
            let y = plot.top() + plot.height() * frac;
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                stroke,
            );
        }
        // 图例放在图表内侧左上角。
        let legend_y = rect.top() + 9.0;
        painter.line_segment(
            [
                egui::pos2(rect.left() + 13.0, legend_y),
                egui::pos2(rect.left() + 29.0, legend_y),
            ],
            Stroke::new(2.0_f32, p.red_soft),
        );
        painter.text(
            egui::pos2(rect.left() + 34.0, legend_y),
            Align2::LEFT_CENTER,
            i18n::t("红方视角", "Red perspective"),
            FontId::proportional(9.5),
            p.red_soft,
        );
        let black_legend_x = rect.left() + 105.0;
        painter.line_segment(
            [
                egui::pos2(black_legend_x, legend_y),
                egui::pos2(black_legend_x + 16.0, legend_y),
            ],
            Stroke::new(2.0_f32, p.jade),
        );
        painter.text(
            egui::pos2(black_legend_x + 21.0, legend_y),
            Align2::LEFT_CENTER,
            i18n::t("黑方视角", "Black perspective"),
            FontId::proportional(9.5),
            p.jade,
        );
        let max_abs = points
            .iter()
            .map(|pt| pt.plot_value().abs())
            .fold(50.0_f64, f64::max)
            .max(100.0);
        // 评估点按“走这一步之前”的 ply（moves.len()+1）记录；图表横轴统一
        // 显示“已经走了多少步”（ply-1），这样竖针与棋盘局面/回放步数一一对应。
        let point_step = |point: &crate::events::EvaluationPoint| point.ply.saturating_sub(1);
        let max_step_u32 = points
            .iter()
            .map(point_step)
            .max()
            .unwrap_or(0)
            .max(current_step.unwrap_or(0))
            .max(1);
        let max_step = max_step_u32 as f32;
        let current_target = current_step.map(|step| step.min(max_step_u32));
        let current_point = current_target.and_then(|target| {
            points
                .iter()
                .filter(|point| point_step(point) <= target)
                .max_by_key(|point| point_step(point))
                .or_else(|| {
                    points
                        .iter()
                        .min_by_key(|point| point_step(point).abs_diff(target))
                })
        });
        if let Some(point) = current_point {
            let red = point.display_for(Color::Red);
            let black = point.display_for(Color::Black);
            let label = if rect.width() >= 430.0 {
                i18n::pick(
                    format!("当前分数 红方视角 {red} · 黑方视角 {black}"),
                    format!("Current score  Red {red} · Black {black}"),
                )
            } else {
                i18n::pick(
                    format!("当前 {}", point.display()),
                    format!("Now {}", point.display()),
                )
            };
            painter.text(
                egui::pos2(rect.right() - 12.0, legend_y),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(9.2),
                p.amber,
            );
        } else {
            painter.text(
                egui::pos2(rect.right() - 12.0, legend_y),
                Align2::RIGHT_CENTER,
                i18n::t("正值为该方占优", "positive = that side is better"),
                FontId::proportional(9.0),
                p.faint,
            );
        }
        let x_for = |step: f32| plot.left() + plot.width() * (step / max_step).clamp(0.0, 1.0);
        let y_for = |value: f64| {
            let frac = (value / max_abs).clamp(-1.0, 1.0) as f32;
            mid_y - frac * (plot.height() * 0.44)
        };
        if let Some(target) = current_target {
            let x = x_for(target as f32);
            painter.line_segment(
                [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                Stroke::new(1.4_f32, p.amber.gamma_multiply(0.9)),
            );
            painter.circle_filled(egui::pos2(x, plot.top() + 1.5), 2.8, p.amber);
        }
        let red_line: Vec<egui::Pos2> = points
            .iter()
            .map(|pt| {
                egui::pos2(
                    x_for(point_step(pt) as f32),
                    y_for(pt.plot_value_for(Color::Red)),
                )
            })
            .collect();
        let black_line: Vec<egui::Pos2> = points
            .iter()
            .map(|pt| {
                egui::pos2(
                    x_for(point_step(pt) as f32),
                    y_for(pt.plot_value_for(Color::Black)),
                )
            })
            .collect();
        // 用单调三次 Hermite（PCHIP）把相邻节点连成平滑曲线：曲线严格经过
        // 每个真实节点，且不会在正值节点之间下冲到 0（也不会过冲超出相邻值）。
        for window in smooth_chart_curve(&red_line).windows(2) {
            painter.line_segment(
                [window[0], window[1]],
                Stroke::new(1.8_f32, p.red_soft.gamma_multiply(0.82)),
            );
        }
        for window in smooth_chart_curve(&black_line).windows(2) {
            painter.line_segment(
                [window[0], window[1]],
                Stroke::new(1.8_f32, p.jade.gamma_multiply(0.82)),
            );
        }
        for (red, black) in red_line.iter().zip(black_line.iter()) {
            painter.circle_filled(*red, 2.3, p.red_soft.gamma_multiply(0.85));
            painter.circle_filled(*black, 2.3, p.jade.gamma_multiply(0.85));
        }
        if let (Some(target), Some(point)) = (current_target, current_point) {
            let x = x_for(target as f32);
            let ry = y_for(point.plot_value_for(Color::Red));
            let by = y_for(point.plot_value_for(Color::Black));
            painter.circle_stroke(egui::pos2(x, ry), 4.3, Stroke::new(1.8_f32, p.red_soft));
            painter.circle_stroke(egui::pos2(x, by), 4.3, Stroke::new(1.8_f32, p.jade));
        }
        // 左侧刻度 / 方向文字；图例在上方，不占用这些轴标签。
        painter.text(
            egui::pos2(plot.left() + 4.0, plot.top() + 2.0),
            Align2::LEFT_TOP,
            i18n::pick(
                format!("红优 +{:.1}", max_abs / 100.0),
                format!("Red +{:.1}", max_abs / 100.0),
            ),
            FontId::monospace(9.0),
            p.red_soft,
        );
        painter.text(
            egui::pos2(plot.left() + 4.0, plot.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            i18n::pick(
                format!("黑优 +{:.1}", max_abs / 100.0),
                format!("Black +{:.1}", max_abs / 100.0),
            ),
            FontId::monospace(9.0),
            p.jade,
        );
        painter.text(
            egui::pos2(plot.right() - 4.0, plot.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            i18n::pick(
                format!("第 {} 步", max_step_u32),
                format!("step {}", max_step_u32),
            ),
            FontId::monospace(9.0),
            p.faint,
        );
        let mut hover_tip: Option<String> = None;
        if let Some(pointer) = response.hover_pos() {
            let step = (((pointer.x - plot.left()) / plot.width().max(1.0)) * max_step)
                .round()
                .clamp(0.0, max_step) as u32;
            if let Some(point) = points.iter().min_by_key(|pt| point_step(pt).abs_diff(step)) {
                let point_at = point_step(point);
                let x = x_for(point_at as f32);
                painter.line_segment(
                    [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                    Stroke::new(1.0_f32, p.border_hi),
                );
                let ry = y_for(point.plot_value_for(Color::Red));
                let by = y_for(point.plot_value_for(Color::Black));
                painter.circle_stroke(egui::pos2(x, ry), 4.5, Stroke::new(1.5_f32, p.red_soft));
                painter.circle_stroke(egui::pos2(x, by), 4.5, Stroke::new(1.5_f32, p.jade));
                let best = point
                    .best_notation
                    .clone()
                    .or_else(|| point.best_move.clone())
                    .unwrap_or_default();
                hover_tip = Some(i18n::pick(
                    format!(
                        "第 {} 步\n红方视角：{}（{}）\n黑方视角：{}（{}）\n最佳着法：{}",
                        point_at,
                        point.display_for(Color::Red),
                        point.plot_value_for(Color::Red) / 100.0,
                        point.display_for(Color::Black),
                        point.plot_value_for(Color::Black) / 100.0,
                        if best.is_empty() { "—" } else { best.as_str() },
                    ),
                    format!(
                        "Step {}\nRed perspective: {} ({:+.2})\nBlack perspective: {} ({:+.2})\nBest move: {}",
                        point_at,
                        point.display_for(Color::Red),
                        point.plot_value_for(Color::Red) / 100.0,
                        point.display_for(Color::Black),
                        point.plot_value_for(Color::Black) / 100.0,
                        if best.is_empty() { "—" } else { best.as_str() },
                    ),
                ));
            }
        }
        if let Some(mut tip) = hover_tip {
            if clickable {
                tip.push('\n');
                tip.push_str(i18n::t(
                    "点击跳到这个局面",
                    "Click to jump to this position",
                ));
            }
            response.clone().on_hover_text(tip);
        }
        if clickable {
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let step = (((pointer.x - plot.left()) / plot.width().max(1.0)) * max_step)
                        .round()
                        .clamp(0.0, max_step) as u32;
                    return Some(step);
                }
            }
        }
        None
    }

    fn diagnostics_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let entries_collapsed = self.section_collapsed("logs.entries");
        let mut toggle_entries = false;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("引擎日志与诊断", "Engine logs & diagnostics"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(i18n::pick(
                        format!("最近 {} 条", self.engine_diagnostics.len()),
                        format!("latest {}", self.engine_diagnostics.len()),
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
                if collapse_toggle_button(ui, entries_collapsed) {
                    toggle_entries = true;
                }
                let logs_dir = crate::engine_log::logs_dir(&self.config.resolved_output_dir(&self.base_dir));
                if ui.small_button(i18n::t("打开日志目录", "Open logs folder")).clicked() {
                    self.open_directory(&logs_dir);
                }
            });
            if entries_collapsed {
                ui.label(
                    RichText::new(i18n::t(
                        "日志与诊断已收起；展开后可查看每条崩溃诊断、最近输出和日志文件。",
                        "Logs and diagnostics are collapsed; expand to see crash reports, recent output and log files.",
                    ))
                    .size(10.8)
                    .color(p.faint),
                );
            } else {
            let locked = self.is_locked();
            let mut enabled = self.config.game.engine_logs;
            let toggle = ui
                .add_enabled(
                    !locked,
                    egui::Checkbox::new(
                        &mut enabled,
                        i18n::t("记录引擎日志与崩溃诊断", "Record engine logs & crash reports"),
                    ),
                )
                .on_hover_text(if locked {
                    i18n::t(
                        "对局进行中不可修改；停止或结束后再切换，下一场对新对局生效。",
                        "Locked while a match is running; stop it, then switch for the next match.",
                    )
                } else {
                    i18n::t(
                        "开启（默认）：原始通信写入 输出目录/logs，异常时写 logs/crashes。关闭：新对局不产生引擎日志或崩溃诊断文件。",
                        "On (default): raw communication is written to <output>/logs and failures to logs/crashes. Off: new games create no engine logs or crash reports.",
                    )
                });
            if toggle.changed() {
                self.config.game.engine_logs = enabled;
                self.dirty = true;
                self.set_notice(
                    if enabled {
                        i18n::t(
                            "已开启引擎日志记录：下一场对局起写入 输出目录/logs。",
                            "Engine log recording is on: the next match writes to <output>/logs.",
                        )
                    } else {
                        i18n::t(
                            "已关闭引擎日志记录：新对局不写入引擎日志，也不生成崩溃诊断文件。",
                            "Engine log recording is off: new matches write no engine logs or crash reports.",
                        )
                    },
                    false,
                );
            }
            ui.label(
                RichText::new(if self.config.game.engine_logs {
                    i18n::t(
                        "每盘每个引擎的原始通信日志保存在 输出目录/logs；超时、异常退出或非法着时在 logs/crashes 写入崩溃诊断。",
                        "Raw per-engine communication logs are written to <output>/logs; timeouts, crashes or illegal moves also produce a crash report in logs/crashes.",
                    )
                } else {
                    i18n::t(
                        "当前已关闭：新对局不会写入引擎原始日志，也不会生成崩溃诊断文件。开启后需开始新对局才生效。",
                        "Currently off: new matches write no raw engine logs or crash-report files. Turn it on, then start a new match.",
                    )
                })
                .size(10.8)
                .color(if self.config.game.engine_logs { p.muted } else { p.amber }),
            );
            if self.engine_diagnostics.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(if self.config.game.engine_logs {
                        i18n::t(
                            "尚无日志。开始对战后会显示每个引擎的日志文件。",
                            "No logs yet. Engine log files appear here once a match starts.",
                        )
                    } else {
                        i18n::t(
                            "引擎日志记录已关闭。开启开关并开始新对局后，这里会显示日志文件。",
                            "Engine log recording is off. Turn it on and start a new match to see log files here.",
                        )
                    })
                    .size(11.0)
                    .color(p.muted),
                );
                return;
            }
            ui.add_space(4.0);
            let diagnostics: Vec<EngineDiagnosticView> =
                self.engine_diagnostics.iter().rev().cloned().collect();
            let mut open_file: Option<String> = None;
            for item in &diagnostics {
                egui::Frame::new()
                    .fill(if item.crash_path.is_some() {
                        p.red_dim
                    } else {
                        p.panel_alt
                    })
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "#{} {} · {}",
                                    item.game,
                                    i18n::pick(
                                        if item.side == Color::Red { "红" } else { "黑" }.to_string(),
                                        if item.side == Color::Red { "Red" } else { "Black" }.to_string()
                                    ),
                                    item.name
                                ))
                                .size(11.2)
                                .strong()
                                .color(p.text),
                            );
                            if item.crash_path.is_some() {
                                ui.label(
                                    RichText::new(i18n::t("崩溃诊断", "Crash report"))
                                        .size(10.5)
                                        .strong()
                                        .color(p.red_soft),
                                );
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(&item.summary).size(10.8).color(p.text_soft),
                            )
                            .wrap(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button(i18n::t("打开日志", "Open log")).clicked() {
                                open_file = Some(item.log_path.clone());
                            }
                            if let Some(crash) = &item.crash_path {
                                if ui.small_button(i18n::t("打开崩溃报告", "Open crash report")).clicked() {
                                    open_file = Some(crash.clone());
                                }
                            }
                        });
                        if !item.tail.is_empty() {
                            let tail = item.tail.iter().rev().take(6).cloned().collect::<Vec<_>>().join("\n");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tail)
                                        .font(FontId::monospace(9.8))
                                        .color(p.faint),
                                )
                                .wrap(),
                            );
                        }
                    });
                ui.add_space(4.0);
            }
            if let Some(path) = open_file {
                self.open_file_path(Path::new(&path));
            }
            }
        });
        if toggle_entries {
            self.toggle_section("logs.entries");
        }
    }
}

fn zone_label(zone: ModuleZone) -> &'static str {
    match zone {
        ModuleZone::Left => i18n::t("左侧栏", "Left"),
        ModuleZone::Main => i18n::t("主区域", "Main"),
        ModuleZone::Right => i18n::t("右侧栏", "Right"),
    }
}

fn point_to_segment_distance(point: egui::Pos2, start: egui::Pos2, end: egui::Pos2) -> f32 {
    let segment = end - start;
    let length_squared = segment.length_sq();
    if length_squared <= 0.0001 {
        return point.distance(start);
    }
    let t = ((point - start).dot(segment) / length_squared).clamp(0.0, 1.0);
    point.distance(start + segment * t)
}

/// 单调三次 Hermite 插值（Fritsch–Carlson / PCHIP）。用于把局势图的离散
/// 评估节点连成平滑曲线：曲线经过所有真实节点，不越过相邻节点的值域，
/// 因此正值评估之间不会出现过冲/下探到 0 的假节点。
fn smooth_chart_curve(nodes: &[egui::Pos2]) -> Vec<egui::Pos2> {
    if nodes.len() < 3 {
        return nodes.to_vec();
    }
    let n = nodes.len();
    let mut h = Vec::with_capacity(n - 1);
    let mut delta = Vec::with_capacity(n - 1);
    for pair in nodes.windows(2) {
        let dx = pair[1].x - pair[0].x;
        h.push(dx);
        delta.push(if dx.abs() > f32::EPSILON {
            (pair[1].y - pair[0].y) / dx
        } else {
            0.0
        });
    }
    let mut slopes = vec![0.0_f32; n];
    let endpoint = |h0: f32, h1: f32, d0: f32, d1: f32| -> f32 {
        if h0 + h1 <= f32::EPSILON {
            return 0.0;
        }
        let mut value = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1);
        if value.signum() != d0.signum() {
            value = 0.0;
        } else if d0.signum() != d1.signum() && value.abs() > 3.0 * d0.abs() {
            value = 3.0 * d0;
        }
        value
    };
    slopes[0] = endpoint(h[0], h[1], delta[0], delta[1]);
    slopes[n - 1] = endpoint(h[n - 2], h[n - 3], delta[n - 2], delta[n - 3]);
    for i in 1..n - 1 {
        if delta[i - 1] == 0.0 || delta[i] == 0.0 || delta[i - 1].signum() != delta[i].signum() {
            slopes[i] = 0.0;
        } else {
            let w1 = 2.0 * h[i] + h[i - 1];
            let w2 = h[i] + 2.0 * h[i - 1];
            slopes[i] = (w1 + w2) / (w1 / delta[i - 1] + w2 / delta[i]);
        }
    }
    const SAMPLES_PER_SEGMENT: usize = 12;
    let mut out = Vec::with_capacity((n - 1) * SAMPLES_PER_SEGMENT + 1);
    for i in 0..n - 1 {
        if h[i] <= f32::EPSILON {
            out.push(nodes[i]);
            continue;
        }
        out.push(nodes[i]);
        for step in 1..SAMPLES_PER_SEGMENT {
            let t = step as f32 / SAMPLES_PER_SEGMENT as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            let y = h00 * nodes[i].y
                + h10 * h[i] * slopes[i]
                + h01 * nodes[i + 1].y
                + h11 * h[i] * slopes[i + 1];
            out.push(egui::pos2(nodes[i].x + h[i] * t, y));
        }
    }
    out.push(nodes[n - 1]);
    out
}

/// 在评估序列中找出相邻两点评分变化（以兵/百分计）最大的一处，返回其 ply。
pub(super) fn biggest_evaluation_swing(
    points: &[crate::events::EvaluationPoint],
) -> Option<(u32, f64)> {
    let mut best: Option<(u32, f64)> = None;
    for pair in points.windows(2) {
        let swing = (pair[1].plot_value() - pair[0].plot_value()).abs() / 100.0;
        if best.map_or(true, |(_, current)| swing > current) {
            best = Some((pair[1].ply, swing));
        }
    }
    best
}

#[cfg(test)]
mod chart_smoothing_tests {
    use super::*;

    #[test]
    fn chart_smoothing_passes_every_node_without_dropping_to_zero() {
        let nodes = vec![
            egui::pos2(0.0, 100.0),
            egui::pos2(10.0, 106.0),
            egui::pos2(20.0, 100.0),
            egui::pos2(30.0, 94.0),
            egui::pos2(40.0, 101.0),
        ];
        let curve = smooth_chart_curve(&nodes);
        assert!(
            curve.len() > nodes.len(),
            "应插值出比原始节点更密的平滑曲线"
        );
        for node in &nodes {
            assert!(
                curve
                    .iter()
                    .any(|point| (point.x - node.x).abs() < 0.01
                        && (point.y - node.y).abs() < 0.01),
                "曲线必须经过每个真实节点: {node:?}"
            );
        }
        let lowest = curve
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        let highest = curve
            .iter()
            .map(|point| point.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            lowest >= 94.0 - 0.01 && highest <= 106.0 + 0.01,
            "PCHIP 不应在正值节点之间过冲到 0：y ∈ [{lowest}, {highest}]"
        );
        let flat = vec![
            egui::pos2(0.0, 50.0),
            egui::pos2(5.0, 50.0),
            egui::pos2(10.0, 50.0),
        ];
        assert!(
            smooth_chart_curve(&flat)
                .iter()
                .all(|point| (point.y - 50.0).abs() < 0.001),
            "持平节点应保持水平，不应掉到 0"
        );
    }
}
