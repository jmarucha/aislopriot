use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};

use crate::assets::{EMBEDDED_DECKS, GAMES, game_display_name};
use crate::cards::{CardRenderer, CardVisual};
use crate::engine::{
    AisleriotEngine, Card, FEATURE_DEALABLE, FEATURE_DROPPABLE, FEATURE_SCORES_DISABLED,
    GameOption, GameOptionType, GameState, Slot, SlotType,
};

const FELT_COLOR: Color32 = Color32::from_rgb(16, 102, 48);
const FELT_DARK: Color32 = Color32::from_rgb(12, 82, 38);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct GameStats {
    wins: u32,
    losses: u32,
    best_time_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedConfig {
    last_game: String,
    deck_id: String,
    show_toolbar: bool,
    stats: HashMap<String, GameStats>,
}

impl Default for SavedConfig {
    fn default() -> Self {
        Self {
            last_game: "klondike".to_string(),
            deck_id: "anglo".to_string(),
            show_toolbar: true,
            stats: HashMap::new(),
        }
    }
}

struct PendingPress {
    slot_id: i32,
    card_idx: Option<usize>,
    press_pos: Pos2,
    card_offset: Vec2,
}

struct ActiveDrag {
    start_slot: i32,
    cards: Vec<Card>,
    card_offset: Vec2,
    current_pos: Pos2,
    step_y: f32,
}

struct LastClick {
    slot_id: i32,
    time: Instant,
}

struct ComputedSlot {
    slot_id: i32,
    base_rect: Rect,
    card_rects: Vec<Rect>,
    bounding_rect: Rect,
    step_y: f32,
}

pub struct AisleriotApp {
    engine: AisleriotEngine,
    cards: CardRenderer,
    config: SavedConfig,
    config_path: Option<PathBuf>,

    pending_press: Option<PendingPress>,
    active_drag: Option<ActiveDrag>,
    last_click: Option<LastClick>,

    hint_message: Option<String>,
    hint_source_card: Option<(u8, u8)>, // (rank, suit)
    hint_dest_card: Option<(u8, u8)>,   // (rank, suit)
    hint_stock: bool,
    show_game_picker: bool,
    game_search: String,
    show_options_dialog: bool,
    cached_options: Vec<GameOption>,
    show_stats_dialog: bool,
    show_ms_deal_dialog: bool,
    ms_deal_input: String,
    recorded_end_for_current_game: bool,
    last_window_title: String,
}

impl AisleriotApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let config_path = directories::ProjectDirs::from("", "", "aislopriot")
            .map(|d| d.config_dir().join("config.json"));

        let config = config_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<SavedConfig>(&s).ok())
            .unwrap_or_default();

        let mut engine = AisleriotEngine::new();
        let initial_game = if crate::assets::get_game_source(&config.last_game).is_some() {
            config.last_game.clone()
        } else {
            "klondike".to_string()
        };

        if engine.load_game(&initial_game).is_ok() {
            let _ = engine.new_game();
        }

        let cards = CardRenderer::new(&config.deck_id);

        Self {
            engine,
            cards,
            config,
            config_path,
            pending_press: None,
            active_drag: None,
            last_click: None,
            hint_message: None,
            hint_source_card: None,
            hint_dest_card: None,
            hint_stock: false,
            show_game_picker: false,
            game_search: String::new(),
            show_options_dialog: false,
            cached_options: Vec::new(),
            show_stats_dialog: false,
            show_ms_deal_dialog: false,
            ms_deal_input: "1".to_string(),
            recorded_end_for_current_game: false,
            last_window_title: String::new(),
        }
    }

    fn save_config(&self) {
        if let Some(path) = &self.config_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&self.config) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    fn record_game_result_if_needed(&mut self, aborted: bool) {
        if self.recorded_end_for_current_game {
            return;
        }
        let state = self.engine.state();
        if aborted && state == GameState::Running {
            let entry = self
                .config
                .stats
                .entry(self.engine.game_id().to_string())
                .or_default();
            entry.losses += 1;
            self.recorded_end_for_current_game = true;
            self.save_config();
        } else if matches!(state, GameState::Won | GameState::Over) {
            let entry = self
                .config
                .stats
                .entry(self.engine.game_id().to_string())
                .or_default();
            if state == GameState::Won {
                entry.wins += 1;
                let secs = self.engine.elapsed_seconds();
                entry.best_time_secs = Some(match entry.best_time_secs {
                    Some(prev) => prev.min(secs),
                    None => secs,
                });
            } else {
                entry.losses += 1;
            }
            self.recorded_end_for_current_game = true;
            self.save_config();
        }
    }

    fn clear_hint(&mut self) {
        self.hint_message = None;
        self.hint_source_card = None;
        self.hint_dest_card = None;
        self.hint_stock = false;
    }

    fn request_hint(&mut self) {
        let msg = self.engine.get_hint();
        let (src, dst, stock) = Self::parse_hint_targets(&msg);
        self.hint_message = Some(msg);
        self.hint_source_card = src;
        self.hint_dest_card = dst;
        self.hint_stock = stock;
    }

    fn parse_hint_targets(msg: &str) -> (Option<(u8, u8)>, Option<(u8, u8)>, bool) {
        let lower = msg.to_lowercase();
        let ranks = [
            ("ace", 1u8),
            ("two", 2),
            ("three", 3),
            ("four", 4),
            ("five", 5),
            ("six", 6),
            ("seven", 7),
            ("eight", 8),
            ("nine", 9),
            ("ten", 10),
            ("jack", 11),
            ("queen", 12),
            ("king", 13),
        ];
        let suits = [
            ("clubs", 0u8),
            ("diamonds", 1),
            ("hearts", 2),
            ("spades", 3),
        ];

        let mut matches: Vec<(usize, (u8, u8))> = Vec::new();
        for &(rname, rval) in &ranks {
            for &(sname, sval) in &suits {
                let needle = format!("{} of {}", rname, sname);
                let mut start = 0;
                while let Some(pos) = lower[start..].find(&needle) {
                    let abs = start + pos;
                    matches.push((abs, (rval, sval)));
                    start = abs + needle.len();
                }
            }
        }
        if let Some(pos) = lower.find("black joker") {
            matches.push((pos, (0, 0)));
        }
        if let Some(pos) = lower.find("red joker") {
            matches.push((pos, (0, 1)));
        }
        matches.sort_by_key(|&(pos, _)| pos);

        let src = matches.first().map(|&(_, c)| c);
        let dst = matches.get(1).map(|&(_, c)| c);
        let stock = src.is_none()
            && (lower.contains("deal") || lower.contains("stock") || lower.contains("deck"));
        (src, dst, stock)
    }

    fn select_game(&mut self, game_id: &str) {
        self.record_game_result_if_needed(true);
        self.cancel_drag();
        self.clear_hint();
        self.recorded_end_for_current_game = false;
        if self.engine.load_game(game_id).is_ok() {
            let _ = self.engine.new_game();
            self.config.last_game = game_id.to_string();
            self.cached_options = self.engine.get_options();
            self.save_config();
        }
    }

    fn start_new_game(&mut self) {
        self.record_game_result_if_needed(true);
        self.cancel_drag();
        self.clear_hint();
        self.recorded_end_for_current_game = false;
        let _ = self.engine.new_game();
    }

    fn restart_game(&mut self) {
        self.cancel_drag();
        self.clear_hint();
        self.recorded_end_for_current_game = false;
        let _ = self.engine.restart_game();
    }

    fn start_ms_freecell_deal(&mut self, deal: u32) {
        self.record_game_result_if_needed(true);
        self.cancel_drag();
        self.clear_hint();
        self.recorded_end_for_current_game = false;
        if self.engine.new_ms_freecell_deal(deal).is_ok() {
            self.config.last_game = "freecell".to_string();
            self.cached_options = self.engine.get_options();
            self.save_config();
        }
    }

    fn cancel_drag(&mut self) {
        if let Some(drag) = self.active_drag.take() {
            self.engine
                .restore_cards_to_slot(drag.start_slot, &drag.cards);
            self.engine.discard_move();
        }
        self.pending_press = None;
    }

    fn try_send_to_foundation(&mut self, slot_id: i32) {
        self.clear_hint();

        // First try the game's built-in double-click handler (standard auto-move to foundation).
        self.engine.record_move(-1, &[]);
        if self.engine.button_double_clicked(slot_id) {
            self.engine.start_if_begin();
            self.engine.test_end_of_game();
            return;
        }
        self.engine.discard_move();

        // Fallback: explicitly try dropping the top card onto any foundation slot.
        let foundation_ids: Vec<i32> = self
            .engine
            .slots()
            .iter()
            .filter(|s| s.slot_type == SlotType::Foundation && s.id != slot_id)
            .map(|s| s.id)
            .collect();
        if foundation_ids.is_empty() {
            return;
        }

        let Some(slot) = self.engine.slots().iter().find(|s| s.id == slot_id) else {
            return;
        };
        let Some(&top_card) = slot.cards.last() else {
            return;
        };
        if top_card.face_down {
            return;
        }

        let old_cards = slot.cards.clone();
        let top_idx = old_cards.len() - 1;
        if !self.engine.drag_valid(slot_id, &[top_card]) {
            return;
        }

        let popped = self.engine.remove_cards_from_slot(slot_id, top_idx);
        self.engine.record_move(slot_id, &old_cards);
        for fid in foundation_ids {
            if self.engine.drop_cards(slot_id, fid, &popped) {
                self.engine.start_if_begin();
                self.engine.test_end_of_game();
                return;
            }
        }
        self.engine.restore_cards_to_slot(slot_id, &popped);
        self.engine.discard_move();
    }

    fn compute_layout(&self, board_rect: Rect, ppp: f32) -> (Vec2, (u32, u32), Vec<ComputedSlot>) {
        let snap = |v: f32| (v * ppp).round() / ppp;

        let gw = self.engine.width().max(1.0) as f32;
        let gh = self.engine.height().max(1.0) as f32;
        let aspect = self.cards.aspect_ratio().clamp(0.55, 0.85);

        let pad_x = 12.0_f32;
        let pad_y = 10.0_f32;
        let avail_w = (board_rect.width() - pad_x * 2.0).max(100.0);
        let avail_h = (board_rect.height() - pad_y * 2.0).max(100.0);

        // Compute slot cell step preserving aspect ratio
        let xstep_raw = avail_w / gw;
        let ystep_raw = avail_h / gh;

        let card_w_from_x = xstep_raw * 0.88;
        let card_h_from_y = ystep_raw * 0.88;

        let (card_w_raw, card_h_raw) = if card_w_from_x / aspect <= card_h_from_y {
            (card_w_from_x, card_w_from_x / aspect)
        } else {
            (card_h_from_y * aspect, card_h_from_y)
        };

        // Snap card dimensions to exact physical pixels for 1:1 crisp rendering
        let card_w_px = (card_w_raw * ppp).round().clamp(24.0, 1024.0);
        let card_h_px = (card_h_raw * ppp).round().clamp(32.0, 1440.0);
        let card_w = card_w_px / ppp;
        let card_h = card_h_px / ppp;

        let xslotstep = (card_w / 0.88).min(xstep_raw);
        let yslotstep = (card_h / 0.88).min(ystep_raw);

        let total_w = xslotstep * gw;
        let origin_x = board_rect.left() + pad_x + ((avail_w - total_w) * 0.5).max(0.0);
        let origin_y = board_rect.top() + pad_y;
        let xofs = (xslotstep - card_w) * 0.5;
        let yofs = (yslotstep - card_h) * 0.5;

        let mut computed = Vec::with_capacity(self.engine.slots().len());
        let card_size = Vec2::new(card_w, card_h);

        for slot in self.engine.slots() {
            let bx = snap(origin_x + (slot.x as f32) * xslotstep + xofs);
            let by = snap(origin_y + (slot.y as f32) * yslotstep + yofs);
            let base_rect = Rect::from_min_size(Pos2::new(bx, by), card_size);

            let (dx, dy) = Self::slot_card_steps(slot, card_size, base_rect, board_rect);
            let n = slot.cards.len();
            let exposed = if slot.expansion_depth > 0 && slot.expansion_depth < n {
                slot.expansion_depth
            } else {
                n
            };
            let stacked_count = n.saturating_sub(exposed);

            let mut card_rects = Vec::with_capacity(n);
            let mut bbox = base_rect;
            for i in 0..n {
                let offset_idx = i.saturating_sub(stacked_count) as f32;
                let rx = snap(bx + dx * offset_idx);
                let ry = snap(by + dy * offset_idx);
                let r = Rect::from_min_size(Pos2::new(rx, ry), card_size);
                bbox = bbox.union(r);
                card_rects.push(r);
            }

            computed.push(ComputedSlot {
                slot_id: slot.id,
                base_rect,
                card_rects,
                bounding_rect: bbox,
                step_y: if dy > 0.0 { dy } else { card_h * 0.22 },
            });
        }

        (card_size, (card_w_px as u32, card_h_px as u32), computed)
    }

    fn slot_card_steps(slot: &Slot, card_size: Vec2, base_rect: Rect, board_rect: Rect) -> (f32, f32) {
        let n = slot.cards.len();
        let exposed = if slot.expansion_depth > 0 && slot.expansion_depth < n {
            slot.expansion_depth
        } else {
            n
        };
        let steps = exposed.saturating_sub(1) as f32;

        if slot.expanded_down {
            let default_dy = slot.dy.map(|d| d as f32 * card_size.y).unwrap_or(card_size.y * 0.22);
            let dy = if steps > 0.0 {
                let max_h = (board_rect.bottom() - 8.0 - base_rect.bottom()).max(0.0);
                default_dy.min(max_h / steps).max(card_size.y * 0.06)
            } else {
                default_dy
            };
            (0.0, dy)
        } else if slot.expanded_right {
            let default_dx = slot.dx.map(|d| d as f32 * card_size.x).unwrap_or(card_size.x * 0.22);
            let dx = if steps > 0.0 {
                let max_w = (board_rect.right() - 8.0 - base_rect.right()).max(0.0);
                default_dx.min(max_w / steps).max(card_size.x * 0.06)
            } else {
                default_dx
            };
            (dx, 0.0)
        } else {
            (0.0, 0.0)
        }
    }

    fn hit_test(computed: &[ComputedSlot], pos: Pos2) -> Option<(i32, Option<usize>, Rect)> {
        // Iterate in reverse so later slots drawn on top win
        for cs in computed.iter().rev() {
            if !cs.bounding_rect.contains(pos) {
                continue;
            }
            for (idx, r) in cs.card_rects.iter().enumerate().rev() {
                if r.contains(pos) {
                    return Some((cs.slot_id, Some(idx), *r));
                }
            }
            if cs.base_rect.contains(pos) {
                return Some((cs.slot_id, None, cs.base_rect));
            }
        }
        None
    }

    fn best_drop_target(
        computed: &[ComputedSlot],
        drag_rect: Rect,
        start_slot: i32,
    ) -> Option<i32> {
        let mut best: Option<(i32, f32)> = None;
        for cs in computed {
            if cs.slot_id == start_slot {
                continue;
            }
            let target_rect = cs.card_rects.last().copied().unwrap_or(cs.base_rect);
            let inter = drag_rect.intersect(target_rect);
            if inter.is_positive() {
                let area = inter.width() * inter.height();
                if best.map(|(_, a)| area > a).unwrap_or(true) {
                    best = Some((cs.slot_id, area));
                }
            }
        }
        best.map(|(id, _)| id)
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.show_game_picker || self.show_ms_deal_dialog {
            return;
        }
        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::N) {
                self.start_new_game();
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::R) {
                self.restart_game();
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Z) {
                if i.modifiers.shift {
                    self.engine.redo();
                } else {
                    self.engine.undo();
                }
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Y) {
                self.engine.redo();
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::D) {
                self.engine.deal();
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::H) {
                self.request_hint();
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::O) {
                self.show_game_picker = true;
            }
        });
    }

    fn draw_menu_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::side_top_panel(&ctx.style())
            .inner_margin(egui::Margin::symmetric(10, 5));
        egui::TopBottomPanel::top("menu_bar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = Vec2::new(10.0, 5.0);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                egui::menu::bar(ui, |ui| {
                ui.menu_button("Game", |ui| {
                    if ui.button("New Game  (Ctrl+N)").clicked() {
                        self.start_new_game();
                        ui.close_menu();
                    }
                    if self.engine.game_id() == "freecell"
                        && ui.button("Numbered Game...").clicked()
                    {
                        self.show_ms_deal_dialog = true;
                        ui.close_menu();
                    }
                    if ui.button("Restart Game  (Ctrl+R)").clicked() {
                        self.restart_game();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Select Game...  (Ctrl+O)").clicked() {
                        self.show_game_picker = true;
                        ui.close_menu();
                    }
                    if ui.button("Statistics...").clicked() {
                        self.show_stats_dialog = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Control", |ui| {
                    if ui
                        .add_enabled(self.engine.can_undo(), egui::Button::new("Undo  (Ctrl+Z)"))
                        .clicked()
                    {
                        self.engine.undo();
                        self.clear_hint();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(self.engine.can_redo(), egui::Button::new("Redo  (Ctrl+Y)"))
                        .clicked()
                    {
                        self.engine.redo();
                        self.clear_hint();
                        ui.close_menu();
                    }
                    if (self.engine.features() & FEATURE_DEALABLE) != 0 {
                        ui.separator();
                        if ui
                            .add_enabled(self.engine.can_deal(), egui::Button::new("Deal  (Ctrl+D)"))
                            .clicked()
                        {
                            self.engine.deal();
                            self.clear_hint();
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.button("Hint  (Ctrl+H)").clicked() {
                        self.request_hint();
                        ui.close_menu();
                    }
                    if ui.button("Game Options...").clicked() {
                        self.cached_options = self.engine.get_options();
                        self.show_options_dialog = true;
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui
                        .checkbox(&mut self.config.show_toolbar, "Show Toolbar")
                        .changed()
                    {
                        self.save_config();
                    }
                    ui.separator();
                    ui.menu_button("Card Deck", |ui| {
                        for deck in EMBEDDED_DECKS {
                            let selected = self.cards.deck_id() == deck.id;
                            if ui.selectable_label(selected, deck.name).clicked() {
                                self.cards.set_deck(deck.id);
                                self.config.deck_id = deck.id.to_string();
                                self.save_config();
                                ui.close_menu();
                            }
                        }
                    });
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let title = match self.engine.ms_deal_number() {
                        Some(n) => format!("{} (#{})", game_display_name(self.engine.game_id()), n),
                        None => game_display_name(self.engine.game_id()),
                    };
                    ui.label(egui::RichText::new(title).strong());
                });
            });
        });
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context) {
        if !self.config.show_toolbar {
            return;
        }
        let frame = egui::Frame::side_top_panel(&ctx.style())
            .inner_margin(egui::Margin::symmetric(10, 6));
        egui::TopBottomPanel::top("toolbar")
            .frame(frame)
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = Vec2::new(12.0, 6.0);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                ui.horizontal(|ui| {
                if ui.button("New").clicked() {
                    self.start_new_game();
                }
                if ui.button("Restart").clicked() {
                    self.restart_game();
                }
                if ui.button("Select Game...").clicked() {
                    self.show_game_picker = true;
                }
                if self.engine.game_id() == "freecell" && ui.button("Deal #...").clicked() {
                    self.show_ms_deal_dialog = true;
                }
                ui.separator();
                if ui
                    .add_enabled(self.engine.can_undo(), egui::Button::new("Undo"))
                    .clicked()
                {
                    self.engine.undo();
                    self.clear_hint();
                }
                if ui
                    .add_enabled(self.engine.can_redo(), egui::Button::new("Redo"))
                    .clicked()
                {
                    self.engine.redo();
                    self.clear_hint();
                }
                if (self.engine.features() & FEATURE_DEALABLE) != 0 {
                    if ui
                        .add_enabled(self.engine.can_deal(), egui::Button::new("Deal"))
                        .clicked()
                    {
                        self.engine.deal();
                        self.clear_hint();
                    }
                }
                if ui.button("Hint").clicked() {
                    self.request_hint();
                }
            });
        });
    }

    fn draw_status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let left_text = if let Some(err) = self.engine.last_error() {
                    format!("Scheme error: {}", err)
                } else if let Some(hint) = &self.hint_message {
                    hint.clone()
                } else {
                    self.engine.status_message().to_string()
                };
                ui.label(left_text);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let secs = self.engine.elapsed_seconds();
                    ui.label(format!("Time: {:02}:{:02}", secs / 60, secs % 60));
                    if (self.engine.features() & FEATURE_SCORES_DISABLED) == 0 {
                        ui.separator();
                        ui.label(format!("Score: {}", self.engine.score()));
                    }
                });
            });
        });
    }

    fn draw_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_game_picker {
            let mut open = true;
            let mut chosen: Option<String> = None;
            egui::Window::new("Select Game")
                .open(&mut open)
                .default_size([360.0, 480.0])
                .resizable(true)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Search:");
                        ui.text_edit_singleline(&mut self.game_search);
                    });
                    ui.separator();
                    let query = self.game_search.to_lowercase();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for g in GAMES {
                            let display = game_display_name(g.id);
                            if !query.is_empty()
                                && !display.to_lowercase().contains(&query)
                                && !g.id.contains(&query)
                            {
                                continue;
                            }
                            let selected = self.engine.game_id() == g.id;
                            if ui.selectable_label(selected, &display).clicked() {
                                chosen = Some(g.id.to_string());
                            }
                        }
                    });
                });
            if let Some(id) = chosen {
                self.select_game(&id);
                self.show_game_picker = false;
            } else if !open {
                self.show_game_picker = false;
            }
        }

        if self.show_options_dialog {
            let mut open = true;
            let mut apply_change: Option<(u32, u32)> = None;
            egui::Window::new(format!("{} Options", game_display_name(self.engine.game_id())))
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    if self.cached_options.is_empty() {
                        ui.label("This game has no configurable options.");
                    } else {
                        // Track radio groups
                        let mut i = 0;
                        while i < self.cached_options.len() {
                            if self.cached_options[i].option_type == GameOptionType::Check {
                                let opt = &mut self.cached_options[i];
                                if ui.checkbox(&mut opt.set, &opt.display_name).changed() {
                                    apply_change = Some((
                                        opt.value,
                                        if opt.set { opt.value } else { 0 },
                                    ));
                                }
                                i += 1;
                            } else {
                                // Contiguous radio group
                                let start = i;
                                let mut group_mask = 0u32;
                                while i < self.cached_options.len()
                                    && self.cached_options[i].option_type == GameOptionType::Radio
                                {
                                    group_mask |= self.cached_options[i].value;
                                    i += 1;
                                }
                                for opt in &self.cached_options[start..i] {
                                    if ui.radio(opt.set, &opt.display_name).clicked() && !opt.set {
                                        apply_change = Some((group_mask, opt.value));
                                    }
                                }
                                ui.separator();
                            }
                        }
                    }
                });
            if let Some((mask, val)) = apply_change {
                self.engine.change_options(mask, val);
                self.cached_options = self.engine.get_options();
                self.start_new_game();
            }
            if !open {
                self.show_options_dialog = false;
            }
        }

        if self.show_stats_dialog {
            let mut open = true;
            egui::Window::new("Statistics")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let gid = self.engine.game_id();
                    let st = self.config.stats.get(gid).cloned().unwrap_or_default();
                    let played = st.wins + st.losses;
                    let pct = if played > 0 {
                        (st.wins as f32 * 100.0) / (played as f32)
                    } else {
                        0.0
                    };
                    ui.heading(game_display_name(gid));
                    ui.separator();
                    ui.label(format!("Games played: {}", played));
                    ui.label(format!("Wins: {} ({:.1}%)", st.wins, pct));
                    ui.label(format!("Losses: {}", st.losses));
                    if let Some(best) = st.best_time_secs {
                        ui.label(format!("Best time: {:02}:{:02}", best / 60, best % 60));
                    }
                    ui.separator();
                    if ui.button("Reset Stats for This Game").clicked() {
                        self.config.stats.remove(gid);
                        self.save_config();
                    }
                });
            if !open {
                self.show_stats_dialog = false;
            }
        }

        if self.show_ms_deal_dialog {
            let mut open = true;
            let mut start_deal: Option<u32> = None;
            egui::Window::new("Select Deal")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let resp = ui
                        .horizontal(|ui| {
                            ui.label("Deal #:");
                            ui.text_edit_singleline(&mut self.ms_deal_input)
                        })
                        .inner;
                    let parsed = self
                        .ms_deal_input
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|&n| (1..=1_000_000).contains(&n));

                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if let Some(n) = parsed {
                            start_deal = Some(n);
                        }
                    }

                    ui.add_space(6.0);
                    if ui
                        .add_enabled(parsed.is_some(), egui::Button::new("Play Deal"))
                        .clicked()
                    {
                        start_deal = parsed;
                    }
                });
            if let Some(n) = start_deal {
                self.start_ms_freecell_deal(n);
                self.show_ms_deal_dialog = false;
            } else if !open {
                self.show_ms_deal_dialog = false;
            }
        }
    }
}

impl eframe::App for AisleriotApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let desired_title = match self.engine.ms_deal_number() {
            Some(n) => format!(
                "AiSlopRiot - {} (#{})",
                game_display_name(self.engine.game_id()),
                n
            ),
            None => format!("AiSlopRiot - {}", game_display_name(self.engine.game_id())),
        };
        if self.last_window_title != desired_title {
            self.last_window_title = desired_title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(desired_title));
        }

        if self.engine.poll_delayed_call() {
            ctx.request_repaint();
        }
        if self.engine.state() == GameState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        self.handle_shortcuts(ctx);
        self.draw_menu_bar(ctx);
        self.draw_toolbar(ctx);
        self.draw_status_bar(ctx);

        let panel_frame = egui::Frame::NONE.fill(FELT_COLOR);
        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ctx, |ui| {
                let board_rect = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(board_rect, Sense::click_and_drag());
                let ppp = ctx.pixels_per_point();

                let (card_size, _, computed) = self.compute_layout(board_rect, ppp);

                // Handle pointer interactions on board
                let pointer_pos = ctx.input(|i| i.pointer.interact_pos());
                let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
                let primary_down = ctx.input(|i| i.pointer.primary_down());
                let primary_released = ctx.input(|i| i.pointer.primary_released());
                let secondary_clicked = ctx.input(|i| i.pointer.secondary_clicked());

                if secondary_clicked && response.hovered() && self.active_drag.is_none() {
                    if let Some(pos) = pointer_pos {
                        if let Some((slot_id, Some(_), _)) = Self::hit_test(&computed, pos) {
                            self.try_send_to_foundation(slot_id);
                        }
                    }
                }

                if primary_pressed && response.hovered() {
                    if let Some(pos) = pointer_pos {
                        if let Some((slot_id, card_idx, hit_rect)) = Self::hit_test(&computed, pos) {
                            self.pending_press = Some(PendingPress {
                                slot_id,
                                card_idx,
                                press_pos: pos,
                                card_offset: pos - hit_rect.min,
                            });
                        }
                    }
                }

                // Promote pending press to drag once pointer moves > 5px
                if primary_down {
                    if let (Some(pos), Some(pending)) = (pointer_pos, &self.pending_press) {
                        if pos.distance(pending.press_pos) > 5.0 {
                            let slot_id = pending.slot_id;
                            let card_idx_opt = pending.card_idx;
                            let card_offset = pending.card_offset;
                            self.pending_press = None;

                            if let Some(card_idx) = card_idx_opt {
                                if let Some(slot) =
                                    self.engine.slots().iter().find(|s| s.id == slot_id)
                                {
                                    if card_idx < slot.cards.len() {
                                        let old_cards = slot.cards.clone();
                                        let to_drag = slot.cards[card_idx..].to_vec();
                                        if self.engine.drag_valid(slot_id, &to_drag) {
                                            let popped = self
                                                .engine
                                                .remove_cards_from_slot(slot_id, card_idx);
                                            self.engine.record_move(slot_id, &old_cards);
                                            let step_y = computed
                                                .iter()
                                                .find(|c| c.slot_id == slot_id)
                                                .map(|c| c.step_y)
                                                .unwrap_or(card_size.y * 0.22);
                                            self.active_drag = Some(ActiveDrag {
                                                start_slot: slot_id,
                                                cards: popped,
                                                card_offset,
                                                current_pos: pos,
                                                step_y,
                                            });
                                            self.clear_hint();
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let (Some(pos), Some(drag)) = (pointer_pos, &mut self.active_drag) {
                        drag.current_pos = pos;
                    }
                }

                if primary_released {
                    if let Some(drag) = self.active_drag.take() {
                        let drag_rect =
                            Rect::from_min_size(drag.current_pos - drag.card_offset, card_size);
                        let target = Self::best_drop_target(&computed, drag_rect, drag.start_slot);
                        let mut dropped = false;
                        if let Some(end_slot) = target {
                            if self
                                .engine
                                .drop_cards(drag.start_slot, end_slot, &drag.cards)
                            {
                                self.engine.start_if_begin();
                                self.engine.test_end_of_game();
                                dropped = true;
                            }
                        }
                        if !dropped {
                            self.engine
                                .restore_cards_to_slot(drag.start_slot, &drag.cards);
                            self.engine.discard_move();
                        }
                    } else if let Some(pending) = self.pending_press.take() {
                        let slot_id = pending.slot_id;
                        let now = Instant::now();
                        let is_double = self
                            .last_click
                            .as_ref()
                            .map(|lc| {
                                lc.slot_id == slot_id
                                    && now.duration_since(lc.time).as_millis() < 350
                            })
                            .unwrap_or(false);

                        self.clear_hint();
                        self.engine.record_move(-1, &[]);
                        let acted = if is_double {
                            self.last_click = None;
                            self.engine.button_double_clicked(slot_id)
                        } else {
                            self.last_click = Some(LastClick { slot_id, time: now });
                            self.engine.button_clicked(slot_id)
                        };

                        if acted {
                            self.engine.start_if_begin();
                            self.engine.test_end_of_game();
                        } else {
                            self.engine.discard_move();
                        }
                    }
                }

                // Recompute layout if state changed during interaction
                let (card_size, (card_w_u32, card_h_u32), computed) =
                    self.compute_layout(board_rect, ppp);
                let painter = ui.painter_at(board_rect);

                // Determine highlighted drop target while dragging
                let highlight_slot = if let Some(drag) = &self.active_drag {
                    let drag_rect =
                        Rect::from_min_size(drag.current_pos - drag.card_offset, card_size);
                    Self::best_drop_target(&computed, drag_rect, drag.start_slot).filter(|&end_id| {
                        (self.engine.features() & FEATURE_DROPPABLE) == 0
                            || self.engine.drop_valid(drag.start_slot, end_id, &drag.cards)
                    })
                } else {
                    None
                };

                // Draw slots and cards
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let slots_snapshot: Vec<Slot> = self.engine.slots().to_vec();

                for (cs, slot) in computed.iter().zip(slots_snapshot.iter()) {
                    // Draw empty slot base
                    painter.rect_filled(cs.base_rect, 6.0, FELT_DARK);
                    painter.rect_stroke(
                        cs.base_rect,
                        6.0,
                        Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 45)),
                        StrokeKind::Inside,
                    );

                    if slot.cards.is_empty() {
                        if let Some(tex) =
                            self.cards
                                .get_texture(ctx, CardVisual::Slot, card_w_u32, card_h_u32)
                        {
                            painter.image(tex.id(), cs.base_rect, uv, Color32::WHITE);
                        }
                    } else {
                        let last_idx = slot.cards.len().saturating_sub(1);
                        for (idx, (card, &rect)) in
                            slot.cards.iter().zip(cs.card_rects.iter()).enumerate()
                        {
                            let vis = CardVisual::from_card(*card);
                            if let Some(tex) =
                                self.cards.get_texture(ctx, vis, card_w_u32, card_h_u32)
                            {
                                painter.image(tex.id(), rect, uv, Color32::WHITE);
                            }

                            if !card.face_down {
                                let key = (card.rank, card.suit);
                                if self.hint_source_card == Some(key) {
                                    painter.rect_filled(
                                        rect,
                                        6.0,
                                        Color32::from_rgba_unmultiplied(255, 230, 50, 50),
                                    );
                                    painter.rect_stroke(
                                        rect.expand(1.5),
                                        6.0,
                                        Stroke::new(3.5, Color32::from_rgb(255, 220, 40)),
                                        StrokeKind::Outside,
                                    );
                                } else if self.hint_dest_card == Some(key) && idx == last_idx {
                                    painter.rect_stroke(
                                        rect.expand(1.5),
                                        6.0,
                                        Stroke::new(3.0, Color32::from_rgb(80, 235, 160)),
                                        StrokeKind::Outside,
                                    );
                                }
                            }
                        }
                    }

                    if self.hint_stock && slot.slot_type == SlotType::Stock {
                        let hl = cs.card_rects.last().copied().unwrap_or(cs.base_rect);
                        painter.rect_filled(
                            hl,
                            6.0,
                            Color32::from_rgba_unmultiplied(255, 230, 50, 50),
                        );
                        painter.rect_stroke(
                            hl.expand(1.5),
                            6.0,
                            Stroke::new(3.5, Color32::from_rgb(255, 220, 40)),
                            StrokeKind::Outside,
                        );
                    }

                    if highlight_slot == Some(cs.slot_id) {
                        let hl = cs.card_rects.last().copied().unwrap_or(cs.base_rect);
                        painter.rect_stroke(
                            hl.expand(2.0),
                            6.0,
                            Stroke::new(3.0, Color32::from_rgb(255, 225, 80)),
                            StrokeKind::Outside,
                        );
                    }
                }

                // Draw dragged card stack on top
                if let Some(drag) = &self.active_drag {
                    let base = drag.current_pos - drag.card_offset;
                    for (i, &card) in drag.cards.iter().enumerate() {
                        let rx = (base.x * ppp).round() / ppp;
                        let ry = ((base.y + drag.step_y * (i as f32)) * ppp).round() / ppp;
                        let rect = Rect::from_min_size(Pos2::new(rx, ry), card_size);
                        // Subtle drop shadow
                        painter.rect_filled(
                            rect.translate(Vec2::new(4.0, 5.0)),
                            6.0,
                            Color32::from_rgba_unmultiplied(0, 0, 0, 90),
                        );
                        let vis = CardVisual::from_card(card);
                        if let Some(tex) = self.cards.get_texture(ctx, vis, card_w_u32, card_h_u32)
                        {
                            painter.image(tex.id(), rect, uv, Color32::WHITE);
                        }
                    }
                }

                // Check win / game-over banner
                let state = self.engine.state();
                if matches!(state, GameState::Won | GameState::Over) {
                    self.record_game_result_if_needed(false);
                    let title = if state == GameState::Won {
                        "You Won!"
                    } else {
                        "Game Over — No More Moves"
                    };
                    egui::Area::new(egui::Id::new("end_banner"))
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(ctx, |ui| {
                            egui::Frame::window(ui.style())
                                .inner_margin(20.0)
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.heading(title);
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            if ui.button("New Game").clicked() {
                                                self.start_new_game();
                                            }
                                            if ui.button("Restart").clicked() {
                                                self.restart_game();
                                            }
                                            if self.engine.can_undo()
                                                && ui.button("Undo Last Move").clicked()
                                            {
                                                self.engine.undo();
                                                self.recorded_end_for_current_game = false;
                                            }
                                        });
                                    });
                                });
                        });
                }
            });

        self.draw_dialogs(ctx);
    }
}
