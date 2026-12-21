//! 主页模块、左上角设置菜单、可交互棋盘、棋谱导入与云库界面。

use super::super::platform::pick_record_folder;
use super::*;
use crate::i18n;

impl GuiApp {
    // ───────────────────────── 左上角菜单栏（设置统一入口） ─────────────────────────

    fn menu_button(text: &str, active: bool, width: f32) -> egui::Button<'static> {
        let p = theme::p();
        egui::Button::new(RichText::new(text.to_string()).size(12.5).color(if active {
            p.jade
        } else {
            p.text_soft
        }))
        .fill(if active {
            p.card_selected
        } else {
            Color32::TRANSPARENT
        })
        .stroke(if active {
            Stroke::new(1.0_f32, p.jade_dim)
        } else {
            Stroke::NONE
        })
        .corner_radius(8.0)
        .min_size(Vec2::new(width, 30.0))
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
                            "停止整场对战；当前盘不保存，已完成棋谱保留",
                            "Stop the match. The current game is not saved; finished records are kept.",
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
                    .corner_radius(15.0)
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
            if self.send_control("stop") {
                self.pause_requested_ui = false;
                self.phase = Phase::Stopping;
                for thought in &mut self.thoughts {
                    thought.stop_thinking();
                }
                if let Some(run) = self.running.as_mut() {
                    run.stop_sent_at = Some(Instant::now());
                }
            }
        }
        if start_clicked {
            self.open_menu = None;
            self.start_match();
        }
    }

    pub(super) fn draw_menu_popup(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.open_menu else {
            return;
        };
        let p = theme::p();
        let width = match menu {
            MenuKind::Engines => 380.0,
            MenuKind::Match => 560.0,
            MenuKind::Records => 640.0,
            MenuKind::Board => 440.0,
            MenuKind::Theme => 420.0,
            MenuKind::Modules => 520.0,
            MenuKind::System => 500.0,
        };
        let mut close = false;
        // 不使用遮罩层：界面保持原亮度，弹窗内控件直接接收点击；
        // 顶部菜单在弹窗打开时仍可直接切换到另一个设置页。
        let top_bar_height = 48.0_f32;
        let mut popup_rect = None;
        egui::Area::new(egui::Id::new("enginepk_settings_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(16.0, 54.0))
            .show(ctx, |ui| {
                let response = egui::Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border_hi))
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(match menu {
                                    MenuKind::Engines => i18n::t("引擎设置", "Engine settings"),
                                    MenuKind::Match => i18n::t("对战设置", "Match settings"),
                                    MenuKind::Records => i18n::t("棋谱设置", "Record settings"),
                                    MenuKind::Board => i18n::t("棋盘设置", "Board settings"),
                                    MenuKind::Theme => i18n::t("主题设置", "Theme settings"),
                                    MenuKind::Modules => i18n::t("模块设置", "Module settings"),
                                    MenuKind::System => i18n::t("系统设置", "System settings"),
                                })
                                .size(15.5)
                                .strong()
                                .color(p.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(i18n::t("收起", "Close"))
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
                        ui.separator();
                        match menu {
                            MenuKind::Engines => self.menu_engines(ui),
                            MenuKind::Match => self.menu_match(ui),
                            MenuKind::Records => self.menu_records(ui),
                            MenuKind::Board => self.menu_board(ui),
                            MenuKind::Theme => self.menu_theme(ui),
                            MenuKind::Modules => self.menu_modules(ui),
                            MenuKind::System => self.menu_system(ui),
                        }
                    });
                popup_rect = Some(response.response.rect);
            });
        if !close && ctx.input(|input| input.pointer.any_pressed()) {
            if let Some(position) = ctx.input(|input| input.pointer.interact_pos()) {
                let inside_popup = popup_rect.map_or(false, |rect| rect.contains(position));
                if !inside_popup && position.y > top_bar_height {
                    close = true;
                }
            }
        }
        if close {
            self.open_menu = None;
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
                            "所有已选引擎合计恰好进行这么多盘",
                            "Play exactly this many games across all selected engines",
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
            ui.add_space(4.0);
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
            });
        });
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(p.panel_alt)
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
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
                    .size(10.8)
                    .color(p.muted),
                );
            });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(3.0);
        ui.label(
            RichText::new(i18n::t(
                "开局库 / 随机开局（按盘号确定性抽取，续赛可复现）",
                "Opening book / random opening (deterministic per game number; resumable)",
            ))
            .size(11.5)
            .strong()
            .color(p.text_soft),
        );
        ui.add_enabled_ui(!locked, |ui| {
            ui.horizontal_wrapped(|ui| {
                let previous_mode = game.opening.mode;
                egui::ComboBox::from_id_salt("menu_opening_mode")
                    .selected_text(i18n::pick(
                        previous_mode.label_zh().to_string(),
                        match previous_mode {
                            crate::opening::OpeningMode::Off => "Off (starting position)",
                            crate::opening::OpeningMode::Book => "Opening book",
                            crate::opening::OpeningMode::Random => "Random opening",
                        }
                        .to_string(),
                    ))
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut game.opening.mode,
                            crate::opening::OpeningMode::Off,
                            i18n::t("关闭（使用初始局面）", "Off (starting position)"),
                        );
                        ui.selectable_value(
                            &mut game.opening.mode,
                            crate::opening::OpeningMode::Book,
                            i18n::t("开局库（随机抽取 FEN）", "Opening book (random position)"),
                        );
                        ui.selectable_value(
                            &mut game.opening.mode,
                            crate::opening::OpeningMode::Random,
                            i18n::t("随机开局（随机走 N 步）", "Random opening (N plies)"),
                        );
                    });
                changed |= previous_mode != game.opening.mode;
                match game.opening.mode {
                    crate::opening::OpeningMode::Off => {}
                    crate::opening::OpeningMode::Book => {
                        let mut book = game.opening.book_path.clone().unwrap_or_default();
                        ui.add(
                            egui::TextEdit::singleline(&mut book)
                                .desired_width(270.0)
                                .hint_text(i18n::t(
                                    "开局库文件（FEN / moves 行；相对配置目录）",
                                    "Book file (FEN / moves lines; relative to config)",
                                )),
                        )
                        .on_hover_text(i18n::t(
                            "每行一个 FEN（可用 # 注释），或 moves h2e2 h9g7 ...",
                            "One FEN per line (optional # name), or moves h2e2 h9g7 ...",
                        ));
                        if ui.small_button(i18n::t("选择…", "Choose…")).clicked() {
                            if let Some(path) = super::super::platform::pick_record_file() {
                                book = path.to_string_lossy().into_owned();
                            }
                        }
                        changed |= game.opening.book_path.as_deref().unwrap_or("") != book;
                        game.opening.book_path = (!book.trim().is_empty()).then_some(book);
                    }
                    crate::opening::OpeningMode::Random => {
                        ui.label(
                            RichText::new(i18n::t("随机半回合数", "Random plies"))
                                .size(10.8)
                                .color(p.muted),
                        );
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut game.opening.random_plies)
                                    .range(1..=40)
                                    .speed(1.0),
                            )
                            .changed();
                    }
                }
                if game.opening.mode != crate::opening::OpeningMode::Off {
                    ui.label(
                        RichText::new(i18n::t("种子", "Seed"))
                            .size(10.8)
                            .color(p.muted),
                    );
                    changed |= ui
                        .add(egui::DragValue::new(&mut game.opening.seed).speed(1.0))
                        .changed();
                }
            });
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
                .corner_radius(10.0)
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
                                    i18n::t("墨玉", "Ink Jade"),
                                    i18n::t("深墨绿底 · 玉色强调", "Dark ink green · jade accent"),
                                ),
                                "midnight" => (
                                    i18n::t("夜蓝", "Midnight"),
                                    i18n::t(
                                        "午夜蓝底 · 电光青强调",
                                        "Midnight blue · electric cyan accent",
                                    ),
                                ),
                                "cinnabar" => (
                                    i18n::t("朱砂", "Cinnabar"),
                                    i18n::t(
                                        "暖墨棕底 · 朱砂金强调",
                                        "Warm brown · cinnabar gold accent",
                                    ),
                                ),
                                "paper" => (
                                    i18n::t("宣纸", "Paper"),
                                    i18n::t(
                                        "浅宣纸底 · 墨绿强调",
                                        "Light paper · ink-green accent",
                                    ),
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
                "颜色主题与密度即时生效并保存；主题包含配套的棋盘、文字、强调色与浅色宣纸配色。",
                "Theme and density apply immediately and are saved. Each theme includes matching board, text and accent colors.",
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
                ui.add_space(7.0);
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
                    .corner_radius(8.0)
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
            .corner_radius(10.0)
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

    // ───────────────────────── 棋盘模块 ─────────────────────────

    fn board_module(&mut self, ui: &mut Ui) {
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
                    .corner_radius(9.0)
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
                if let Some(arrow) = self.visible_thinking_arrow() {
                    let thought = &self.thoughts[side.index()];
                    let step = thought
                        .arrow_label
                        .as_deref()
                        .filter(|label| !label.trim().is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| arrow.uci());
                    let detail = thought
                        .arrow_depth
                        .map(|depth| i18n::pick(format!(" · 深度 {depth}"), format!(" · depth {depth}")))
                        .unwrap_or_default();
                    egui::Frame::new()
                        .fill(p.jade_dark)
                        .corner_radius(9.0)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(i18n::pick(
                                    format!("思考箭头：{step}{detail}"),
                                    format!("Thinking arrow: {step}{detail}"),
                                ))
                                .size(10.5)
                                .color(p.jade),
                            )
                            .on_hover_text(i18n::t(
                                "箭头指向引擎前台搜索主变的首选着；后台思考时不会在真实棋盘上误画预测着法",
                                "The arrow points to the engine's top foreground PV move; pondering predictions are not drawn on the real board",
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
                        "支持 .pgn（可多局）、.json、.fen、.txt；UTF-8",
                        "Supports .pgn (multiple games), .json, .fen and .txt; UTF-8",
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
            });
            ui.label(
                RichText::new(i18n::t(
                    "支持：PGN（ICCS 坐标，可多局/Root FEN）、JSON（机斗棋谱或 FEN 数组）、FEN（每行一个）、TXT（机斗文本棋谱或 FEN 行）。",
                    "Supported: PGN (ICCS, multiple games / InitialFEN), JSON (Game records or FEN arrays), FEN (one per line), TXT (text records or FEN lines).",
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
            if !self.imported_positions.is_empty() {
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
                if !filtered.is_empty() {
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
                        "评估曲线（红方视角，正值为红优）· 悬停查看评估与最佳着法",
                        "Evaluation curve (Red's view; positive = Red better) · hover for score and best move",
                    ))
                    .size(11.5)
                    .strong()
                    .color(p.text_soft),
                );
                Self::draw_evaluation_chart(ui, view.evaluations.clone());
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
                                    if ui
                                        .selectable_label(
                                            red_selected,
                                            RichText::new(&notations[index]).size(12.0),
                                        )
                                        .clicked()
                                    {
                                        preview.step = index + 1;
                                        preview.auto_play = false;
                                    }
                                    if index + 1 < total {
                                        let black_selected = step == index + 2;
                                        if ui
                                            .selectable_label(
                                                black_selected,
                                                RichText::new(&notations[index + 1]).size(12.0),
                                            )
                                            .clicked()
                                        {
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
                        "当前盘评估曲线（红方视角）",
                        "Current game evaluation (Red's view)",
                    ))
                    .size(11.5)
                    .strong()
                    .color(p.text_soft),
                );
                Self::draw_evaluation_chart(ui, self.evaluation_points.values().cloned().collect());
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
    }

    /// 批量统计设置：置信水平与 SPRT 参数（对局运行中不显示，避免中途改假设）。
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

    /// 画一张评估曲线：横轴步数，纵轴为红方视角评分（兵卒/百分）。正值为红优，负值为黑优。
    pub(super) fn draw_evaluation_chart(ui: &mut Ui, points: Vec<crate::events::EvaluationPoint>) {
        if points.is_empty() {
            return;
        }
        let p = theme::p();
        let desired = Vec2::new(ui.available_width().max(240.0), 150.0);
        let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(8), p.panel_alt);
        let plot = egui::Rect::from_min_max(
            rect.min + Vec2::new(10.0, 8.0),
            rect.max - Vec2::new(10.0, 8.0),
        );
        let mid_y = plot.center().y;
        painter.line_segment(
            [
                egui::pos2(plot.left(), mid_y),
                egui::pos2(plot.right(), mid_y),
            ],
            Stroke::new(1.0_f32, p.border_hi),
        );
        let max_abs = points
            .iter()
            .map(|pt| pt.plot_value().abs())
            .fold(50.0_f64, f64::max)
            .max(100.0);
        let max_ply = points.iter().map(|pt| pt.ply).max().unwrap_or(1).max(1) as f32;
        let x_for = |ply: f32| plot.left() + plot.width() * (ply / max_ply);
        let y_for = |value: f64| {
            let frac = (value / max_abs).clamp(-1.0, 1.0) as f32;
            mid_y - frac * (plot.height() * 0.46)
        };
        // 红优区域淡红/黑优区域淡绿底色条，让方向更直观。
        let positive = egui::Rect::from_min_max(
            egui::pos2(plot.left(), plot.top()),
            egui::pos2(plot.right(), mid_y),
        );
        painter.rect_filled(
            positive,
            egui::CornerRadius::same(3),
            p.red_dim.gamma_multiply(0.35),
        );
        let mut line: Vec<egui::Pos2> = Vec::new();
        for point in &points {
            let x = x_for(point.ply as f32);
            let y = y_for(point.plot_value());
            if let Some(prev) = line.last() {
                painter.line_segment([*prev, egui::pos2(x, y)], Stroke::new(1.8_f32, p.jade));
            }
            line.push(egui::pos2(x, y));
        }
        for point in &points {
            let x = x_for(point.ply as f32);
            let y = y_for(point.plot_value());
            let color = if point.plot_value() >= 0.0 {
                p.red_soft
            } else {
                p.jade
            };
            painter.circle_filled(egui::pos2(x, y), 2.6, color);
        }
        painter.text(
            egui::pos2(plot.left() + 4.0, plot.top() + 2.0),
            Align2::LEFT_TOP,
            format!("红优 +{:.1}", max_abs / 100.0),
            FontId::monospace(9.5),
            p.red_soft,
        );
        painter.text(
            egui::pos2(plot.left() + 4.0, plot.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            format!("黑优 -{:.1}", max_abs / 100.0),
            FontId::monospace(9.5),
            p.jade,
        );
        painter.text(
            egui::pos2(plot.right() - 4.0, plot.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            i18n::pick(
                format!("第 {} 步", max_ply as u32),
                format!("ply {}", max_ply as u32),
            ),
            FontId::monospace(9.5),
            p.faint,
        );
        // 悬停查看某一步的评估与最佳着法。
        if let Some(pointer) = response.hover_pos() {
            let ply = (((pointer.x - plot.left()) / plot.width().max(1.0)) * max_ply)
                .round()
                .clamp(1.0, max_ply) as u32;
            if let Some(point) = points.iter().min_by_key(|pt| pt.ply.abs_diff(ply)) {
                let best = point
                    .best_notation
                    .clone()
                    .or_else(|| point.best_move.clone())
                    .unwrap_or_default();
                response.clone().on_hover_text(format!(
                    "第 {} 步 · {} · 最佳：{}",
                    point.ply,
                    point.display(),
                    if best.is_empty() {
                        "—"
                    } else {
                        best.as_str()
                    }
                ));
            }
        }
    }

    fn diagnostics_module(&mut self, ui: &mut Ui) {
        let p = theme::p();
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("引擎日志与诊断", "Engine logs & diagnostics"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                let logs_dir = crate::engine_log::logs_dir(&self.config.resolved_output_dir(&self.base_dir));
                if ui.small_button(i18n::t("打开日志目录", "Open logs folder")).clicked() {
                    self.open_directory(&logs_dir);
                }
            });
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
                    .corner_radius(7.0)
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
        });
    }
}

fn zone_label(zone: ModuleZone) -> &'static str {
    match zone {
        ModuleZone::Left => i18n::t("左侧栏", "Left"),
        ModuleZone::Main => i18n::t("主区域", "Main"),
        ModuleZone::Right => i18n::t("右侧栏", "Right"),
    }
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
