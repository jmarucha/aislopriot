use std::cell::Cell;
use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::assets::{API_SCM, SHIM_SCM, get_game_source};
use crate::s7::{self, s7_int, s7_pointer, s7_scheme};

pub const FEATURE_DROPPABLE: u32 = 1;
pub const FEATURE_SCORES_DISABLED: u32 = 2;
pub const FEATURE_DEALABLE: u32 = 4;

const LAMBDA_NEW_GAME: usize = 0;
const LAMBDA_BUTTON_PRESSED: usize = 1;
const LAMBDA_BUTTON_RELEASED: usize = 2;
const LAMBDA_BUTTON_CLICKED: usize = 3;
const LAMBDA_BUTTON_DOUBLE_CLICKED: usize = 4;
const LAMBDA_GAME_OVER: usize = 5;
const LAMBDA_WINNING_GAME: usize = 6;
const LAMBDA_HINT: usize = 7;
const LAMBDA_GET_OPTIONS: usize = 8;
const LAMBDA_APPLY_OPTIONS: usize = 9;
const LAMBDA_TIMEOUT: usize = 10;
const LAMBDA_DROPPABLE: usize = 11;
const LAMBDA_DEALABLE: usize = 12;
const N_LAMBDAS: usize = 13;

const LAMBDA_NAMES: [&str; N_LAMBDAS] = [
    "new-game",
    "button-pressed",
    "button-released",
    "button-clicked",
    "button-double-clicked",
    "game-over",
    "winning-game",
    "hint",
    "get-options",
    "apply-options",
    "timeout",
    "droppable",
    "dealable",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Card {
    pub rank: u8, // 0=joker, 1=ace, 2..10, 11=J, 12=Q, 13=K
    pub suit: u8, // 0=club, 1=diamond, 2=heart, 3=spade
    pub face_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotType {
    Unknown,
    Chooser,
    Foundation,
    Reserve,
    Stock,
    Tableau,
    Waste,
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub id: i32,
    pub slot_type: SlotType,
    /// Bottom card at index 0, top card at index len-1
    pub cards: Vec<Card>,
    pub x: f64,
    pub y: f64,
    pub expanded_down: bool,
    pub expanded_right: bool,
    pub expansion_depth: usize,
    pub dx: Option<f64>,
    pub dy: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameState {
    Uninitialised,
    Loaded,
    Begin,
    Running,
    Over,
    Won,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOptionType {
    Check,
    Radio,
}

#[derive(Debug, Clone)]
pub struct GameOption {
    pub display_name: String,
    pub option_type: GameOptionType,
    pub value: u32,
    pub set: bool,
}

struct ProtectedObj {
    ptr: s7_pointer,
    gc_loc: s7_int,
}

struct DelayedCall {
    callback: ProtectedObj,
    run_at: Instant,
}

struct SharedState {
    slots: Vec<Slot>,
    features: u32,
    state: GameState,
    score: String,
    status_message: String,
    can_undo: bool,
    can_redo: bool,
    can_deal: bool,
    timeout: i32,
    rng: StdRng,
    lambdas: [Option<ProtectedObj>; N_LAMBDAS],
    delayed_call: Option<DelayedCall>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            features: 0,
            state: GameState::Uninitialised,
            score: "0".to_string(),
            status_message: String::new(),
            can_undo: false,
            can_redo: false,
            can_deal: false,
            timeout: 0,
            rng: StdRng::from_entropy(),
            lambdas: std::array::from_fn(|_| None),
            delayed_call: None,
        }
    }

    fn get_slot_mut(&mut self, id: i32) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    fn get_slot(&self, id: i32) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }
}

thread_local! {
    static CURRENT_STATE: Cell<*mut SharedState> = const { Cell::new(std::ptr::null_mut()) };
}

struct StateGuard(*mut SharedState);

impl StateGuard {
    fn enter(state: &mut SharedState) -> Self {
        let prev = CURRENT_STATE.with(|c| {
            let p = c.get();
            c.set(state as *mut SharedState);
            p
        });
        Self(prev)
    }
}

impl Drop for StateGuard {
    fn drop(&mut self) {
        CURRENT_STATE.with(|c| c.set(self.0));
    }
}

unsafe fn with_state<R>(f: impl FnOnce(&mut SharedState) -> R) -> R {
    let ptr = CURRENT_STATE.with(|c| c.get());
    assert!(!ptr.is_null(), "s7 callback invoked outside engine context");
    f(&mut *ptr)
}

unsafe fn card_to_scm(sc: *mut s7_scheme, card: Card) -> s7_pointer {
    let face_up = if card.face_down {
        s7::s7_f(sc)
    } else {
        s7::s7_t(sc)
    };
    s7::s7_cons(
        sc,
        s7::s7_make_integer(sc, card.rank as s7_int),
        s7::s7_cons(
            sc,
            s7::s7_make_integer(sc, card.suit as s7_int),
            s7::s7_cons(sc, face_up, s7::s7_nil(sc)),
        ),
    )
}

unsafe fn scm_to_card(sc: *mut s7_scheme, p: s7_pointer) -> Card {
    let rank = s7::s7_integer(s7::s7_car(p)) as u8;
    let suit = s7::s7_integer(s7::s7_cadr(p)) as u8;
    let face_up = s7::s7_boolean(sc, s7::s7_caddr(p));
    Card {
        rank,
        suit,
        face_down: !face_up,
    }
}

unsafe fn deck_to_scm(sc: *mut s7_scheme, cards: &[Card]) -> s7_pointer {
    let mut lst = s7::s7_nil(sc);
    for &c in cards {
        lst = s7::s7_cons(sc, card_to_scm(sc, c), lst);
    }
    lst
}

unsafe fn scm_to_deck(sc: *mut s7_scheme, mut p: s7_pointer) -> Vec<Card> {
    let mut rev = Vec::new();
    while s7::s7_is_pair(p) {
        rev.push(scm_to_card(sc, s7::s7_car(p)));
        p = s7::s7_cdr(p);
    }
    rev.reverse();
    rev
}

// --- The 20 C primitives exposed to Scheme ---

unsafe extern "C" fn cb_set_feature_word(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let feat = s7::s7_integer(s7::s7_car(args)) as u32;
    with_state(|st| st.features = feat);
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_get_feature_word(sc: *mut s7_scheme, _args: s7_pointer) -> s7_pointer {
    let feat = with_state(|st| st.features);
    s7::s7_make_integer(sc, feat as s7_int)
}

unsafe extern "C" fn cb_set_statusbar_message(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let msg = s7::s7_car(args);
    if let Some(s) = s7::ptr_to_string(msg) {
        with_state(|st| st.status_message = s);
    }
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_reset_surface(sc: *mut s7_scheme, _args: s7_pointer) -> s7_pointer {
    with_state(|st| st.slots.clear());
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_add_slot(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let slot_data = s7::s7_car(args);
    let id = s7::s7_integer(s7::s7_car(slot_data)) as i32;
    let cards = scm_to_deck(sc, s7::s7_cadr(slot_data));
    let slot_placement = s7::s7_caddr(slot_data);

    let mut expanded_down = false;
    let mut expanded_right = false;
    let mut expansion_depth = 0usize;

    if let Some(sym) = s7::ptr_to_symbol_name(s7::s7_car(slot_placement)) {
        match sym.as_str() {
            "expanded" => expanded_down = true,
            "expanded-right" => expanded_right = true,
            "partially-expanded" => {
                expanded_down = true;
                expansion_depth = s7::s7_integer(s7::s7_caddr(slot_placement)).max(0) as usize;
            }
            "partially-expanded-right" => {
                expanded_right = true;
                expansion_depth = s7::s7_integer(s7::s7_caddr(slot_placement)).max(0) as usize;
            }
            _ => {}
        }
    }

    let coords = s7::s7_cadr(slot_placement);
    let x = s7::s7_number_to_real(sc, s7::s7_car(coords));
    let y = s7::s7_number_to_real(sc, s7::s7_cadr(coords));

    let mut slot_type = SlotType::Unknown;
    let rest = s7::s7_cdddr(slot_data);
    if s7::s7_is_pair(rest) {
        if let Some(sym) = s7::ptr_to_symbol_name(s7::s7_car(rest)) {
            slot_type = match sym.as_str() {
                "chooser" => SlotType::Chooser,
                "foundation" => SlotType::Foundation,
                "reserve" => SlotType::Reserve,
                "stock" => SlotType::Stock,
                "tableau" => SlotType::Tableau,
                "waste" => SlotType::Waste,
                _ => SlotType::Unknown,
            };
        }
    }

    with_state(|st| {
        st.slots.push(Slot {
            id,
            slot_type,
            cards,
            x,
            y,
            expanded_down,
            expanded_right,
            expansion_depth,
            dx: None,
            dy: None,
        });
    });

    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_get_slot(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let slot_id_scm = s7::s7_car(args);
    let id = s7::s7_integer(slot_id_scm) as i32;
    let cards_opt = with_state(|st| st.get_slot(id).map(|s| s.cards.clone()));
    match cards_opt {
        None => s7::s7_nil(sc),
        Some(cards) => s7::s7_cons(
            sc,
            slot_id_scm,
            s7::s7_cons(sc, deck_to_scm(sc, &cards), s7::s7_nil(sc)),
        ),
    }
}

unsafe extern "C" fn cb_set_cards(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let id = s7::s7_integer(s7::s7_car(args)) as i32;
    let new_cards = scm_to_deck(sc, s7::s7_cadr(args));
    with_state(|st| {
        if let Some(slot) = st.get_slot_mut(id) {
            slot.cards = new_cards;
        }
    });
    s7::s7_t(sc)
}

unsafe extern "C" fn cb_set_slot_x_expansion(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let id = s7::s7_integer(s7::s7_car(args)) as i32;
    let val = s7::s7_number_to_real(sc, s7::s7_cadr(args));
    with_state(|st| {
        if let Some(slot) = st.get_slot_mut(id) {
            if slot.expanded_right && slot.dy.is_none() {
                slot.dx = Some(val);
            }
        }
    });
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_set_slot_y_expansion(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let id = s7::s7_integer(s7::s7_car(args)) as i32;
    let val = s7::s7_number_to_real(sc, s7::s7_cadr(args));
    with_state(|st| {
        if let Some(slot) = st.get_slot_mut(id) {
            if slot.expanded_down && slot.dx.is_none() {
                slot.dy = Some(val);
            }
        }
    });
    s7::s7_nil(sc)
}

unsafe fn set_lambda_slot(sc: *mut s7_scheme, st: &mut SharedState, idx: usize, func: s7_pointer) {
    if let Some(old) = st.lambdas[idx].take() {
        s7::s7_gc_unprotect_at(sc, old.gc_loc);
    }
    if s7::s7_is_procedure(func) {
        let loc = s7::s7_gc_protect(sc, func);
        st.lambdas[idx] = Some(ProtectedObj {
            ptr: func,
            gc_loc: loc,
        });
    }
}

unsafe extern "C" fn cb_set_lambda(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    with_state(|st| {
        let mut cur = args;
        for i in 0..8 {
            if !s7::s7_is_pair(cur) {
                break;
            }
            set_lambda_slot(sc, st, i, s7::s7_car(cur));
            cur = s7::s7_cdr(cur);
        }
        // get-options, apply-options, timeout
        for i in 8..11 {
            if !s7::s7_is_pair(cur) {
                break;
            }
            set_lambda_slot(sc, st, i, s7::s7_car(cur));
            cur = s7::s7_cdr(cur);
        }
        if (st.features & FEATURE_DROPPABLE) != 0 && s7::s7_is_pair(cur) {
            set_lambda_slot(sc, st, LAMBDA_DROPPABLE, s7::s7_car(cur));
            cur = s7::s7_cdr(cur);
        } else {
            set_lambda_slot(sc, st, LAMBDA_DROPPABLE, s7::s7_f(sc));
        }
        if (st.features & FEATURE_DEALABLE) != 0 && s7::s7_is_pair(cur) {
            set_lambda_slot(sc, st, LAMBDA_DEALABLE, s7::s7_car(cur));
        } else {
            set_lambda_slot(sc, st, LAMBDA_DEALABLE, s7::s7_f(sc));
        }
    });
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_set_lambda_x(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let sym = s7::s7_car(args);
    let func = s7::s7_cadr(args);
    if let Some(name) = s7::ptr_to_symbol_name(sym) {
        if let Some(idx) = LAMBDA_NAMES.iter().position(|&n| n == name) {
            with_state(|st| set_lambda_slot(sc, st, idx, func));
            return s7::s7_nil(sc);
        }
    }
    s7::s7_error(
        sc,
        s7::make_symbol(sc, "aisleriot-invalid-call"),
        s7::s7_cons(
            sc,
            s7::make_string(sc, "Unknown lambda name in set-lambda!"),
            s7::s7_nil(sc),
        ),
    )
}

unsafe extern "C" fn cb_aisleriot_random(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let range = s7::s7_integer(s7::s7_car(args));
    let v = if range <= 1 {
        0
    } else {
        with_state(|st| st.rng.gen_range(0..range))
    };
    s7::s7_make_integer(sc, v)
}

unsafe extern "C" fn cb_click_to_move_p(sc: *mut s7_scheme, _args: s7_pointer) -> s7_pointer {
    // Matches src/game.c: always returns #f
    s7::s7_f(sc)
}

unsafe extern "C" fn cb_update_score(_sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let new_score = s7::s7_car(args);
    if let Some(s) = s7::ptr_to_string(new_score) {
        with_state(|st| st.score = s);
    } else if s7::s7_is_integer(new_score) {
        let n = s7::s7_integer(new_score);
        with_state(|st| st.score = n.to_string());
    }
    new_score
}

unsafe extern "C" fn cb_get_timeout(sc: *mut s7_scheme, _args: s7_pointer) -> s7_pointer {
    let t = with_state(|st| st.timeout);
    s7::s7_make_integer(sc, t as s7_int)
}

unsafe extern "C" fn cb_set_timeout(_sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let v = s7::s7_car(args);
    let t = s7::s7_integer(v) as i32;
    with_state(|st| st.timeout = t);
    v
}

unsafe extern "C" fn cb_delayed_call(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let callback = s7::s7_car(args);
    with_state(|st| {
        if let Some(old) = st.delayed_call.take() {
            s7::s7_gc_unprotect_at(sc, old.callback.gc_loc);
        }
        let loc = s7::s7_gc_protect(sc, callback);
        st.delayed_call = Some(DelayedCall {
            callback: ProtectedObj {
                ptr: callback,
                gc_loc: loc,
            },
            run_at: Instant::now() + Duration::from_millis(50),
        });
    });
    s7::s7_t(sc)
}

unsafe extern "C" fn cb_undo_set_sensitive(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let v = s7::s7_boolean(sc, s7::s7_car(args));
    with_state(|st| st.can_undo = v);
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_redo_set_sensitive(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let v = s7::s7_boolean(sc, s7::s7_car(args));
    with_state(|st| st.can_redo = v);
    s7::s7_nil(sc)
}

unsafe extern "C" fn cb_dealable_set_sensitive(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    let v = s7::s7_boolean(sc, s7::s7_car(args));
    with_state(|st| st.can_deal = v);
    s7::s7_nil(sc)
}

fn normalize_brackets(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_string = false;
    let mut in_comment = false;

    while let Some(c) = chars.next() {
        if in_comment {
            out.push(c);
            if c == '\n' {
                in_comment = false;
            }
            continue;
        }
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            ';' => {
                in_comment = true;
                out.push(c);
            }
            '"' => {
                in_string = true;
                out.push(c);
            }
            '#' => {
                out.push(c);
                if chars.peek() == Some(&'\\') {
                    out.push(chars.next().unwrap());
                    if let Some(ch) = chars.next() {
                        out.push(ch);
                    }
                }
            }
            '[' => out.push('('),
            ']' => out.push(')'),
            _ => out.push(c),
        }
    }
    out
}

unsafe extern "C" fn cb_primitive_load_path(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer {
    if let Some(name) = s7::ptr_to_string(s7::s7_car(args)) {
        let key = name.trim_end_matches(".scm");
        if key == "api" {
            return s7::s7_t(sc);
        }
        if let Some(src) = get_game_source(key) {
            let norm = normalize_brackets(src);
            return s7::load_c_str(sc, &norm);
        }
    }
    s7::s7_error(
        sc,
        s7::make_symbol(sc, "load-error"),
        s7::s7_cons(
            sc,
            s7::make_string(sc, "primitive-load-path: game not found"),
            s7::s7_nil(sc),
        ),
    )
}

pub struct AisleriotEngine {
    sc: *mut s7_scheme,
    state: Box<SharedState>,
    game_id: String,
    width: f64,
    height: f64,
    saved_rng: Option<StdRng>,
    saved_ms_deal: Option<u32>,
    last_error: Option<String>,
    start_time: Option<Instant>,
    elapsed_before_pause: Duration,
}

impl Drop for AisleriotEngine {
    fn drop(&mut self) {
        if !self.sc.is_null() {
            unsafe {
                s7::s7_free(self.sc);
            }
        }
    }
}

impl AisleriotEngine {
    pub fn new() -> Self {
        Self {
            sc: std::ptr::null_mut(),
            state: Box::new(SharedState::new()),
            game_id: String::new(),
            width: 7.0,
            height: 4.0,
            saved_rng: None,
            saved_ms_deal: None,
            last_error: None,
            start_time: None,
            elapsed_before_pause: Duration::ZERO,
        }
    }

    pub fn game_id(&self) -> &str {
        &self.game_id
    }

    pub fn ms_deal_number(&self) -> Option<u32> {
        self.saved_ms_deal
    }

    pub fn slots(&self) -> &[Slot] {
        &self.state.slots
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn features(&self) -> u32 {
        self.state.features
    }

    pub fn state(&self) -> GameState {
        self.state.state
    }

    pub fn score(&self) -> &str {
        &self.state.score
    }

    pub fn status_message(&self) -> &str {
        &self.state.status_message
    }

    pub fn can_undo(&self) -> bool {
        self.state.can_undo
    }

    pub fn can_redo(&self) -> bool {
        self.state.can_redo
    }

    pub fn can_deal(&self) -> bool {
        self.state.can_deal
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn elapsed_seconds(&self) -> u64 {
        let extra = match (self.state.state, self.start_time) {
            (GameState::Running, Some(t)) => t.elapsed(),
            _ => Duration::ZERO,
        };
        (self.elapsed_before_pause + extra).as_secs()
    }

    pub fn start_if_begin(&mut self) {
        if self.state.state == GameState::Begin {
            self.state.state = GameState::Running;
            self.start_time = Some(Instant::now());
        }
    }

    fn reset_interpreter(&mut self) -> Result<(), String> {
        unsafe {
            if !self.sc.is_null() {
                s7::s7_free(self.sc);
                self.sc = std::ptr::null_mut();
            }
            self.state = Box::new(SharedState::new());

            let sc = s7::s7_init();
            if sc.is_null() {
                return Err("Failed to initialize s7 Scheme".to_string());
            }
            self.sc = sc;

            // Register the 20 Aisleriot C primitives
            s7::define_fn(sc, "set-feature-word!", cb_set_feature_word, 1, 0, false);
            s7::define_fn(sc, "get-feature-word", cb_get_feature_word, 0, 0, false);
            s7::define_fn(
                sc,
                "set-statusbar-message-c",
                cb_set_statusbar_message,
                1,
                0,
                false,
            );
            s7::define_fn(sc, "reset-surface", cb_reset_surface, 0, 0, false);
            s7::define_fn(sc, "add-slot", cb_add_slot, 1, 0, false);
            s7::define_fn(sc, "get-slot", cb_get_slot, 1, 0, false);
            s7::define_fn(sc, "set-cards-c!", cb_set_cards, 2, 0, false);
            s7::define_fn(
                sc,
                "set-slot-y-expansion!",
                cb_set_slot_y_expansion,
                2,
                0,
                false,
            );
            s7::define_fn(
                sc,
                "set-slot-x-expansion!",
                cb_set_slot_x_expansion,
                2,
                0,
                false,
            );
            s7::define_fn(sc, "set-lambda", cb_set_lambda, 8, 0, true);
            s7::define_fn(sc, "set-lambda!", cb_set_lambda_x, 2, 0, false);
            s7::define_fn(sc, "aisleriot-random", cb_aisleriot_random, 1, 0, false);
            s7::define_fn(sc, "click-to-move?", cb_click_to_move_p, 0, 0, false);
            s7::define_fn(sc, "update-score", cb_update_score, 1, 0, false);
            s7::define_fn(sc, "get-timeout", cb_get_timeout, 0, 0, false);
            s7::define_fn(sc, "set-timeout!", cb_set_timeout, 1, 0, false);
            s7::define_fn(sc, "delayed-call", cb_delayed_call, 1, 0, false);
            s7::define_fn(
                sc,
                "undo-set-sensitive",
                cb_undo_set_sensitive,
                1,
                0,
                false,
            );
            s7::define_fn(
                sc,
                "redo-set-sensitive",
                cb_redo_set_sensitive,
                1,
                0,
                false,
            );
            s7::define_fn(
                sc,
                "dealable-set-sensitive",
                cb_dealable_set_sensitive,
                1,
                0,
                false,
            );
            s7::define_fn(
                sc,
                "primitive-load-path",
                cb_primitive_load_path,
                1,
                0,
                false,
            );

            // Load Guile compatibility shim
            let _guard = StateGuard::enter(&mut self.state);
            s7::load_c_str(sc, SHIM_SCM);
        }

        // Load api.scm safely
        self.safe_eval(API_SCM)
            .map_err(|e| format!("Error loading api.scm: {}", e))?;
        Ok(())
    }

    fn safe_eval(&mut self, code: &str) -> Result<s7_pointer, String> {
        let norm = normalize_brackets(code);
        unsafe {
            let _guard = StateGuard::enter(&mut self.state);
            let sc = self.sc;
            let eval_fn = s7::name_to_value(sc, "%aisleriot-safe-eval");
            let arg = s7::s7_cons(sc, s7::make_string(sc, &norm), s7::s7_nil(sc));
            let res = s7::s7_call(sc, eval_fn, arg);
            if s7::s7_is_pair(res) && s7::s7_boolean(sc, s7::s7_car(res)) {
                Ok(s7::s7_cdr(res))
            } else {
                let err = if s7::s7_is_pair(res) {
                    s7::ptr_to_string(s7::s7_cdr(res))
                        .unwrap_or_else(|| s7::object_to_string(sc, s7::s7_cdr(res)))
                } else {
                    s7::object_to_string(sc, res)
                };
                self.last_error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn safe_call(&mut self, func: s7_pointer, args: s7_pointer) -> Result<s7_pointer, String> {
        unsafe {
            let _guard = StateGuard::enter(&mut self.state);
            let sc = self.sc;
            let call_fn = s7::name_to_value(sc, "%aisleriot-safe-call");
            let call_args = s7::s7_cons(sc, func, s7::s7_cons(sc, args, s7::s7_nil(sc)));
            let res = s7::s7_call(sc, call_fn, call_args);
            if s7::s7_is_pair(res) && s7::s7_boolean(sc, s7::s7_car(res)) {
                Ok(s7::s7_cdr(res))
            } else {
                let err = if s7::s7_is_pair(res) {
                    s7::ptr_to_string(s7::s7_cdr(res))
                        .unwrap_or_else(|| s7::object_to_string(sc, s7::s7_cdr(res)))
                } else {
                    s7::object_to_string(sc, res)
                };
                self.last_error = Some(err.clone());
                Err(err)
            }
        }
    }

    fn call_lambda(&mut self, idx: usize, args: s7_pointer) -> Result<s7_pointer, String> {
        let ptr = self.state.lambdas[idx]
            .as_ref()
            .map(|o| o.ptr)
            .ok_or_else(|| format!("Lambda {} is not defined", LAMBDA_NAMES[idx]))?;
        self.safe_call(ptr, args)
    }

    fn call_by_name(&mut self, name: &str, args: s7_pointer) -> Result<s7_pointer, String> {
        let func = unsafe { s7::name_to_value(self.sc, name) };
        self.safe_call(func, args)
    }

    pub fn load_game(&mut self, game_id: &str) -> Result<(), String> {
        let source = get_game_source(game_id)
            .ok_or_else(|| format!("Unknown game '{}'", game_id))?;

        self.last_error = None;
        self.reset_interpreter()?;
        self.safe_eval(source)
            .map_err(|e| format!("Error loading {}: {}", game_id, e))?;

        // Verify mandatory lambdas
        for i in 0..=LAMBDA_TIMEOUT {
            if self.state.lambdas[i].is_none() {
                return Err(format!(
                    "Game {} did not register mandatory lambda '{}'",
                    game_id, LAMBDA_NAMES[i]
                ));
            }
        }

        self.game_id = game_id.to_string();
        self.saved_ms_deal = None;
        self.state.state = GameState::Loaded;
        Ok(())
    }

    pub fn new_game(&mut self) -> Result<(), String> {
        self.saved_ms_deal = None;
        self.new_game_with_rng(StdRng::from_entropy())
    }

    #[cfg(test)]
    pub fn new_game_with_seed(&mut self, seed: u64) -> Result<(), String> {
        self.saved_ms_deal = None;
        self.new_game_with_rng(StdRng::seed_from_u64(seed))
    }

    /// Generates the 8 tableau columns for a canonical Microsoft FreeCell deal (1..=32000+).
    pub fn generate_ms_freecell_columns(deal_number: u32) -> [Vec<Card>; 8] {
        // Canonical MS FreeCell deck: AC, AD, AH, AS, 2C, 2D, ..., KS
        let mut deck: Vec<Card> = Vec::with_capacity(52);
        for rank in 1..=13u8 {
            for suit in 0..4u8 {
                deck.push(Card {
                    rank,
                    suit,
                    face_down: false,
                });
            }
        }

        let mut cols: [Vec<Card>; 8] = std::array::from_fn(|_| Vec::with_capacity(7));
        let mut state: u32 = deal_number;
        for k in 0..52usize {
            state = state.wrapping_mul(214013).wrapping_add(2531011) & 0x7FFF_FFFF;
            let r = (state >> 16) as usize;
            let j = r % deck.len();
            let card = deck.swap_remove(j);
            cols[k % 8].push(card);
        }
        cols
    }

    pub fn new_ms_freecell_deal(&mut self, deal_number: u32) -> Result<(), String> {
        if self.game_id != "freecell" {
            self.load_game("freecell")?;
        }
        self.clear_delayed_call();
        self.last_error = None;
        self.saved_ms_deal = Some(deal_number);
        self.state.state = GameState::Begin;
        self.state.can_undo = false;
        self.state.can_redo = false;
        self.state.score = "0".to_string();
        self.state.status_message.clear();
        self.start_time = None;
        self.elapsed_before_pause = Duration::ZERO;

        let nil = unsafe { s7::s7_nil(self.sc) };
        let size = self.call_lambda(LAMBDA_NEW_GAME, nil)?;
        unsafe {
            if s7::s7_is_pair(size) {
                self.width = s7::s7_number_to_real(self.sc, s7::s7_car(size));
                self.height = s7::s7_number_to_real(self.sc, s7::s7_cadr(size));
            }
        }

        // Replace tableau slots 8..=15 with the exact Microsoft FreeCell deal
        let cols = Self::generate_ms_freecell_columns(deal_number);
        for (i, col_cards) in cols.into_iter().enumerate() {
            let slot_id = 8 + i as i32;
            if let Some(slot) = self.state.get_slot_mut(slot_id) {
                slot.cards = col_cards;
            }
        }

        self.call_by_name("start-game", nil)?;
        self.update_dealable();
        Ok(())
    }

    pub fn restart_game(&mut self) -> Result<(), String> {
        if let Some(deal) = self.saved_ms_deal {
            return self.new_ms_freecell_deal(deal);
        }
        let rng = self
            .saved_rng
            .clone()
            .unwrap_or_else(StdRng::from_entropy);
        self.new_game_with_rng(rng)
    }

    fn new_game_with_rng(&mut self, rng: StdRng) -> Result<(), String> {
        if self.sc.is_null() {
            return Err("No game loaded".to_string());
        }
        self.clear_delayed_call();
        self.last_error = None;
        self.state.rng = rng;
        self.state.state = GameState::Begin;
        self.state.can_undo = false;
        self.state.can_redo = false;
        self.state.score = "0".to_string();
        self.state.status_message.clear();
        self.start_time = None;
        self.elapsed_before_pause = Duration::ZERO;

        let nil = unsafe { s7::s7_nil(self.sc) };

        for _attempt in 0..50 {
            self.saved_rng = Some(self.state.rng.clone());

            let size = self.call_lambda(LAMBDA_NEW_GAME, nil)?;
            unsafe {
                if s7::s7_is_pair(size) {
                    self.width = s7::s7_number_to_real(self.sc, s7::s7_car(size));
                    self.height = s7::s7_number_to_real(self.sc, s7::s7_cadr(size));
                }
            }

            self.call_by_name("start-game", nil)?;

            let continuable = self.call_lambda(LAMBDA_GAME_OVER, nil)?;
            if unsafe { s7::s7_boolean(self.sc, continuable) } {
                break;
            }
        }

        self.update_dealable();
        Ok(())
    }

    fn clear_delayed_call(&mut self) {
        if let Some(dc) = self.state.delayed_call.take() {
            if !self.sc.is_null() {
                unsafe {
                    s7::s7_gc_unprotect_at(self.sc, dc.callback.gc_loc);
                }
            }
        }
    }

    pub fn poll_delayed_call(&mut self) -> bool {
        let ready = self
            .state
            .delayed_call
            .as_ref()
            .map(|dc| Instant::now() >= dc.run_at)
            .unwrap_or(false);
        if !ready {
            return false;
        }
        if let Some(dc) = self.state.delayed_call.take() {
            let ptr = dc.callback.ptr;
            let nil = unsafe { s7::s7_nil(self.sc) };
            let _ = self.safe_call(ptr, nil);
            unsafe {
                s7::s7_gc_unprotect_at(self.sc, dc.callback.gc_loc);
            }
            self.test_end_of_game();
            return true;
        }
        false
    }

    fn update_dealable(&mut self) {
        if (self.state.features & FEATURE_DEALABLE) != 0 {
            let nil = unsafe { s7::s7_nil(self.sc) };
            if let Ok(v) = self.call_lambda(LAMBDA_DEALABLE, nil) {
                self.state.can_deal = unsafe { s7::s7_boolean(self.sc, v) };
            }
        } else {
            self.state.can_deal = false;
        }
    }

    pub fn drag_valid(&mut self, slot_id: i32, cards: &[Card]) -> bool {
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(
                sc,
                s7::s7_make_integer(sc, slot_id as s7_int),
                s7::s7_cons(sc, deck_to_scm(sc, cards), s7::s7_nil(sc)),
            )
        };
        match self.call_lambda(LAMBDA_BUTTON_PRESSED, args) {
            Ok(v) => unsafe { s7::s7_boolean(self.sc, v) },
            Err(_) => false,
        }
    }

    pub fn drop_valid(&mut self, start_slot: i32, end_slot: i32, cards: &[Card]) -> bool {
        if (self.state.features & FEATURE_DROPPABLE) == 0 {
            return false;
        }
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(
                sc,
                s7::s7_make_integer(sc, start_slot as s7_int),
                s7::s7_cons(
                    sc,
                    deck_to_scm(sc, cards),
                    s7::s7_cons(sc, s7::s7_make_integer(sc, end_slot as s7_int), s7::s7_nil(sc)),
                ),
            )
        };
        match self.call_lambda(LAMBDA_DROPPABLE, args) {
            Ok(v) => unsafe { s7::s7_boolean(self.sc, v) },
            Err(_) => false,
        }
    }

    pub fn drop_cards(&mut self, start_slot: i32, end_slot: i32, cards: &[Card]) -> bool {
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(
                sc,
                s7::s7_make_integer(sc, start_slot as s7_int),
                s7::s7_cons(
                    sc,
                    deck_to_scm(sc, cards),
                    s7::s7_cons(sc, s7::s7_make_integer(sc, end_slot as s7_int), s7::s7_nil(sc)),
                ),
            )
        };
        match self.call_lambda(LAMBDA_BUTTON_RELEASED, args) {
            Ok(v) => unsafe { s7::s7_boolean(self.sc, v) },
            Err(_) => false,
        }
    }

    pub fn button_clicked(&mut self, slot_id: i32) -> bool {
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(sc, s7::s7_make_integer(sc, slot_id as s7_int), s7::s7_nil(sc))
        };
        match self.call_lambda(LAMBDA_BUTTON_CLICKED, args) {
            Ok(v) => unsafe { s7::s7_boolean(self.sc, v) },
            Err(_) => false,
        }
    }

    pub fn button_double_clicked(&mut self, slot_id: i32) -> bool {
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(sc, s7::s7_make_integer(sc, slot_id as s7_int), s7::s7_nil(sc))
        };
        match self.call_lambda(LAMBDA_BUTTON_DOUBLE_CLICKED, args) {
            Ok(v) => unsafe { s7::s7_boolean(self.sc, v) },
            Err(_) => false,
        }
    }

    pub fn record_move(&mut self, slot_id: i32, cards: &[Card]) {
        let args = unsafe {
            let sc = self.sc;
            s7::s7_cons(
                sc,
                s7::s7_make_integer(sc, slot_id as s7_int),
                s7::s7_cons(sc, deck_to_scm(sc, cards), s7::s7_nil(sc)),
            )
        };
        let _ = self.call_by_name("record-move", args);
    }

    pub fn end_move(&mut self) {
        let nil = unsafe { s7::s7_nil(self.sc) };
        let _ = self.call_by_name("end-move", nil);
    }

    pub fn discard_move(&mut self) {
        let nil = unsafe { s7::s7_nil(self.sc) };
        let _ = self.call_by_name("discard-move", nil);
    }

    pub fn test_end_of_game(&mut self) {
        self.end_move();
        self.update_dealable();

        if matches!(self.state.state, GameState::Begin | GameState::Running) {
            let nil = unsafe { s7::s7_nil(self.sc) };
            let continuable = self
                .call_lambda(LAMBDA_GAME_OVER, nil)
                .map(|v| unsafe { s7::s7_boolean(self.sc, v) })
                .unwrap_or(true);
            if !continuable {
                let won = self
                    .call_lambda(LAMBDA_WINNING_GAME, nil)
                    .map(|v| unsafe { s7::s7_boolean(self.sc, v) })
                    .unwrap_or(false);
                if let Some(t) = self.start_time.take() {
                    self.elapsed_before_pause += t.elapsed();
                }
                self.state.state = if won { GameState::Won } else { GameState::Over };
            }
        }
    }

    pub fn undo(&mut self) {
        if !self.state.can_undo {
            return;
        }
        if matches!(self.state.state, GameState::Over | GameState::Won) {
            self.state.state = GameState::Running;
            self.start_time = Some(Instant::now());
        }
        let nil = unsafe { s7::s7_nil(self.sc) };
        let _ = self.call_by_name("undo", nil);
        self.update_dealable();
    }

    pub fn redo(&mut self) {
        if !self.state.can_redo {
            return;
        }
        let nil = unsafe { s7::s7_nil(self.sc) };
        let _ = self.call_by_name("redo", nil);
        self.test_end_of_game();
    }

    pub fn deal(&mut self) {
        if !self.state.can_deal {
            return;
        }
        self.start_if_begin();
        self.record_move(-1, &[]);
        let nil = unsafe { s7::s7_nil(self.sc) };
        let _ = self.call_by_name("do-deal-next-cards", nil);
        self.test_end_of_game();
    }

    pub fn get_hint(&mut self) -> String {
        let nil = unsafe { s7::s7_nil(self.sc) };
        let hint = match self.call_lambda(LAMBDA_HINT, nil) {
            Ok(h) => h,
            Err(e) => return format!("Hint error: {}", e),
        };
        unsafe {
            let sc = self.sc;
            if !s7::s7_boolean(sc, hint) {
                return "This game does not have hint support yet.".to_string();
            }
            if !s7::s7_is_pair(hint) {
                return "This game is unable to provide a hint.".to_string();
            }
            let kind = s7::s7_integer(s7::s7_car(hint));
            match kind {
                0 => s7::ptr_to_string(s7::s7_cadr(hint))
                    .unwrap_or_else(|| "No hint available.".to_string()),
                1 | 2 => {
                    let s1 = s7::ptr_to_string(s7::s7_cadr(hint)).unwrap_or_default();
                    let s2 = s7::ptr_to_string(s7::s7_caddr(hint)).unwrap_or_default();
                    format!("Move {} onto {}.", s1, s2)
                }
                _ => "This game is unable to provide a hint.".to_string(),
            }
        }
    }

    pub fn get_options(&mut self) -> Vec<GameOption> {
        let nil = unsafe { s7::s7_nil(self.sc) };
        let list = match self.call_lambda(LAMBDA_GET_OPTIONS, nil) {
            Ok(l) => l,
            Err(_) => return Vec::new(),
        };
        let mut options = Vec::new();
        unsafe {
            let sc = self.sc;
            if !s7::s7_is_list(sc, list) {
                return options;
            }
            let len = s7::s7_list_length(sc, list);
            let mut bit: u32 = 1;
            let mut opt_type = GameOptionType::Check;

            for i in 0..len {
                let entry = s7::s7_list_ref(sc, list, i);
                if s7::s7_is_pair(entry) {
                    let name = s7::ptr_to_string(s7::s7_list_ref(sc, entry, 0));
                    if let Some(display_name) = name {
                        let set = s7::s7_boolean(sc, s7::s7_list_ref(sc, entry, 1));
                        options.push(GameOption {
                            display_name,
                            option_type: opt_type,
                            value: bit,
                            set,
                        });
                        bit <<= 1;
                    }
                } else {
                    opt_type = match opt_type {
                        GameOptionType::Check => GameOptionType::Radio,
                        GameOptionType::Radio => GameOptionType::Check,
                    };
                }
            }
        }
        options
    }

    pub fn change_options(&mut self, changed_mask: u32, changed_value: u32) {
        let nil = unsafe { s7::s7_nil(self.sc) };
        let list = match self.call_lambda(LAMBDA_GET_OPTIONS, nil) {
            Ok(l) => l,
            Err(_) => return,
        };
        unsafe {
            let sc = self.sc;
            if !s7::s7_is_list(sc, list) {
                return;
            }
            let len = s7::s7_list_length(sc, list);
            let mut bit: u32 = 1;
            for i in 0..len {
                let entry = s7::s7_list_ref(sc, list, i);
                if !s7::s7_is_pair(entry) {
                    continue;
                }
                if (changed_mask & bit) != 0 {
                    let val = if (changed_value & bit) != 0 {
                        s7::s7_t(sc)
                    } else {
                        s7::s7_f(sc)
                    };
                    s7::s7_list_set(sc, entry, 1, val);
                }
                bit <<= 1;
            }
            let args = s7::s7_cons(sc, list, s7::s7_nil(sc));
            let _ = self.call_lambda(LAMBDA_APPLY_OPTIONS, args);
        }
    }

    pub fn remove_cards_from_slot(&mut self, slot_id: i32, start_index: usize) -> Vec<Card> {
        if let Some(slot) = self.state.get_slot_mut(slot_id) {
            if start_index <= slot.cards.len() {
                return slot.cards.split_off(start_index);
            }
        }
        Vec::new()
    }

    pub fn restore_cards_to_slot(&mut self, slot_id: i32, cards: &[Card]) {
        if let Some(slot) = self.state.get_slot_mut(slot_id) {
            slot.cards.extend_from_slice(cards);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::GAMES;

    #[test]
    fn test_all_games_load_start_and_hint() {
        let mut engine = AisleriotEngine::new();
        let mut failures = Vec::new();

        for g in GAMES {
            if let Err(e) = engine.load_game(g.id) {
                failures.push(format!("{}: load_game failed: {}", g.id, e));
                continue;
            }
            if let Err(e) = engine.new_game_with_seed(42) {
                failures.push(format!("{}: new_game failed: {}", g.id, e));
                continue;
            }
            if engine.slots().is_empty() {
                failures.push(format!("{}: 0 slots after new_game", g.id));
                continue;
            }
            let _opts = engine.get_options();
            let hint = engine.get_hint();
            if hint.starts_with("Hint error:") {
                failures.push(format!("{}: {}", g.id, hint));
            }
        }

        if !failures.is_empty() {
            panic!(
                "{} / {} games failed:\n{}",
                failures.len(),
                GAMES.len(),
                failures.join("\n")
            );
        }
    }

    #[test]
    fn test_klondike_click_undo_redo_and_restart() {
        let mut engine = AisleriotEngine::new();
        engine.load_game("klondike").unwrap();
        engine.new_game_with_seed(12345).unwrap();

        let initial_stock_len = engine.slots()[0].cards.len();
        assert!(initial_stock_len > 0);

        // Click stock (slot 0) to deal to waste
        engine.record_move(-1, &[]);
        assert!(engine.button_clicked(0));
        engine.start_if_begin();
        engine.test_end_of_game();

        assert!(engine.slots()[0].cards.len() < initial_stock_len);
        assert!(engine.can_undo());

        // Undo should restore stock length
        engine.undo();
        assert_eq!(engine.slots()[0].cards.len(), initial_stock_len);
        assert!(engine.can_redo());

        // Redo should replay deal
        engine.redo();
        assert!(engine.slots()[0].cards.len() < initial_stock_len);

        // Restart should reset to initial deal
        engine.restart_game().unwrap();
        assert_eq!(engine.slots()[0].cards.len(), initial_stock_len);
    }

    #[test]
    fn test_ms_freecell_canonical_deals() {
        // Canonical MS FreeCell Deal #1 first row: JD 2D 9H JC 5D 7H 7C 5H
        let cols1 = AisleriotEngine::generate_ms_freecell_columns(1);
        assert_eq!(cols1[0].len(), 7);
        assert_eq!(cols1[3].len(), 7);
        assert_eq!(cols1[4].len(), 6);
        assert_eq!(cols1[7].len(), 6);
        let row0: Vec<(u8, u8)> = cols1.iter().map(|c| (c[0].rank, c[0].suit)).collect();
        assert_eq!(
            row0,
            vec![
                (11, 1), // JD
                (2, 1),  // 2D
                (9, 2),  // 9H
                (11, 0), // JC
                (5, 1),  // 5D
                (7, 2),  // 7H
                (7, 0),  // 7C
                (5, 2),  // 5H
            ]
        );

        // Canonical MS FreeCell Deal #617 first row: 7D AD 5C 3S 5S 8C 2D AH
        let cols617 = AisleriotEngine::generate_ms_freecell_columns(617);
        let row0_617: Vec<(u8, u8)> = cols617.iter().map(|c| (c[0].rank, c[0].suit)).collect();
        assert_eq!(
            row0_617,
            vec![
                (7, 1), // 7D
                (1, 1), // AD
                (5, 0), // 5C
                (3, 3), // 3S
                (5, 3), // 5S
                (8, 0), // 8C
                (2, 1), // 2D
                (1, 2), // AH
            ]
        );

        // Load Deal #11982 (famous unsolvable deal) into the Scheme engine
        let mut engine = AisleriotEngine::new();
        engine.new_ms_freecell_deal(11982).unwrap();
        assert_eq!(engine.game_id(), "freecell");
        assert_eq!(engine.ms_deal_number(), Some(11982));
        // Slot 8..=15 should have 7,7,7,7,6,6,6,6 = 52 cards
        let total: usize = engine.slots()[8..16].iter().map(|s| s.cards.len()).sum();
        assert_eq!(total, 52);
        // Hint solver should run cleanly on the MS deal
        let hint = engine.get_hint();
        assert!(!hint.starts_with("Hint error:"), "{}", hint);
    }
}
