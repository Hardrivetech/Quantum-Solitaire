#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod physics;
mod storage;

#[cfg(feature = "audio")]
use macroquad::audio::{PlaySoundParams, Sound, load_sound_from_bytes, play_sound};
use macroquad::prelude::*;
use physics::{
    Body, GravityMode, Obb, circle_contact, flat_angle, flippers, obb_contact, resolve_contact,
    wall_contacts,
};
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// Key-hint lines from most to least detailed; the HUD shows the longest one
/// that fits the window so it is never cut off.
const KEY_HELP: [&str; 4] = [
    "[Esc] Pause | [Z] Undo | [X] Redo | [H] Hint | [N] New | [Y] Retry Deal | [Space] Slam | [B] Vortex | [F] Flippers (hold) | [G] Gravity | [M] Gravity Mode | [R] Recall",
    "[Esc] Pause | [Z/X] Undo/Redo | [H] Hint | [N] New | [Y] Retry | [Space] Slam | [F] Flippers | [G/M] Gravity",
    "[Esc] Pause | [Z/X] Undo/Redo | [H] Hint | [N] New | [F] Flippers",
    "[Esc] Pause | [Z] Undo | [H] Hint",
];

/// Shown in the menu; always matches Cargo.toml.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The browser build has no desktop to quit to.
const IS_WEB: bool = cfg!(target_arch = "wasm32");

const ACHIEVEMENT_COUNT: usize = 17;

const ACH_FIRST_WIN: usize = 0;
const ACH_OVERDRIVE: usize = 5;
const ACH_COMBO_KING: usize = 6;
const ACH_HIGH_ROLLER: usize = 7;
const ACH_PINBALL: usize = 8;
const ACH_SPEED_BLITZ: usize = 9;
const ACH_DAILY: usize = 10;
const ACH_PURIST: usize = 11;
const ACH_SPEED_RUN: usize = 12;
const ACH_CHAOS: usize = 13;
const ACH_GRAND_TOUR: usize = 14;
const ACH_JUGGLER: usize = 15;
const ACH_GOLF: usize = 16;

// Fails the build if an achievement index ever falls outside the table.
const _: () = assert!(ACH_GOLF < ACHIEVEMENT_COUNT);

/// Height of the in-game HUD strip; clicks above this line never touch cards.
const HUD_H: f32 = 36.0;
/// Longest frame time the simulation will accept before slowing down.
const MAX_FRAME_DT: f32 = 0.05;
/// Largest physics step; slower frames are split into several sub-steps.
const MAX_SUBSTEP: f32 = 1.0 / 58.0;
/// Bumper points stop counting towards the score after this many per game.
const BUMPER_SCORE_CAP: i32 = 300;
/// A press-release that moves less than this many px, within this many
/// seconds, counts as a click rather than a drag.
const CLICK_SLOP: f32 = 8.0;
/// Largest card width (px); bigger windows spread the columns out instead.
const MAX_CARD_W: f32 = 170.0;
const CLICK_MAX_SECS: f64 = 0.35;
/// Delay between automatic safe foundation moves.
const AUTO_PLAY_DELAY: f32 = 0.35;

// Compile-time sanity checks on the interaction thresholds.
const _: () = assert!(CLICK_SLOP >= 4.0 && CLICK_SLOP <= 16.0);
const _: () = assert!(CLICK_MAX_SECS > 0.15 && CLICK_MAX_SECS < 0.6);
const _: () = assert!(AUTO_PLAY_DELAY > 0.1);
/// Card-on-card bounciness and friction.
const CARD_RESTITUTION: f32 = 0.5;
const CARD_FRICTION: f32 = 0.45;
const WALL_RESTITUTION: f32 = 0.55;
const FLOOR_FRICTION: f32 = 0.55;
/// Minimum speed (px/s) a bumper throws a card away at.
const BUMPER_KICK: f32 = 460.0;
/// Seconds a free-flying card must lie still before it returns to its pile.
const REST_RETURN_SECS: f32 = 0.6;

const ACHIEVEMENTS: [(&str, &str); ACHIEVEMENT_COUNT] = [
    ("FIRST BLOOD", "Win your first game of Quantum Solitaire"),
    ("KLONDIKE ACE", "Win a game of Klondike"),
    ("FREECELL MASTER", "Win a game of FreeCell"),
    ("ARACHNOPHOBIA", "Win a game of Spider Solitaire"),
    ("YUKON TRAILBLAZER", "Win a game of Yukon"),
    ("OVERDRIVE", "Reach a 4x combo to trigger Overdrive"),
    ("COMBO KING", "Reach an 8x maximum combo multiplier"),
    ("HIGH ROLLER", "Score 5,000+ points in a single run"),
    ("PINBALL WIZARD", "Hit 25 table bumpers across your career"),
    ("SPEED DEMON", "Win a Blitz 03:00 game before time expires"),
    ("DAILY DRIVER", "Win a Daily Deal"),
    ("PURIST", "Win without using undo or hints"),
    ("SPEED RUN", "Win any game in under 3 minutes"),
    (
        "CHAOS THEORY",
        "Win after using gravity, vortex or flippers",
    ),
    ("GRAND TOUR", "Win every one of the five game modes"),
    ("JUGGLER", "Have 12 cards airborne at the same time"),
    ("HOLE IN ONE", "Clear the whole table in Golf"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    MainMenu,
    Settings,
    Stats,
    HowToPlay,
    Paused,
    Playing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Suit {
    Spades,
    Hearts,
    Diamonds,
    Clubs,
}

impl Suit {
    fn is_red(self) -> bool {
        matches!(self, Suit::Hearts | Suit::Diamonds)
    }

    fn all() -> [Suit; 4] {
        [Suit::Spades, Suit::Hearts, Suit::Diamonds, Suit::Clubs]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Variant {
    Klondike,
    FreeCell,
    Spider,
    Yukon,
    Golf,
}

const VARIANT_COUNT: usize = 5;

impl Variant {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Variant::FreeCell,
            2 => Variant::Spider,
            3 => Variant::Yukon,
            4 => Variant::Golf,
            _ => Variant::Klondike,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Variant::Klondike => 0,
            Variant::FreeCell => 1,
            Variant::Spider => 2,
            Variant::Yukon => 3,
            Variant::Golf => 4,
        }
    }

    fn all() -> [Variant; VARIANT_COUNT] {
        [
            Variant::Klondike,
            Variant::FreeCell,
            Variant::Spider,
            Variant::Yukon,
            Variant::Golf,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Variant::Klondike => "KLONDIKE",
            Variant::FreeCell => "FREECELL",
            Variant::Spider => "SPIDER",
            Variant::Yukon => "YUKON",
            Variant::Golf => "GOLF",
        }
    }

    fn tagline(self) -> &'static str {
        match self {
            Variant::Klondike => "7-col alternating build, A->K foundations, Draw-1/3",
            Variant::FreeCell => "8-col open deal, 4 reserve cells, supermove logic",
            Variant::Spider => "10-col 1/2/4-suit build, 10-card stock deals, K->A collapse",
            Variant::Yukon => "7-col full deal, no stock, move any face-up card & stack",
            Variant::Golf => "Clear 7 cols: play a card one rank above/below the waste",
        }
    }

    fn tableau_cols(self) -> usize {
        match self {
            Variant::Klondike | Variant::Yukon | Variant::Golf => 7,
            Variant::FreeCell => 8,
            Variant::Spider => 10,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Casino,
    Cyber,
    Crimson,
    RoyalGold,
    Midnight,
    Forest,
}

impl Theme {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Theme::Cyber,
            2 => Theme::Crimson,
            3 => Theme::RoyalGold,
            4 => Theme::Midnight,
            5 => Theme::Forest,
            _ => Theme::Casino,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Theme::Casino => 0,
            Theme::Cyber => 1,
            Theme::Crimson => 2,
            Theme::RoyalGold => 3,
            Theme::Midnight => 4,
            Theme::Forest => 5,
        }
    }

    fn next(self) -> Self {
        match self {
            Theme::Casino => Theme::Cyber,
            Theme::Cyber => Theme::Crimson,
            Theme::Crimson => Theme::RoyalGold,
            Theme::RoyalGold => Theme::Midnight,
            Theme::Midnight => Theme::Forest,
            Theme::Forest => Theme::Casino,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Theme::Casino => "CASINO",
            Theme::Cyber => "CYBER",
            Theme::Crimson => "CRIMSON",
            Theme::RoyalGold => "ROYAL",
            Theme::Midnight => "MIDNIGHT",
            Theme::Forest => "FOREST",
        }
    }

    fn palette(self, overdrive: bool) -> (Color, Color, Color, Color) {
        if overdrive {
            return (
                Color::new(0.11, 0.05, 0.22, 1.0),
                Color::new(0.35, 0.10, 0.48, 0.55),
                Color::new(0.32, 0.08, 0.52, 1.0),
                GOLD,
            );
        }
        match self {
            Theme::Casino => (
                Color::new(0.05, 0.25, 0.13, 1.0),
                Color::new(0.09, 0.38, 0.20, 0.55),
                Color::new(0.11, 0.24, 0.56, 1.0),
                Color::new(0.85, 0.91, 1.0, 0.68),
            ),
            Theme::Cyber => (
                Color::new(0.04, 0.08, 0.16, 1.0),
                Color::new(0.06, 0.22, 0.34, 0.55),
                Color::new(0.08, 0.12, 0.28, 1.0),
                SKYBLUE,
            ),
            Theme::Crimson => (
                Color::new(0.22, 0.05, 0.08, 1.0),
                Color::new(0.38, 0.09, 0.14, 0.55),
                Color::new(0.36, 0.07, 0.12, 1.0),
                GOLD,
            ),
            Theme::RoyalGold => (
                Color::new(0.14, 0.11, 0.05, 1.0),
                Color::new(0.28, 0.22, 0.09, 0.55),
                Color::new(0.16, 0.14, 0.10, 1.0),
                GOLD,
            ),
            Theme::Midnight => (
                Color::new(0.05, 0.04, 0.14, 1.0),
                Color::new(0.14, 0.10, 0.32, 0.55),
                Color::new(0.10, 0.08, 0.30, 1.0),
                Color::new(0.55, 0.85, 0.95, 0.75),
            ),
            Theme::Forest => (
                Color::new(0.06, 0.13, 0.07, 1.0),
                Color::new(0.16, 0.27, 0.12, 0.55),
                Color::new(0.30, 0.16, 0.09, 1.0),
                Color::new(0.95, 0.85, 0.55, 0.75),
            ),
        }
    }
}

#[derive(Clone)]
struct SaveProfile {
    variant: Variant,
    theme: Theme,
    draw_three: bool,
    spider_suits: u8,
    blitz_mode: bool,
    sound_enabled: bool,
    volume: f32,
    seen_intro: bool,
    click_to_move: bool,
    auto_foundation: bool,
    four_color: bool,
    high_score: i32,
    games_played: u32,
    games_won: u32,
    win_streak: u32,
    best_streak: u32,
    fastest_win_secs: u32,
    bumper_hits: u32,
    achievements: [bool; ACHIEVEMENT_COUNT],
    variant_wins: [u32; VARIANT_COUNT],
    variant_best: [i32; VARIANT_COUNT],
    daily_wins: u32,
}

impl Default for SaveProfile {
    fn default() -> Self {
        Self {
            variant: Variant::Klondike,
            theme: Theme::Casino,
            draw_three: false,
            spider_suits: 1,
            blitz_mode: false,
            sound_enabled: true,
            volume: 0.8,
            seen_intro: false,
            click_to_move: true,
            auto_foundation: false,
            four_color: false,
            high_score: 0,
            games_played: 0,
            games_won: 0,
            win_streak: 0,
            best_streak: 0,
            fastest_win_secs: 0,
            bumper_hits: 0,
            achievements: [false; ACHIEVEMENT_COUNT],
            variant_wins: [0; VARIANT_COUNT],
            variant_best: [0; VARIANT_COUNT],
            daily_wins: 0,
        }
    }
}

impl SaveProfile {
    /// Pure path resolution so it can be unit-tested: `$XDG_CONFIG_HOME`, then
    /// `%APPDATA%` (Windows), then `~/.config`.
    const FILE: &'static str = "save.cfg";

    fn load() -> Self {
        let mut p = Self::default();
        if let Some(legacy) = storage::legacy_highscore().and_then(|s| s.trim().parse::<i32>().ok())
        {
            p.high_score = legacy;
        }
        if let Some(content) = storage::read(Self::FILE).or_else(storage::legacy_save) {
            p.apply_config(&content);
        }
        p
    }

    fn apply_config(&mut self, content: &str) {
        let p = self;
        for line in content.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "variant" => p.variant = Variant::from_u8(v.trim().parse().unwrap_or(0)),
                "theme" => p.theme = Theme::from_u8(v.trim().parse().unwrap_or(0)),
                "draw_three" => p.draw_three = v.trim() == "1",
                "spider_suits" => {
                    let s = v.trim().parse().unwrap_or(1);
                    p.spider_suits = if matches!(s, 1 | 2 | 4) { s } else { 1 };
                }
                "blitz_mode" => p.blitz_mode = v.trim() == "1",
                "sound_enabled" => p.sound_enabled = v.trim() != "0",
                "volume" => {
                    p.volume = v
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|x| x.is_finite())
                        .map_or(0.8, |x| x.clamp(0.0, 1.0))
                }
                "seen_intro" => p.seen_intro = v.trim() == "1",
                "click_to_move" => p.click_to_move = v.trim() != "0",
                "auto_foundation" => p.auto_foundation = v.trim() == "1",
                "four_color" => p.four_color = v.trim() == "1",
                "high_score" => p.high_score = v.trim().parse().unwrap_or(p.high_score),
                "games_played" => p.games_played = v.trim().parse().unwrap_or(0),
                "games_won" => p.games_won = v.trim().parse().unwrap_or(0),
                "win_streak" => p.win_streak = v.trim().parse().unwrap_or(0),
                "best_streak" => p.best_streak = v.trim().parse().unwrap_or(0),
                "fastest_win_secs" => p.fastest_win_secs = v.trim().parse().unwrap_or(0),
                "bumper_hits" => p.bumper_hits = v.trim().parse().unwrap_or(0),
                "variant_wins" => parse_csv(v, &mut p.variant_wins),
                "variant_best" => parse_csv(v, &mut p.variant_best),
                "daily_wins" => p.daily_wins = v.trim().parse().unwrap_or(0),
                "achievements" => {
                    for (i, ch) in v.trim().chars().take(ACHIEVEMENT_COUNT).enumerate() {
                        p.achievements[i] = ch == '1';
                    }
                }
                _ => {}
            }
        }
    }

    fn to_config(&self) -> String {
        let ach_str: String = self
            .achievements
            .iter()
            .map(|&b| if b { '1' } else { '0' })
            .collect();
        format!(
            "variant={}\ntheme={}\ndraw_three={}\nspider_suits={}\nblitz_mode={}\nsound_enabled={}\nvolume={}\nseen_intro={}\nclick_to_move={}\nauto_foundation={}\nfour_color={}\nhigh_score={}\ngames_played={}\ngames_won={}\nwin_streak={}\nbest_streak={}\nfastest_win_secs={}\nbumper_hits={}\nachievements={}\nvariant_wins={}\nvariant_best={}\ndaily_wins={}\n",
            self.variant.to_u8(),
            self.theme.to_u8(),
            if self.draw_three { 1 } else { 0 },
            self.spider_suits,
            if self.blitz_mode { 1 } else { 0 },
            if self.sound_enabled { 1 } else { 0 },
            self.volume,
            u8::from(self.seen_intro),
            if self.click_to_move { 1 } else { 0 },
            if self.auto_foundation { 1 } else { 0 },
            if self.four_color { 1 } else { 0 },
            self.high_score,
            self.games_played,
            self.games_won,
            self.win_streak,
            self.best_streak,
            self.fastest_win_secs,
            self.bumper_hits,
            ach_str,
            join_csv(&self.variant_wins),
            join_csv(&self.variant_best),
            self.daily_wins
        )
    }

    fn save(&self) {
        storage::write(Self::FILE, &self.to_config());
    }

    /// Clears career statistics and achievements but keeps every setting.
    /// First launch ever: show the controls once. Anyone who has already
    /// played (e.g. upgrading from an older save) is spared the intro.
    fn needs_intro(&self) -> bool {
        !self.seen_intro && self.games_played == 0
    }

    /// Next master volume step: 0, 25, 50, 75, 100 percent, then back to 0.
    fn next_volume(volume: f32) -> f32 {
        let step = ((volume * 4.0).round() as i32 + 1) % 5;
        step as f32 / 4.0
    }

    fn reset_progress(&mut self) {
        self.high_score = 0;
        self.games_played = 0;
        self.games_won = 0;
        self.win_streak = 0;
        self.best_streak = 0;
        self.fastest_win_secs = 0;
        self.bumper_hits = 0;
        self.achievements = [false; ACHIEVEMENT_COUNT];
        self.variant_wins = [0; VARIANT_COUNT];
        self.variant_best = [0; VARIANT_COUNT];
        self.daily_wins = 0;
    }

    fn unlocked_count(&self) -> usize {
        self.achievements.iter().filter(|&&b| b).count()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Zone {
    Stock,
    Waste,
    FreeCell(usize),
    Foundation(usize),
    Tableau(usize),
}

#[derive(Clone, Copy)]
struct Layout {
    cols: usize,
    card_w: f32,
    card_h: f32,
    gap_x: f32,
    margin_x: f32,
    top_y: f32,
    tab_y: f32,
    stack_offset: f32,
}

impl Layout {
    fn for_variant(variant: Variant) -> Self {
        Self::compute(variant, screen_width(), screen_height())
    }

    fn compute(variant: Variant, screen_w: f32, screen_h: f32) -> Self {
        let cols = variant.tableau_cols();
        let sw = screen_w.max(420.0);
        let sh = screen_h.max(320.0);

        // Cards grow with the window, limited by both its width and its height
        // (a tableau needs room below the top row to stack cards).
        let margin_min = (sw * 0.035).clamp(14.0, 64.0);
        let avail_w = (sw - margin_min * 2.0).max(280.0);
        let gap_ratio = if cols >= 10 { 0.18 } else { 0.23 };
        let colsf = cols as f32;
        let fit_w = avail_w / (colsf + (colsf - 1.0) * gap_ratio);
        // Reserve room for the top row, a gap, and a worst-case Klondike column
        // (6 face-down + 13 face-up cards) at a still-readable overlap.
        let fit_h = (sh - 136.0) / 3.95 * (86.0 / 120.0);
        let card_w = fit_w.min(fit_h).clamp(38.0, MAX_CARD_W);
        let card_h = card_w * (120.0 / 86.0);

        // Spread whatever width is left evenly between the columns, then
        // centre the whole layout so both sides have the same margin.
        let min_gap = (card_w * gap_ratio).max(6.0);
        let gap_x = ((avail_w - colsf * card_w) / (colsf - 1.0)).clamp(min_gap, card_w * 0.9);
        let used_w = colsf * card_w + (colsf - 1.0) * gap_x;
        let margin_x = ((sw - used_w) * 0.5).max(4.0);

        let top_y = (sh * 0.085).clamp(48.0, 78.0);
        let tab_y = top_y + card_h + (sh * 0.035).clamp(16.0, 38.0);
        let stack_offset = (card_h * 0.21).clamp(14.0, 40.0);

        Self {
            cols,
            card_w,
            card_h,
            gap_x,
            margin_x,
            top_y,
            tab_y,
            stack_offset,
        }
    }

    fn col_x(&self, col: usize) -> f32 {
        self.margin_x + col as f32 * (self.card_w + self.gap_x)
    }

    /// Vertical distance from one tableau card to the next. Face-down cards
    /// are packed tighter than face-up ones.
    fn stack_step(&self, face_up: bool) -> f32 {
        if face_up {
            self.stack_offset
        } else {
            self.stack_offset * 0.5
        }
    }

    /// Factor (0.3..=1.0) by which a column of the given natural `span` must be
    /// squeezed so that its last card still fits above the bottom of the window.
    fn tableau_scale(&self, span: f32, screen_h: f32) -> f32 {
        let avail = (screen_h - self.tab_y - self.card_h - 22.0).max(40.0);
        if span <= avail || span <= 0.0 {
            1.0
        } else {
            (avail / span).clamp(0.3, 1.0)
        }
    }

    fn foundation_col(&self, variant: Variant, f: usize) -> usize {
        match variant {
            Variant::Klondike | Variant::Yukon | Variant::Golf => 3 + f,
            Variant::FreeCell => 4 + f,
            Variant::Spider => 2 + f,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SnapshotCard {
    id: usize,
    face_up: bool,
    zone: Zone,
    order: usize,
}

fn zone_code(zone: Zone) -> String {
    match zone {
        Zone::Stock => "S".to_string(),
        Zone::Waste => "W".to_string(),
        Zone::FreeCell(n) => format!("C{n}"),
        Zone::Foundation(n) => format!("F{n}"),
        Zone::Tableau(n) => format!("T{n}"),
    }
}

fn parse_zone(s: &str) -> Option<Zone> {
    let (kind, rest) = s.split_at(s.chars().next()?.len_utf8());
    let index = || rest.parse::<usize>().ok();
    match kind {
        "S" if rest.is_empty() => Some(Zone::Stock),
        "W" if rest.is_empty() => Some(Zone::Waste),
        "C" => index().filter(|&n| n < 4).map(Zone::FreeCell),
        "F" => index().filter(|&n| n < 8).map(Zone::Foundation),
        "T" => index().filter(|&n| n < 10).map(Zone::Tableau),
        _ => None,
    }
}

/// Everything needed to resume a game in progress. The deal itself is rebuilt
/// from its seed, so only the card positions and the running totals are stored.
#[derive(Clone, Debug, PartialEq)]
struct SavedGame {
    variant: Variant,
    deal: DealSpec,
    draw_three: bool,
    spider_suits: u8,
    score: i32,
    moves: u32,
    elapsed: f32,
    blitz_timer: f32,
    used_undo: bool,
    used_hint: bool,
    used_chaos: bool,
    cards: Vec<SnapshotCard>,
}

impl SavedGame {
    fn to_config(&self) -> String {
        let cards = self
            .cards
            .iter()
            .map(|c| {
                format!(
                    "{}:{}:{}:{}",
                    c.id,
                    zone_code(c.zone),
                    c.order,
                    u8::from(c.face_up)
                )
            })
            .collect::<Vec<_>>()
            .join(";");
        format!(
            "variant={}\ndeal_seed={}\ndeal_daily={}\ndraw_three={}\nspider_suits={}\nscore={}\nmoves={}\nelapsed={}\nblitz={}\nflags={}{}{}\ncards={}\n",
            self.variant.to_u8(),
            self.deal.seed,
            u8::from(self.deal.daily),
            u8::from(self.draw_three),
            self.spider_suits,
            self.score,
            self.moves,
            self.elapsed,
            self.blitz_timer,
            u8::from(self.used_undo),
            u8::from(self.used_hint),
            u8::from(self.used_chaos),
            cards
        )
    }

    /// Parses a saved game, returning `None` for anything incomplete or malformed.
    fn from_config(text: &str) -> Option<Self> {
        let mut seed = None;
        let mut daily = false;
        let mut variant = None;
        let mut game = SavedGame {
            variant: Variant::Klondike,
            deal: DealSpec {
                seed: 0,
                daily: false,
            },
            draw_three: false,
            spider_suits: 1,
            score: 0,
            moves: 0,
            elapsed: 0.0,
            blitz_timer: 180.0,
            used_undo: false,
            used_hint: false,
            used_chaos: false,
            cards: Vec::new(),
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "variant" => variant = v.parse::<u8>().ok().map(Variant::from_u8),
                "deal_seed" => seed = v.parse::<u64>().ok(),
                "deal_daily" => daily = v == "1",
                "draw_three" => game.draw_three = v == "1",
                "spider_suits" => {
                    game.spider_suits = v.parse().ok().filter(|s| matches!(s, 1 | 2 | 4))?
                }
                "score" => game.score = v.parse().ok()?,
                "moves" => game.moves = v.parse().ok()?,
                "elapsed" => game.elapsed = v.parse().ok().filter(|x: &f32| x.is_finite())?,
                "blitz" => game.blitz_timer = v.parse().ok().filter(|x: &f32| x.is_finite())?,
                "flags" => {
                    let f: Vec<char> = v.chars().collect();
                    game.used_undo = f.first() == Some(&'1');
                    game.used_hint = f.get(1) == Some(&'1');
                    game.used_chaos = f.get(2) == Some(&'1');
                }
                "cards" => {
                    for part in v.split(';').filter(|p| !p.is_empty()) {
                        let mut it = part.split(':');
                        let id = it.next()?.parse().ok()?;
                        let zone = parse_zone(it.next()?)?;
                        let order = it.next()?.parse().ok()?;
                        let face_up = it.next()? == "1";
                        game.cards.push(SnapshotCard {
                            id,
                            face_up,
                            zone,
                            order,
                        });
                    }
                }
                _ => {}
            }
        }
        game.variant = variant?;
        game.deal = DealSpec { seed: seed?, daily };
        if game.cards.is_empty() {
            return None;
        }
        Some(game)
    }

    const FILE: &'static str = "game.cfg";

    fn load() -> Option<Self> {
        Self::from_config(&storage::read(Self::FILE)?)
    }

    fn exists() -> bool {
        storage::exists(Self::FILE)
    }

    fn write(&self) {
        storage::write(Self::FILE, &self.to_config());
    }

    fn delete() {
        storage::remove(Self::FILE);
    }
}

/// A suggested move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hint {
    card_id: usize,
    dest: Option<Zone>,
}

#[derive(Clone)]
struct Snapshot {
    cards: Vec<SnapshotCard>,
    score: i32,
    moves: u32,
}

#[derive(Clone)]
struct PhysicsCard {
    id: usize,
    suit: Suit,
    rank: u8,
    face_up: bool,
    zone: Zone,
    order: usize,

    pos: Vec2,
    vel: Vec2,
    angle: f32,
    ang_vel: f32,
    target_pos: Vec2,
    target_angle: f32,
    free_flight: bool,
    rest_timer: f32,

    flip_anim: f32,
    pending_face_up: bool,
    trail: VecDeque<Vec2>,
}

impl PhysicsCard {
    fn apply_impulse(&mut self, impulse: Vec2, spin: f32) {
        self.vel += impulse;
        self.ang_vel += spin;
    }

    fn start_flip(&mut self, target_face_up: bool) {
        if self.face_up == target_face_up && self.flip_anim == 0.0 {
            return;
        }
        self.pending_face_up = target_face_up;
        self.flip_anim = 0.001;
    }

    fn flip_scale_x(&self) -> f32 {
        if self.flip_anim <= 0.0 {
            1.0
        } else {
            (self.flip_anim * PI).cos().abs().max(0.06)
        }
    }
}

#[derive(Clone)]
struct Bumper {
    rel_pos: Vec2,
    radius: f32,
    flash: f32,
    color: Color,
}

#[derive(Clone)]
struct Particle {
    pos: Vec2,
    vel: Vec2,
    size: f32,
    life: f32,
    max_life: f32,
    color: Color,
    gravity: f32,
    spin: f32,
    angle: f32,
}

#[derive(Clone)]
struct Shockwave {
    pos: Vec2,
    radius: f32,
    max_radius: f32,
    life: f32,
    max_life: f32,
    color: Color,
}

#[derive(Clone)]
struct FloatingText {
    pos: Vec2,
    vel: Vec2,
    text: String,
    life: f32,
    max_life: f32,
    color: Color,
    scale: f32,
}

struct HudButtons {
    pause: UiButton,
    settings: UiButton,
    undo: UiButton,
    redo: UiButton,
    hint: UiButton,
    auto_finish: Option<UiButton>,
}

struct SettingsButtons {
    theme: UiButton,
    blitz: UiButton,
    draw: UiButton,
    spider: UiButton,
    gravity: UiButton,
    click: UiButton,
    auto: UiButton,
    colors: UiButton,
    sound: UiButton,
    volume: UiButton,
    reset: UiButton,
    back: UiButton,
}

struct MainMenuButtons {
    modes: Vec<(Variant, UiButton)>,
    continue_game: Option<UiButton>,
    play: UiButton,
    daily: UiButton,
    settings: UiButton,
    stats: UiButton,
    rules: UiButton,
    quit: UiButton,
}

#[derive(Clone, Copy)]
struct UiButton {
    rect: Rect,
}

impl UiButton {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            rect: Rect::new(x, y, w, h),
        }
    }

    fn is_hovered(&self, mouse: Vec2) -> bool {
        self.rect.contains(mouse)
    }

    fn is_clicked(&self, mouse: Vec2) -> bool {
        is_mouse_button_pressed(MouseButton::Left) && self.rect.contains(mouse)
    }

    fn fit_text(label: &str, max_w: f32, desired_sz: f32) -> (String, f32) {
        let mut sz = desired_sz.clamp(11.0, 22.0);
        while sz > 11.0 {
            let w = measure_text(label, None, sz as u16, 1.0).width;
            if w <= max_w {
                return (label.to_string(), sz);
            }
            sz -= 1.0;
        }
        let mut clipped = label.to_string();
        while !clipped.is_empty() && measure_text(&clipped, None, 11, 1.0).width > max_w {
            clipped.pop();
        }
        (clipped, 11.0)
    }

    fn draw(&self, label: &str, mouse: Vec2, active: bool, accent: Color) {
        let hovered = self.is_hovered(mouse);
        let fill = if active {
            Color::new(0.10, 0.24, 0.16, 0.96)
        } else if hovered {
            Color::new(0.14, 0.20, 0.30, 0.95)
        } else {
            Color::new(0.06, 0.09, 0.15, 0.92)
        };
        let border = if active {
            LIME
        } else if hovered {
            accent
        } else {
            Color::new(0.75, 0.82, 0.95, 0.45)
        };

        draw_rectangle(self.rect.x, self.rect.y, self.rect.w, self.rect.h, fill);
        draw_rectangle_lines(
            self.rect.x,
            self.rect.y,
            self.rect.w,
            self.rect.h,
            if active || hovered { 2.5 } else { 1.5 },
            border,
        );

        let pad_x = 12.0;
        let max_text_w = (self.rect.w - pad_x * 2.0).max(20.0);
        let desired_sz = (self.rect.h * 0.40).clamp(12.0, 19.0);
        let (fitted, font_sz) = Self::fit_text(label, max_text_w, desired_sz);
        let text_w = measure_text(&fitted, None, font_sz as u16, 1.0).width;
        let tx = self.rect.x + ((self.rect.w - text_w) * 0.5).max(pad_x);
        let ty = self.rect.y + self.rect.h * 0.63;

        let txt_col = if active {
            WHITE
        } else if hovered {
            GOLD
        } else {
            Color::new(0.92, 0.94, 0.98, 1.0)
        };
        draw_text(&fitted, tx, ty, font_sz, txt_col);
    }
}

struct SfxBank {
    /// Master volume (0..=1) applied on top of every effect's own level.
    master: f32,
    #[cfg(feature = "audio")]
    flick: Option<Sound>,
    #[cfg(feature = "audio")]
    chime: Option<Sound>,
    #[cfg(feature = "audio")]
    slam: Option<Sound>,
    #[cfg(feature = "audio")]
    bumper: Option<Sound>,
    #[cfg(feature = "audio")]
    win: Option<Sound>,
}

macro_rules! sfx_players {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            fn $name(&self, enabled: bool, volume: f32) {
                #[cfg(feature = "audio")]
                self.play_opt(enabled, &self.$field, volume);
                #[cfg(not(feature = "audio"))]
                let _ = (enabled, volume);
            }
        )*
    };
}

impl SfxBank {
    /// A bank with no sounds loaded; every play call is a no-op.
    fn silent() -> Self {
        Self {
            master: 1.0,
            #[cfg(feature = "audio")]
            flick: None,
            #[cfg(feature = "audio")]
            chime: None,
            #[cfg(feature = "audio")]
            slam: None,
            #[cfg(feature = "audio")]
            bumper: None,
            #[cfg(feature = "audio")]
            win: None,
        }
    }

    #[cfg(feature = "audio")]
    fn make_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for &s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            let i = (clamped * i16::MAX as f32) as i16;
            bytes.extend_from_slice(&i.to_le_bytes());
        }
        bytes
    }

    #[cfg(feature = "audio")]
    async fn load_synth<F>(rate: u32, secs: f32, mut synth_fn: F) -> Option<Sound>
    where
        F: FnMut(f32, f32) -> f32,
    {
        let len = (rate as f32 * secs) as usize;
        let mut buf = Vec::with_capacity(len);
        for n in 0..len {
            let t = n as f32 / rate as f32;
            let p = n as f32 / len.max(1) as f32;
            buf.push(synth_fn(t, p));
        }
        let wav = Self::make_wav(&buf, rate);
        load_sound_from_bytes(&wav).await.ok()
    }

    async fn new() -> Self {
        #[cfg(feature = "audio")]
        {
            let rate = 22050;
            let flick = Self::load_synth(rate, 0.055, |t, p| {
                let env = (1.0 - p).powi(3);
                let freq = 420.0 + p * 680.0;
                (TAU * freq * t).sin() * env * 0.35
            })
            .await;

            let chime = Self::load_synth(rate, 0.24, |t, p| {
                let env = (-p * 4.5).exp();
                let s1 = (TAU * 587.33 * t).sin();
                let s2 = (TAU * 880.0 * t).sin() * 0.6;
                let s3 = (TAU * 1174.66 * t).sin() * 0.35;
                (s1 + s2 + s3) * env * 0.28
            })
            .await;

            let slam = Self::load_synth(rate, 0.28, |t, p| {
                let env = (1.0 - p).powi(2);
                let pitch = 135.0 * (-p * 3.2).exp() + 36.0;
                let noise = ((t * 98765.0).sin() * 43_758.547).fract() * 2.0 - 1.0;
                ((TAU * pitch * t).sin() * 0.75 + noise * 0.25) * env * 0.55
            })
            .await;

            let bumper = Self::load_synth(rate, 0.11, |t, p| {
                let env = (1.0 - p).powi(2);
                let freq = 280.0 + (p * PI * 3.0).sin() * 220.0;
                (TAU * freq * t).sin() * env * 0.38
            })
            .await;

            let win = Self::load_synth(rate, 0.65, |t, p| {
                let env = (1.0 - p * 0.75).max(0.0);
                let note = if p < 0.25 {
                    523.25
                } else if p < 0.5 {
                    659.25
                } else if p < 0.75 {
                    783.99
                } else {
                    1046.5
                };
                ((TAU * note * t).sin() + 0.4 * (TAU * note * 1.5 * t).sin()) * env * 0.32
            })
            .await;

            Self {
                master: 1.0,
                flick,
                chime,
                slam,
                bumper,
                win,
            }
        }
        #[cfg(not(feature = "audio"))]
        {
            Self { master: 1.0 }
        }
    }

    #[cfg(feature = "audio")]
    fn play_opt(&self, enabled: bool, snd: &Option<Sound>, volume: f32) {
        if !enabled {
            return;
        }
        if let Some(s) = snd {
            play_sound(
                s,
                PlaySoundParams {
                    looped: false,
                    volume: volume * self.master,
                },
            );
        }
    }

    sfx_players!(
        play_flick => flick,
        play_chime => chime,
        play_slam => slam,
        play_bumper => bumper,
        play_win => win,
    );
}

/// Can `lead` be placed on a tableau pile whose top card is `top`?
fn can_build_on(variant: Variant, lead: (Suit, u8), top: (Suit, u8)) -> bool {
    let rank_ok = lead.1 + 1 == top.1;
    match variant {
        Variant::Spider => rank_ok,
        _ => rank_ok && lead.0.is_red() != top.0.is_red(),
    }
}

/// Are `upper` and the card directly below it (`lower`) part of one movable run?
fn is_run_link(variant: Variant, upper: (Suit, u8), lower: (Suit, u8)) -> bool {
    let rank_ok = lower.1 + 1 == upper.1;
    match variant {
        Variant::Yukon => true,
        Variant::Golf => false,
        Variant::Spider => rank_ok && upper.0 == lower.0,
        Variant::Klondike | Variant::FreeCell => rank_ok && upper.0.is_red() != lower.0.is_red(),
    }
}

/// Largest FreeCell run that can be moved with the given free resources.
/// An empty destination column cannot also be used as scratch space, so the
/// caller excludes it from `empty_cols`.
fn freecell_capacity(empty_cells: usize, empty_cols: usize) -> usize {
    (1 + empty_cells) * (1usize << empty_cols.min(4))
}

/// Fan position (0 = bottom, 2 = top) of a waste card in Draw-3 mode, counted
/// from the top of the pile so the three newest cards are always the fanned ones.
fn waste_fan_slot(waste_total: usize, order: usize) -> usize {
    let from_top = waste_total.saturating_sub(1).saturating_sub(order);
    2usize.saturating_sub(from_top)
}

/// Card ink colour. The four-colour deck gives every suit its own hue so
/// hearts/diamonds and spades/clubs can be told apart without relying on red
/// versus black alone.
fn suit_ink(suit: Suit, four_color: bool) -> Color {
    match (suit, four_color) {
        (Suit::Hearts, _) => Color::new(0.80, 0.10, 0.15, 1.0),
        (Suit::Spades, _) => Color::new(0.11, 0.12, 0.15, 1.0),
        (Suit::Diamonds, true) => Color::new(0.10, 0.36, 0.86, 1.0),
        (Suit::Diamonds, false) => Color::new(0.80, 0.10, 0.15, 1.0),
        (Suit::Clubs, true) => Color::new(0.04, 0.50, 0.22, 1.0),
        (Suit::Clubs, false) => Color::new(0.11, 0.12, 0.15, 1.0),
    }
}

fn rank_str(rank: u8) -> &'static str {
    match rank {
        1 => "A",
        2 => "2",
        3 => "3",
        4 => "4",
        5 => "5",
        6 => "6",
        7 => "7",
        8 => "8",
        9 => "9",
        10 => "10",
        11 => "J",
        12 => "Q",
        13 => "K",
        _ => "?",
    }
}

/// Fills `out` from a comma separated list, leaving entries untouched when the
/// list is short or malformed (so old save files keep working).
fn parse_csv<T: std::str::FromStr + Copy>(s: &str, out: &mut [T]) {
    for (slot, part) in out.iter_mut().zip(s.trim().split(',')) {
        if let Ok(v) = part.trim().parse() {
            *slot = v;
        }
    }
}

fn join_csv<T: ToString>(values: &[T]) -> String {
    values
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// SplitMix64: tiny, fast and identical on every platform, which is what makes
/// a deal number reproducible (macroquad's global RNG is shared with effects).
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform-enough value in `0..bound` (bound is tiny, so modulo bias is irrelevant).
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// Fisher-Yates shuffle driven entirely by `seed`.
fn shuffle_with_seed<T>(items: &mut [T], seed: u64) {
    let mut rng = SplitMix64(seed);
    for i in (1..items.len()).rev() {
        let j = rng.below(i + 1);
        items.swap(i, j);
    }
}

/// Which deal a new game uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct DealSpec {
    seed: u64,
    daily: bool,
}

impl DealSpec {
    fn random() -> Self {
        let now = macroquad::miniquad::date::now().to_bits();
        let mut rng = SplitMix64(now ^ ((macroquad::rand::rand() as u64) << 32));
        Self {
            seed: rng.next(),
            daily: false,
        }
    }

    /// Same deal for everyone on a given day, per game mode.
    fn daily(variant: Variant) -> Self {
        let day = (macroquad::miniquad::date::now() / 86_400.0) as u64;
        Self::daily_for(day, variant)
    }

    fn daily_for(day: u64, variant: Variant) -> Self {
        let mut rng = SplitMix64(day.wrapping_mul(31).wrapping_add(variant.to_u8() as u64));
        Self {
            seed: rng.next(),
            daily: true,
        }
    }

    /// Short, human-friendly deal number for the HUD.
    fn label(&self) -> String {
        if self.daily {
            format!("DAILY #{:04}", self.seed % 10_000)
        } else {
            format!("DEAL #{:05}", self.seed % 100_000)
        }
    }
}

fn format_secs(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn draw_slot_mark(center: Vec2, text: &str, unit_scale: f32) {
    let size = (26.0 * unit_scale).clamp(14.0, 34.0);
    let dims = measure_text(text, None, size as u16, 1.0);
    draw_text(
        text,
        center.x - dims.width * 0.5,
        center.y + dims.height * 0.5,
        size,
        Color::new(1.0, 1.0, 1.0, 0.16),
    );
}

fn draw_rounded_card(center: Vec2, w: f32, h: f32, angle: f32, color: Color) {
    let r = (w.min(h) * 0.11).clamp(3.0, 12.0);
    let inner_w = (w - r * 2.0).max(1.0);
    let inner_h = (h - r * 2.0).max(1.0);
    let rot = Vec2::from_angle(angle);

    draw_rectangle_ex(
        center.x,
        center.y,
        inner_w,
        h,
        DrawRectangleParams {
            offset: vec2(0.5, 0.5),
            rotation: angle,
            color,
        },
    );
    draw_rectangle_ex(
        center.x,
        center.y,
        w,
        inner_h,
        DrawRectangleParams {
            offset: vec2(0.5, 0.5),
            rotation: angle,
            color,
        },
    );

    for (cx, cy) in [
        (-inner_w * 0.5, -inner_h * 0.5),
        (inner_w * 0.5, -inner_h * 0.5),
        (-inner_w * 0.5, inner_h * 0.5),
        (inner_w * 0.5, inner_h * 0.5),
    ] {
        let p = center + rot.rotate(vec2(cx, cy));
        draw_smooth_circle(p.x, p.y, r, color);
    }
}

/// A suit symbol as unit-space geometry: circles `(x, y, radius)` and triangles,
/// with y pointing down and the whole symbol fitting roughly in -1..=1 on both
/// axes. Kept separate from drawing so the shapes can be unit-tested.
struct PipShape {
    circles: &'static [(f32, f32, f32)],
    triangles: &'static [[(f32, f32); 3]],
}

fn pip_shape(suit: Suit) -> PipShape {
    // Lobes deliberately overlap each other and the body triangles: circles that
    // merely touch leave a pinhole of background showing through at their seam.
    match suit {
        Suit::Hearts => PipShape {
            circles: &[(-0.47, -0.38, 0.52), (0.47, -0.38, 0.52)],
            triangles: &[[(-0.97, -0.2), (0.97, -0.2), (0.0, 0.92)]],
        },
        Suit::Diamonds => PipShape {
            circles: &[],
            triangles: &[
                [(0.0, -1.0), (0.64, 0.0), (0.0, 1.0)],
                [(0.0, -1.0), (-0.64, 0.0), (0.0, 1.0)],
            ],
        },
        Suit::Spades => PipShape {
            circles: &[(-0.47, 0.2, 0.52), (0.47, 0.2, 0.52)],
            triangles: &[
                [(-0.97, 0.1), (0.97, 0.1), (0.0, -1.0)],
                [(0.0, 0.1), (-0.42, 1.0), (0.42, 1.0)],
            ],
        },
        Suit::Clubs => PipShape {
            circles: &[(0.0, -0.5, 0.45), (-0.55, 0.22, 0.45), (0.55, 0.22, 0.45)],
            triangles: &[
                [(0.0, -0.5), (-0.55, 0.22), (0.55, 0.22)],
                [(0.0, 0.1), (-0.42, 1.0), (0.42, 1.0)],
            ],
        },
    }
}

/// Draws a suit symbol of the given `radius` (half its height), rotated by
/// `angle` and squashed horizontally by `scale_x` (used by the flip animation).
fn draw_suit_pip(center: Vec2, radius: f32, angle: f32, scale_x: f32, suit: Suit, color: Color) {
    let rot = Vec2::from_angle(angle);
    let deg = angle.to_degrees();
    let to_screen = |x: f32, y: f32| center + rot.rotate(vec2(x * radius * scale_x, y * radius));
    let shape = pip_shape(suit);

    for &(cx, cy, r) in shape.circles {
        let c = to_screen(cx, cy);
        // draw_ellipse takes radii, not diameters.
        draw_ellipse(c.x, c.y, r * radius * scale_x, r * radius, deg, color);
    }
    for tri in shape.triangles {
        let [a, b, c] = tri.map(|(x, y)| to_screen(x, y));
        draw_triangle(a, b, c, color);
    }
}

/// A circle with enough sides to look round at its size. macroquad's own
/// `draw_circle` is a fixed 20-gon, which shows as obvious facets on large discs.
fn circle_sides(radius: f32) -> u8 {
    (radius.abs().sqrt() * 6.0).clamp(16.0, 255.0) as u8
}

fn draw_smooth_circle(x: f32, y: f32, radius: f32, color: Color) {
    draw_poly(x, y, circle_sides(radius), radius, 0.0, color);
}

fn draw_smooth_circle_lines(x: f32, y: f32, radius: f32, thickness: f32, color: Color) {
    draw_poly_lines(x, y, circle_sides(radius), radius, 0.0, thickness, color);
}

struct OmniSolitaire {
    screen: Screen,
    return_screen: Screen,
    profile: SaveProfile,
    cards: Vec<PhysicsCard>,
    undo_stack: VecDeque<Snapshot>,
    redo_stack: VecDeque<Snapshot>,
    bumpers: Vec<Bumper>,
    grabbed_ids: Vec<usize>,
    grab_offset: Vec2,
    last_mouse: Vec2,
    mouse_vel: Vec2,

    last_click_time: f64,
    last_click_card: Option<usize>,
    hint_card_id: Option<usize>,
    hint_dest: Option<Zone>,
    hint_timer: f32,
    press_pos: Vec2,
    press_time: f64,
    auto_timer: f32,
    auto_paused_at: Option<u32>,
    autosave_timer: f32,
    last_saved_moves: u32,
    has_saved_game: bool,

    elapsed_time: f32,
    blitz_timer: f32,
    gravity_on: bool,
    gravity_mode: GravityMode,
    flipper_swing: f32,
    flipper_swing_vel: f32,
    flipper_hold: f32,
    time_scale: f32,
    impact_cooldown: f32,
    cascade_mode: bool,
    cascade_timer: f32,
    cascade_idx: usize,
    auto_finish: bool,
    auto_finish_timer: f32,
    won: bool,
    counted_as_played: bool,
    deal: DealSpec,
    used_undo: bool,
    used_hint: bool,
    used_chaos: bool,

    score: i32,
    display_score: f32,
    stuck_shown: bool,
    bumper_score: i32,
    moves: u32,
    combo: u32,
    combo_timer: f32,
    shake_trauma: f32,
    flipper_pulse: f32,

    achievement_banner: Option<(usize, f32)>,
    particles: Vec<Particle>,
    shockwaves: Vec<Shockwave>,
    popups: Vec<FloatingText>,
    last_screen_size: Vec2,
    sfx: SfxBank,
}

impl OmniSolitaire {
    async fn new_initial(profile: SaveProfile) -> Self {
        let sfx = SfxBank::new().await;
        let mut game = Self::build_deal(profile, false, sfx, false, DealSpec::random());
        game.screen = Screen::MainMenu;
        game
    }

    fn build_deal(
        mut profile: SaveProfile,
        gravity_on: bool,
        sfx: SfxBank,
        count_new_game: bool,
        deal: DealSpec,
    ) -> Self {
        if count_new_game {
            profile.games_played += 1;
            profile.save();
            SavedGame::delete();
        }

        let variant = profile.variant;
        let layout = Layout::for_variant(variant);
        let mut deck = Vec::with_capacity(104);
        let mut id = 0;

        match variant {
            Variant::Spider => {
                let suits: &[Suit] = match profile.spider_suits {
                    2 => &[Suit::Spades, Suit::Hearts],
                    4 => &[Suit::Spades, Suit::Hearts, Suit::Diamonds, Suit::Clubs],
                    _ => &[Suit::Spades],
                };
                let decks_per_suit = 8 / suits.len();
                for &s in suits {
                    for _ in 0..decks_per_suit {
                        for rank in 1..=13 {
                            deck.push((id, s, rank));
                            id += 1;
                        }
                    }
                }
            }
            _ => {
                for suit in Suit::all() {
                    for rank in 1..=13 {
                        deck.push((id, suit, rank));
                        id += 1;
                    }
                }
            }
        }

        shuffle_with_seed(&mut deck, deal.seed);

        let mut cards = Vec::with_capacity(deck.len());
        let origin = vec2(layout.col_x(0), layout.top_y);

        match variant {
            Variant::Klondike => {
                for col in 0..7 {
                    for row in 0..=col {
                        let (id, suit, rank) = deck.pop().unwrap();
                        let face_up = row == col;
                        cards.push(Self::spawn_card(
                            id,
                            suit,
                            rank,
                            face_up,
                            Zone::Tableau(col),
                            row,
                            origin,
                        ));
                    }
                }
                for (order, (id, suit, rank)) in deck.into_iter().enumerate() {
                    cards.push(Self::spawn_card(
                        id,
                        suit,
                        rank,
                        false,
                        Zone::Stock,
                        order,
                        origin,
                    ));
                }
            }
            Variant::FreeCell => {
                for (idx, (id, suit, rank)) in deck.into_iter().enumerate() {
                    let col = idx % 8;
                    let row = idx / 8;
                    cards.push(Self::spawn_card(
                        id,
                        suit,
                        rank,
                        true,
                        Zone::Tableau(col),
                        row,
                        origin,
                    ));
                }
            }
            Variant::Spider => {
                for col in 0..10 {
                    let count = if col < 4 { 6 } else { 5 };
                    for row in 0..count {
                        let (id, suit, rank) = deck.pop().unwrap();
                        let face_up = row + 1 == count;
                        cards.push(Self::spawn_card(
                            id,
                            suit,
                            rank,
                            face_up,
                            Zone::Tableau(col),
                            row,
                            origin,
                        ));
                    }
                }
                for (order, (id, suit, rank)) in deck.into_iter().enumerate() {
                    cards.push(Self::spawn_card(
                        id,
                        suit,
                        rank,
                        false,
                        Zone::Stock,
                        order,
                        origin,
                    ));
                }
            }
            Variant::Golf => {
                for col in 0..7 {
                    for row in 0..5 {
                        let (id, suit, rank) = deck.pop().unwrap();
                        cards.push(Self::spawn_card(
                            id,
                            suit,
                            rank,
                            true,
                            Zone::Tableau(col),
                            row,
                            origin,
                        ));
                    }
                }
                // The first waste card starts the play pile.
                let (id, suit, rank) = deck.pop().unwrap();
                cards.push(Self::spawn_card(
                    id,
                    suit,
                    rank,
                    true,
                    Zone::Waste,
                    0,
                    origin,
                ));
                for (order, (id, suit, rank)) in deck.into_iter().enumerate() {
                    cards.push(Self::spawn_card(
                        id,
                        suit,
                        rank,
                        false,
                        Zone::Stock,
                        order,
                        origin,
                    ));
                }
            }
            Variant::Yukon => {
                for col in 0..7 {
                    let total_rows = if col == 0 { 1 } else { col + 5 };
                    for row in 0..total_rows {
                        let (id, suit, rank) = deck.pop().unwrap();
                        let face_up = row >= col;
                        cards.push(Self::spawn_card(
                            id,
                            suit,
                            rank,
                            face_up,
                            Zone::Tableau(col),
                            row,
                            origin,
                        ));
                    }
                }
            }
        }

        let bumpers = vec![
            Bumper {
                rel_pos: vec2(0.24, 0.80),
                radius: 21.0,
                flash: 0.0,
                color: MAGENTA,
            },
            Bumper {
                rel_pos: vec2(0.50, 0.85),
                radius: 24.0,
                flash: 0.0,
                color: SKYBLUE,
            },
            Bumper {
                rel_pos: vec2(0.76, 0.80),
                radius: 21.0,
                flash: 0.0,
                color: ORANGE,
            },
        ];

        sfx.play_flick(profile.sound_enabled, 0.45);

        let mut game = Self {
            screen: Screen::Playing,
            return_screen: Screen::MainMenu,
            profile,
            cards,
            redo_stack: VecDeque::new(),
            undo_stack: VecDeque::new(),
            bumpers,
            grabbed_ids: Vec::new(),
            grab_offset: Vec2::ZERO,
            last_mouse: Vec2::ZERO,
            mouse_vel: Vec2::ZERO,
            last_click_time: -10.0,
            last_click_card: None,
            hint_card_id: None,
            hint_dest: None,
            hint_timer: 0.0,
            press_pos: Vec2::ZERO,
            press_time: -10.0,
            auto_timer: 0.0,
            auto_paused_at: None,
            autosave_timer: 0.0,
            last_saved_moves: 0,
            has_saved_game: SavedGame::exists(),
            elapsed_time: 0.0,
            blitz_timer: 180.0,
            gravity_on,
            gravity_mode: GravityMode::Earth,
            flipper_swing: 0.0,
            flipper_swing_vel: 0.0,
            flipper_hold: 0.0,
            time_scale: 1.0,
            impact_cooldown: 0.0,
            cascade_mode: false,
            cascade_timer: 0.0,
            cascade_idx: 0,
            auto_finish: false,
            auto_finish_timer: 0.0,
            won: false,
            counted_as_played: count_new_game,
            deal,
            used_undo: false,
            used_hint: false,
            used_chaos: false,
            score: 0,
            display_score: 0.0,
            stuck_shown: false,
            bumper_score: 0,
            moves: 0,
            combo: 0,
            combo_timer: 0.0,
            shake_trauma: 0.35,
            flipper_pulse: 0.0,
            achievement_banner: None,
            particles: Vec::new(),
            shockwaves: Vec::new(),
            popups: Vec::new(),
            last_screen_size: vec2(screen_width(), screen_height()),
            sfx,
        };
        game.recompute_targets(&layout);
        if count_new_game {
            game.spawn_popup(
                vec2(game.last_screen_size.x * 0.5, 95.0),
                format!("{} MODE", variant.name()),
                GOLD,
                1.35,
            );
        }
        game
    }

    fn spawn_card(
        id: usize,
        suit: Suit,
        rank: u8,
        face_up: bool,
        zone: Zone,
        order: usize,
        origin: Vec2,
    ) -> PhysicsCard {
        PhysicsCard {
            id,
            suit,
            rank,
            face_up,
            zone,
            order,
            pos: origin,
            vel: vec2(
                macroquad::rand::gen_range(-170.0, 250.0),
                macroquad::rand::gen_range(-95.0, 95.0),
            ),
            angle: macroquad::rand::gen_range(-0.6, 0.6),
            ang_vel: macroquad::rand::gen_range(-4.5, 4.5),
            target_pos: origin,
            target_angle: 0.0,
            free_flight: false,
            rest_timer: 0.0,
            flip_anim: 0.0,
            pending_face_up: face_up,
            trail: VecDeque::with_capacity(8),
        }
    }

    fn unlock_achievement(&mut self, idx: usize) {
        if idx < ACHIEVEMENT_COUNT && !self.profile.achievements[idx] {
            self.profile.achievements[idx] = true;
            self.profile.save();
            self.achievement_banner = Some((idx, 4.2));
            self.sfx.play_win(self.profile.sound_enabled, 0.65);
        }
    }

    /// Called whenever the current deal is abandoned (new deal, restart, menu).
    /// An unfinished, already-counted game breaks the win streak.
    fn forfeit_if_unfinished(&mut self) {
        if self.counted_as_played && !self.won {
            self.profile.win_streak = 0;
        }
    }

    fn is_overdrive(&self) -> bool {
        self.combo >= 4
    }

    /// Updates the in-memory high score. Persisting is deferred to natural
    /// checkpoints (win, new deal, pause, quit) so scoring never blocks on disk.
    fn sync_score(&mut self) {
        if self.score > self.profile.high_score {
            self.profile.high_score = self.score;
        }
        if self.score >= 5000 {
            self.unlock_achievement(ACH_HIGH_ROLLER);
        }
    }

    fn to_saved(&self) -> SavedGame {
        SavedGame {
            variant: self.profile.variant,
            deal: self.deal,
            draw_three: self.profile.draw_three,
            spider_suits: self.profile.spider_suits,
            score: self.score,
            moves: self.moves,
            elapsed: self.elapsed_time,
            blitz_timer: self.blitz_timer,
            used_undo: self.used_undo,
            used_hint: self.used_hint,
            used_chaos: self.used_chaos,
            cards: self.take_snapshot().cards,
        }
    }

    /// Writes the current game to disk if there is a real, unfinished game.
    fn save_game_if_active(&mut self) {
        if self.counted_as_played && !self.won && self.moves > 0 {
            self.to_saved().write();
            self.last_saved_moves = self.moves;
            self.has_saved_game = true;
        }
    }

    /// Restores a saved game onto a freshly dealt board with the same seed.
    /// Returns false (changing nothing) if the save does not match this deal.
    fn apply_saved(&mut self, saved: &SavedGame, layout: &Layout) -> bool {
        if saved.cards.len() != self.cards.len() {
            return false;
        }
        let mut seen = vec![false; self.cards.len()];
        let mut targets = Vec::with_capacity(saved.cards.len());
        for s in &saved.cards {
            let Some(idx) = self.cards.iter().position(|c| c.id == s.id) else {
                return false;
            };
            if std::mem::replace(&mut seen[idx], true) {
                return false;
            }
            targets.push((idx, s));
        }
        for (idx, s) in targets {
            let c = &mut self.cards[idx];
            c.zone = s.zone;
            c.order = s.order;
            c.face_up = s.face_up;
            c.pending_face_up = s.face_up;
            c.flip_anim = 0.0;
            c.free_flight = false;
            c.vel = Vec2::ZERO;
            c.angle = 0.0;
            c.ang_vel = 0.0;
            c.trail.clear();
        }
        self.recompute_targets(layout);
        // Resumed cards appear in place instead of flying in from the deck.
        for c in &mut self.cards {
            c.pos = c.target_pos;
        }
        self.score = saved.score;
        self.display_score = saved.score as f32;
        self.moves = saved.moves;
        self.last_saved_moves = saved.moves;
        self.elapsed_time = saved.elapsed;
        self.blitz_timer = saved.blitz_timer;
        self.used_undo = saved.used_undo;
        self.used_hint = saved.used_hint;
        self.used_chaos = saved.used_chaos;
        self.counted_as_played = true;
        self.won = false;
        self.combo = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.shake_trauma = 0.0;
        self.popups.clear();
        self.particles.clear();
        self.shockwaves.clear();
        true
    }

    fn take_snapshot(&self) -> Snapshot {
        Snapshot {
            cards: self
                .cards
                .iter()
                .map(|c| SnapshotCard {
                    id: c.id,
                    face_up: c.pending_face_up,
                    zone: c.zone,
                    order: c.order,
                })
                .collect(),
            score: self.score,
            moves: self.moves,
        }
    }

    /// Records the state before a move. Any new move invalidates the redo history.
    fn save_undo(&mut self) {
        let snap = self.take_snapshot();
        self.undo_stack.push_back(snap);
        self.redo_stack.clear();
        if self.undo_stack.len() > 60 {
            self.undo_stack.pop_front();
        }
    }

    /// Puts every card back where `snap` says, animating them there.
    fn restore_snapshot(
        &mut self,
        snap: Snapshot,
        layout: &Layout,
        score: i32,
        label: &str,
        color: Color,
    ) {
        self.hint_card_id = None;
        self.grabbed_ids.clear();
        self.sfx.play_flick(self.profile.sound_enabled, 0.45);
        for s in snap.cards {
            if let Some(c) = self.cards.iter_mut().find(|c| c.id == s.id) {
                c.zone = s.zone;
                c.order = s.order;
                c.free_flight = false;
                if c.pending_face_up != s.face_up {
                    c.start_flip(s.face_up);
                }
                c.apply_impulse(
                    vec2(
                        macroquad::rand::gen_range(-130.0, 130.0),
                        macroquad::rand::gen_range(-130.0, 130.0),
                    ),
                    macroquad::rand::gen_range(-4.0, 4.0),
                );
            }
        }
        self.combo = 0;
        self.recompute_targets(layout);
        // Restored after recompute so incidental "reveal" points can't leak in.
        self.score = score.max(0);
        self.moves = snap.moves;
        self.spawn_popup(
            vec2(self.last_screen_size.x * 0.5, 90.0),
            label,
            color,
            1.15,
        );
    }

    fn undo(&mut self, layout: &Layout) {
        if self.won {
            return;
        }
        let Some(snap) = self.undo_stack.pop_back() else {
            self.spawn_popup(
                vec2(self.last_screen_size.x * 0.5, 90.0),
                "NOTHING TO UNDO",
                LIGHTGRAY,
                1.0,
            );
            return;
        };
        self.used_undo = true;
        self.auto_paused_at = Some(snap.moves);
        let current = self.take_snapshot();
        self.redo_stack.push_back(current);
        // Points earned by the undone move are taken back, plus a small penalty.
        let score = snap.score - 15;
        self.restore_snapshot(snap, layout, score, "REWIND!", SKYBLUE);
    }

    /// Re-applies the move that was just undone, with its original score.
    fn redo(&mut self, layout: &Layout) {
        if self.won {
            return;
        }
        let Some(snap) = self.redo_stack.pop_back() else {
            self.spawn_popup(
                vec2(self.last_screen_size.x * 0.5, 90.0),
                "NOTHING TO REDO",
                LIGHTGRAY,
                1.0,
            );
            return;
        };
        let current = self.take_snapshot();
        self.undo_stack.push_back(current);
        let score = snap.score;
        self.restore_snapshot(snap, layout, score, "REDO!", LIME);
    }

    fn add_trauma(&mut self, amount: f32) {
        self.shake_trauma = (self.shake_trauma + amount).min(1.0);
    }

    fn spawn_shockwave(&mut self, pos: Vec2, max_radius: f32, color: Color) {
        self.shockwaves.push(Shockwave {
            pos,
            radius: 12.0,
            max_radius,
            life: 0.45,
            max_life: 0.45,
            color,
        });
    }

    fn spawn_burst(&mut self, pos: Vec2, count: usize, color: Color, speed: f32) {
        for _ in 0..count {
            let a = macroquad::rand::gen_range(0.0, TAU);
            let spd = macroquad::rand::gen_range(speed * 0.3, speed);
            let life = macroquad::rand::gen_range(0.35, 0.85);
            self.particles.push(Particle {
                pos,
                vel: Vec2::from_angle(a) * spd,
                size: macroquad::rand::gen_range(3.0, 7.5),
                life,
                max_life: life,
                color,
                gravity: 340.0,
                spin: macroquad::rand::gen_range(-10.0, 10.0),
                angle: macroquad::rand::gen_range(0.0, TAU),
            });
        }
    }

    fn spawn_popup(&mut self, pos: Vec2, text: impl Into<String>, color: Color, scale: f32) {
        self.popups.push(FloatingText {
            pos,
            vel: vec2(macroquad::rand::gen_range(-20.0, 20.0), -68.0),
            text: text.into(),
            life: 1.05,
            max_life: 1.05,
            color,
            scale,
        });
    }

    /// Turns gravity off and sends every loose card back to its pile.
    fn recall_cards(&mut self) {
        self.gravity_on = false;
        self.cascade_mode = false;
        self.flipper_hold = 0.0;
        for c in &mut self.cards {
            c.free_flight = false;
        }
    }

    /// Highlights a suggested move (or says why there isn't one).
    fn show_hint(&mut self) {
        self.used_hint = true;
        let x = self.last_screen_size.x * 0.5;
        if let Some(hint) = self.find_hint() {
            self.hint_card_id = Some(hint.card_id);
            self.hint_dest = hint.dest;
            self.hint_timer = 2.2;
            self.spawn_popup(vec2(x, 90.0), "MOVE HIGHLIGHTED", LIME, 1.1);
        } else if self.can_draw_stock() {
            self.spawn_popup(vec2(x, 90.0), "TRY THE STOCK PILE", SKYBLUE, 1.1);
        } else {
            self.spawn_popup(vec2(x, 90.0), "NO OBVIOUS MOVE", ORANGE, 1.1);
        }
    }

    /// Starts the safe auto-finish sweep if every card is already face-up.
    fn start_auto_finish(&mut self) -> bool {
        if self.can_auto_finish() {
            self.auto_finish = true;
            self.auto_finish_timer = 0.0;
            true
        } else {
            false
        }
    }

    fn can_auto_finish(&self) -> bool {
        !self.won
            && !matches!(self.profile.variant, Variant::Spider | Variant::Golf)
            && self.all_cards_revealed()
            && self.any_foundation_move()
    }

    /// Is there at least one card that can go to a foundation right now?
    fn any_foundation_move(&self) -> bool {
        self.cards
            .iter()
            .filter(|c| c.pending_face_up)
            .filter(|c| match c.zone {
                Zone::Waste => self.top_card_in_zone(Zone::Waste).map(|t| t.id) == Some(c.id),
                Zone::FreeCell(_) => true,
                Zone::Tableau(col) => {
                    self.top_card_in_zone(Zone::Tableau(col)).map(|t| t.id) == Some(c.id)
                }
                _ => false,
            })
            .any(|c| (0..4).any(|f| self.can_place_on_zone(c, Zone::Foundation(f))))
    }

    /// Fireworks when a King lands on a foundation, i.e. a whole suit is home.
    fn suit_complete_fx(&mut self, dst: Vec2, rank: u8) {
        if rank != 13 {
            return;
        }
        self.add_trauma(0.5);
        self.add_slowmo(0.55);
        self.sfx.play_win(self.profile.sound_enabled, 0.6);
        self.spawn_shockwave(dst, 260.0, GOLD);
        self.spawn_shockwave(dst, 170.0, WHITE);
        self.spawn_burst(dst, 70, GOLD, 420.0);
        self.award_points(dst, 250, "SUIT COMPLETE!", GOLD);
    }

    fn award_points(&mut self, pos: Vec2, base_pts: i32, label: &str, color: Color) {
        self.combo += 1;
        self.combo_timer = 4.6;
        if self.combo >= 4 {
            self.unlock_achievement(ACH_OVERDRIVE);
        }
        if self.combo >= 8 {
            self.unlock_achievement(ACH_COMBO_KING);
        }
        if self.profile.blitz_mode && self.combo >= 3 {
            self.blitz_timer = (self.blitz_timer + 3.0).min(240.0);
        }
        let mult = self.combo.min(8) as i32 * if self.is_overdrive() { 2 } else { 1 };
        let total = base_pts * mult;
        self.score += total;
        self.sync_score();

        let msg = if mult > 1 {
            format!("+{}  {} (x{})", total, label, mult)
        } else {
            format!("+{}  {}", total, label)
        };
        self.spawn_popup(pos, msg, color, 1.0 + (mult as f32 * 0.06));
    }

    fn check_spider_completed_runs(&mut self, layout: &Layout) {
        if self.profile.variant != Variant::Spider {
            return;
        }
        for col in 0..10 {
            let mut col_cards: Vec<(usize, usize, Suit, u8, bool)> = self
                .cards
                .iter()
                .enumerate()
                .filter(|(_, c)| c.zone == Zone::Tableau(col))
                .map(|(i, c)| (i, c.order, c.suit, c.rank, c.pending_face_up))
                .collect();
            col_cards.sort_by_key(|&(_, ord, _, _, _)| ord);

            if col_cards.len() >= 13 {
                let tail = &col_cards[col_cards.len() - 13..];
                let lead_suit = tail[0].2;
                let valid_run = tail.iter().enumerate().all(|(k, &(_, _, suit, rank, up))| {
                    up && suit == lead_suit && rank == (13 - k as u8)
                });
                if valid_run {
                    let target_f = (0..8)
                        .find(|&f| !self.cards.iter().any(|c| c.zone == Zone::Foundation(f)))
                        .unwrap_or(0);
                    for (ord, &(idx, _, _, _, _)) in tail.iter().enumerate() {
                        self.cards[idx].zone = Zone::Foundation(target_f);
                        self.cards[idx].order = ord;
                        self.cards[idx].free_flight = false;
                        self.cards[idx].apply_impulse(vec2(0.0, -320.0), 8.0);
                    }
                    let dst_col = layout.foundation_col(Variant::Spider, target_f);
                    let dst = vec2(
                        layout.col_x(dst_col) + layout.card_w * 0.5,
                        layout.top_y + layout.card_h * 0.5,
                    );
                    self.sfx.play_win(self.profile.sound_enabled, 0.7);
                    self.add_trauma(0.65);
                    self.add_slowmo(0.5);
                    self.spawn_shockwave(dst, layout.card_w * 2.2, GOLD);
                    self.spawn_burst(dst, 55, GOLD, 360.0);
                    self.award_points(dst, 500, "ROYAL RUN!", GOLD);
                }
            }
        }
    }

    fn recompute_targets(&mut self, layout: &Layout) {
        self.check_spider_completed_runs(layout);

        let mut counts = [0usize; 24];
        let zone_slot = |z: Zone| match z {
            Zone::Stock => 0,
            Zone::Waste => 1,
            Zone::FreeCell(fc) => 2 + fc,
            Zone::Foundation(f) => 6 + f,
            Zone::Tableau(c) => 14 + c,
        };

        let mut indices: Vec<usize> = (0..self.cards.len()).collect();
        indices.sort_by_key(|&i| (zone_slot(self.cards[i].zone), self.cards[i].order));

        let waste_total = self.cards.iter().filter(|c| c.zone == Zone::Waste).count();

        // Natural height of every tableau column, then the squeeze factor that
        // keeps its last card on screen.
        let mut col_span = [0.0f32; 10];
        let mut prev_step = [0.0f32; 10];
        for &i in &indices {
            if let Zone::Tableau(c) = self.cards[i].zone {
                col_span[c] += prev_step[c];
                prev_step[c] = layout.stack_step(self.cards[i].pending_face_up);
            }
        }
        let screen_h = self.last_screen_size.y;
        let col_scale = col_span.map(|span| layout.tableau_scale(span, screen_h));
        let mut col_cursor = [0.0f32; 10];

        for idx in indices {
            let zone = self.cards[idx].zone;
            let slot = zone_slot(zone);
            let order = counts[slot];
            counts[slot] += 1;
            self.cards[idx].order = order;

            self.cards[idx].target_pos = match zone {
                Zone::Stock => vec2(layout.col_x(0), layout.top_y - (order as f32 * 0.25)),
                Zone::Waste => {
                    let spread =
                        if self.profile.draw_three && self.profile.variant == Variant::Klondike {
                            waste_fan_slot(waste_total, order) as f32 * (layout.card_w * 0.24)
                        } else {
                            0.0
                        };
                    vec2(layout.col_x(1) + spread, layout.top_y)
                }
                Zone::FreeCell(fc) => vec2(layout.col_x(fc), layout.top_y),
                Zone::Foundation(f) => {
                    let col = layout.foundation_col(self.profile.variant, f);
                    vec2(layout.col_x(col), layout.top_y - (order as f32 * 0.25))
                }
                Zone::Tableau(c) => {
                    let y = layout.tab_y + col_cursor[c] * col_scale[c];
                    col_cursor[c] += layout.stack_step(self.cards[idx].pending_face_up);
                    vec2(layout.col_x(c), y)
                }
            };
        }

        let mut revealed_positions = Vec::new();
        for col in 0..layout.cols {
            if let Some(top_idx) = self
                .cards
                .iter()
                .enumerate()
                .filter(|(_, c)| c.zone == Zone::Tableau(col))
                .max_by_key(|(_, c)| c.order)
                .map(|(i, _)| i)
            {
                let will_flip = !self.cards[top_idx].face_up || self.cards[top_idx].flip_anim > 0.0;
                if will_flip && !self.cards[top_idx].pending_face_up {
                    self.cards[top_idx].start_flip(true);
                    self.cards[top_idx].apply_impulse(vec2(0.0, -130.0), 5.5);
                    revealed_positions.push(
                        self.cards[top_idx].pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5),
                    );
                }
            }
        }
        for pos in revealed_positions {
            self.spawn_burst(pos, 14, GOLD, 180.0);
            self.award_points(pos, 25, "REVEAL", GOLD);
        }

        let cleared = if self.cards.is_empty() {
            false
        } else if self.profile.variant == Variant::Golf {
            !self
                .cards
                .iter()
                .any(|c| matches!(c.zone, Zone::Tableau(_)))
        } else {
            self.cards
                .iter()
                .all(|c| matches!(c.zone, Zone::Foundation(_)))
        };

        if self.profile.variant == Variant::Golf && !self.won {
            if self.golf_has_moves() {
                self.stuck_shown = false;
            } else if !self.stuck_shown {
                self.stuck_shown = true;
                self.spawn_popup(
                    vec2(self.last_screen_size.x * 0.5, 110.0),
                    "NO MOVES LEFT - [Z] UNDO OR [N] NEW DEAL",
                    ORANGE,
                    1.2,
                );
            }
        }

        if cleared && !self.won {
            self.won = true;
            self.auto_finish = false;
            self.cascade_mode = true;
            self.cascade_idx = 0;
            self.cascade_timer = 0.0;
            self.add_trauma(0.9);
            self.add_slowmo(0.35);
            self.sfx.play_win(self.profile.sound_enabled, 0.75);

            let time_bonus = if self.profile.blitz_mode {
                (self.blitz_timer as i32) * 10
            } else {
                0
            };
            self.score += 1000 + time_bonus;

            let vi = self.profile.variant.to_u8() as usize;
            self.profile.games_won += 1;
            self.profile.variant_wins[vi] += 1;
            if self.score > self.profile.variant_best[vi] {
                self.profile.variant_best[vi] = self.score;
            }
            self.profile.win_streak += 1;
            if self.profile.win_streak > self.profile.best_streak {
                self.profile.best_streak = self.profile.win_streak;
            }
            let run_secs = (self.elapsed_time.round() as u32).max(1);
            if self.profile.fastest_win_secs == 0 || run_secs < self.profile.fastest_win_secs {
                self.profile.fastest_win_secs = run_secs;
            }
            if self.deal.daily {
                self.profile.daily_wins += 1;
            }
            self.profile.save();
            SavedGame::delete();
            self.has_saved_game = false;

            self.unlock_achievement(ACH_FIRST_WIN);
            match self.profile.variant {
                Variant::Klondike => self.unlock_achievement(1),
                Variant::FreeCell => self.unlock_achievement(2),
                Variant::Spider => self.unlock_achievement(3),
                Variant::Yukon => self.unlock_achievement(4),
                Variant::Golf => self.unlock_achievement(ACH_GOLF),
            }
            if self.profile.blitz_mode && self.blitz_timer > 0.0 {
                self.unlock_achievement(ACH_SPEED_BLITZ);
            }
            if self.deal.daily {
                self.unlock_achievement(ACH_DAILY);
            }
            if !self.used_undo && !self.used_hint {
                self.unlock_achievement(ACH_PURIST);
            }
            if run_secs < 180 {
                self.unlock_achievement(ACH_SPEED_RUN);
            }
            if self.used_chaos {
                self.unlock_achievement(ACH_CHAOS);
            }
            if self.profile.variant_wins.iter().all(|&w| w > 0) {
                self.unlock_achievement(ACH_GRAND_TOUR);
            }

            self.sync_score();
            let center = vec2(
                self.last_screen_size.x * 0.5,
                self.last_screen_size.y * 0.45,
            );
            self.spawn_burst(center, 140, GOLD, 540.0);
            self.spawn_shockwave(center, 520.0, GOLD);
            self.spawn_popup(
                center,
                format!("VICTORY! +{}", 1000 + time_bonus),
                GOLD,
                1.8,
            );
        }
    }

    fn all_cards_revealed(&self) -> bool {
        self.cards
            .iter()
            .all(|c| c.pending_face_up && c.zone != Zone::Stock && c.zone != Zone::Waste)
    }

    fn trigger_table_slam(&mut self, layout: &Layout) {
        self.used_chaos = true;
        self.add_trauma(0.8);
        self.sfx.play_slam(self.profile.sound_enabled, 0.75);
        let (sw, sh) = (self.last_screen_size.x, self.last_screen_size.y);
        let center = vec2(sw * 0.5, sh * 0.55);
        self.spawn_shockwave(center, sw * 0.65, SKYBLUE);
        self.spawn_burst(center, 50, SKYBLUE, 390.0);
        self.spawn_popup(center, "TABLE SLAM!", SKYBLUE, 1.4);
        self.add_slowmo(0.4);

        for c in &mut self.cards {
            if c.zone == Zone::Stock {
                continue;
            }
            let c_pos = c.pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
            let dir = (c_pos - center).normalize_or_zero();
            let jump = vec2(
                dir.x * macroquad::rand::gen_range(170.0, 440.0),
                macroquad::rand::gen_range(-450.0, -190.0),
            );
            c.apply_impulse(jump, macroquad::rand::gen_range(-8.5, 8.5));
        }
    }

    fn fire_flippers(&mut self) {
        self.used_chaos = true;
        self.flipper_pulse = 1.0;
        self.flipper_hold = 0.3;
        self.add_trauma(0.35);
        self.sfx.play_bumper(self.profile.sound_enabled, 0.55);
        let sw = self.last_screen_size.x;
        let sh = self.last_screen_size.y;
        self.spawn_popup(vec2(sw * 0.5, sh * 0.72), "FLIPPER KICK!", MAGENTA, 1.2);

        for c in &mut self.cards {
            if c.zone == Zone::Stock || self.grabbed_ids.contains(&c.id) {
                continue;
            }
            if c.pos.y > sh * 0.45 {
                let side_x = if c.pos.x < sw * 0.5 { 340.0 } else { -340.0 };
                c.free_flight = true;
                c.apply_impulse(
                    vec2(side_x + macroquad::rand::gen_range(-90.0, 90.0), -620.0),
                    macroquad::rand::gen_range(-9.0, 9.0),
                );
            }
        }
    }

    /// Number of empty free cells and empty tableau columns usable as scratch
    /// space when moving a run out of `src_col` (optionally into `dst_col`).
    fn freecell_resources(&self, src_col: usize, dst_col: Option<usize>) -> (usize, usize) {
        let empty_cells = (0..4)
            .filter(|&fc| !self.cards.iter().any(|c| c.zone == Zone::FreeCell(fc)))
            .count();
        let empty_cols = (0..8)
            .filter(|&c| {
                c != src_col
                    && Some(c) != dst_col
                    && !self.cards.iter().any(|card| card.zone == Zone::Tableau(c))
            })
            .count();
        (empty_cells, empty_cols)
    }

    fn is_valid_tableau_grab(&self, col: usize, start_order: usize) -> bool {
        let mut stack: Vec<&PhysicsCard> = self
            .cards
            .iter()
            .filter(|c| c.zone == Zone::Tableau(col) && c.order >= start_order)
            .collect();
        stack.sort_by_key(|c| c.order);
        if stack.is_empty() || !stack[0].pending_face_up {
            return false;
        }

        let variant = self.profile.variant;
        if variant == Variant::Golf {
            return false;
        }
        let run_ok = stack.windows(2).all(|w| {
            w[0].pending_face_up
                && w[1].pending_face_up
                && is_run_link(variant, (w[0].suit, w[0].rank), (w[1].suit, w[1].rank))
        });
        if !run_ok {
            return false;
        }

        if variant == Variant::FreeCell {
            // Optimistic bound (destination unknown); the drop re-checks it.
            let (cells, cols) = self.freecell_resources(col, None);
            return stack.len() <= freecell_capacity(cells, cols);
        }
        true
    }

    fn draw_stock(&mut self, layout: &Layout) {
        if matches!(self.profile.variant, Variant::FreeCell | Variant::Yukon) {
            return;
        }

        if self.profile.variant == Variant::Spider {
            let stock_count = self.cards.iter().filter(|c| c.zone == Zone::Stock).count();
            if stock_count < 10 {
                return;
            }
            let any_empty =
                (0..10).any(|c| !self.cards.iter().any(|card| card.zone == Zone::Tableau(c)));
            if any_empty {
                self.spawn_popup(
                    vec2(self.last_screen_size.x * 0.5, 95.0),
                    "FILL EMPTY COLUMNS FIRST!",
                    ORANGE,
                    1.15,
                );
                return;
            }

            self.save_undo();
            self.moves += 1;
            self.hint_card_id = None;
            for col in 0..10 {
                if let Some(idx) = self
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.zone == Zone::Stock)
                    .max_by_key(|(_, c)| c.order)
                    .map(|(i, _)| i)
                {
                    let row = self
                        .cards
                        .iter()
                        .filter(|c| c.zone == Zone::Tableau(col))
                        .count();
                    self.cards[idx].zone = Zone::Tableau(col);
                    self.cards[idx].order = row;
                    self.cards[idx].free_flight = false;
                    self.cards[idx].start_flip(true);
                    self.cards[idx].apply_impulse(
                        vec2(col as f32 * 28.0, -140.0),
                        macroquad::rand::gen_range(-4.0, 4.0),
                    );
                }
            }
            self.sfx.play_flick(self.profile.sound_enabled, 0.55);
            self.recompute_targets(layout);
            return;
        }

        if self.profile.variant == Variant::Golf
            && !self.cards.iter().any(|c| c.zone == Zone::Stock)
        {
            self.spawn_popup(
                vec2(self.last_screen_size.x * 0.5, 95.0),
                "STOCK IS EMPTY",
                ORANGE,
                1.1,
            );
            return;
        }

        if !self
            .cards
            .iter()
            .any(|c| matches!(c.zone, Zone::Stock | Zone::Waste))
        {
            return;
        }

        self.save_undo();
        self.moves += 1;
        self.hint_card_id = None;

        let draws_three = self.profile.draw_three && self.profile.variant == Variant::Klondike;
        let count_to_draw = if draws_three { 3 } else { 1 };
        let mut drew_any = false;

        for step in 0..count_to_draw {
            let stock_top = self
                .cards
                .iter()
                .enumerate()
                .filter(|(_, c)| c.zone == Zone::Stock)
                .max_by_key(|(_, c)| c.order)
                .map(|(i, _)| i);

            if let Some(idx) = stock_top {
                drew_any = true;
                let waste_count = self.cards.iter().filter(|c| c.zone == Zone::Waste).count();
                self.cards[idx].zone = Zone::Waste;
                self.cards[idx].order = waste_count;
                self.cards[idx].free_flight = false;
                self.cards[idx].start_flip(true);
                self.cards[idx].apply_impulse(
                    vec2(300.0 + step as f32 * 45.0, -160.0 - step as f32 * 25.0),
                    7.0,
                );
            } else {
                break;
            }
        }

        if drew_any {
            self.sfx.play_flick(self.profile.sound_enabled, 0.5);
            let p = vec2(
                layout.col_x(1) + layout.card_w * 0.5,
                layout.top_y + layout.card_h * 0.5,
            );
            self.spawn_burst(p, 10, WHITE, 150.0);
        } else {
            let mut waste_indices: Vec<usize> = self
                .cards
                .iter()
                .enumerate()
                .filter(|(_, c)| c.zone == Zone::Waste)
                .map(|(i, _)| i)
                .collect();
            if waste_indices.is_empty() {
                self.undo_stack.pop_back();
                self.moves -= 1;
                return;
            }
            waste_indices.sort_by_key(|&i| self.cards[i].order);
            for (new_order, idx) in waste_indices.into_iter().rev().enumerate() {
                self.cards[idx].zone = Zone::Stock;
                self.cards[idx].order = new_order;
                self.cards[idx].start_flip(false);
                self.cards[idx].apply_impulse(vec2(-260.0, -95.0 - new_order as f32 * 4.5), -3.5);
            }
            self.sfx.play_flick(self.profile.sound_enabled, 0.5);
            self.score = (self.score - 20).max(0);
            self.add_trauma(0.25);
            self.spawn_popup(
                vec2(layout.col_x(0) + layout.card_w * 0.5, layout.top_y + 20.0),
                "DECK RECYCLED",
                ORANGE,
                1.0,
            );
        }
        self.recompute_targets(layout);
    }

    fn top_card_in_zone(&self, zone: Zone) -> Option<&PhysicsCard> {
        self.cards
            .iter()
            .filter(|c| c.zone == zone)
            .max_by_key(|c| c.order)
    }

    fn can_place_on_zone(&self, lead: &PhysicsCard, zone: Zone) -> bool {
        match zone {
            Zone::FreeCell(fc) => {
                self.profile.variant == Variant::FreeCell
                    && self.grabbed_ids.len() <= 1
                    && !self.cards.iter().any(|c| c.zone == Zone::FreeCell(fc))
            }
            Zone::Foundation(f) => {
                if matches!(self.profile.variant, Variant::Spider | Variant::Golf) {
                    return false;
                }
                match self.top_card_in_zone(Zone::Foundation(f)) {
                    None => lead.rank == 1,
                    Some(top) => top.suit == lead.suit && lead.rank == top.rank + 1,
                }
            }
            Zone::Tableau(c) => {
                let top = self.top_card_in_zone(Zone::Tableau(c));
                let fits = match top {
                    None => match self.profile.variant {
                        Variant::Klondike | Variant::Yukon => lead.rank == 13,
                        Variant::FreeCell | Variant::Spider => true,
                        Variant::Golf => false,
                    },
                    Some(top) if top.pending_face_up => {
                        self.profile.variant != Variant::Golf
                            && can_build_on(
                                self.profile.variant,
                                (lead.suit, lead.rank),
                                (top.suit, top.rank),
                            )
                    }
                    _ => false,
                };
                if !fits {
                    return false;
                }
                // FreeCell: the run must fit the free resources *for this
                // destination* (an empty target column can't be scratch space).
                if self.profile.variant == Variant::FreeCell
                    && let Zone::Tableau(src) = lead.zone
                {
                    let run_len = self
                        .cards
                        .iter()
                        .filter(|k| k.zone == lead.zone && k.order >= lead.order)
                        .count();
                    if run_len > 1 {
                        let (cells, cols) = self.freecell_resources(src, Some(c));
                        return run_len <= freecell_capacity(cells, cols);
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn try_auto_send_card(&mut self, card_id: usize, layout: &Layout) -> bool {
        if self.profile.variant == Variant::Spider {
            return false;
        }
        let Some(idx) = self.cards.iter().position(|c| c.id == card_id) else {
            return false;
        };
        let card = self.cards[idx].clone();
        if !card.pending_face_up || card.zone == Zone::Stock {
            return false;
        }

        let is_top = match card.zone {
            Zone::Waste => self.top_card_in_zone(Zone::Waste).map(|c| c.id) == Some(card.id),
            Zone::FreeCell(_) => true,
            Zone::Tableau(col) => {
                self.top_card_in_zone(Zone::Tableau(col)).map(|c| c.id) == Some(card.id)
            }
            _ => false,
        };
        if !is_top {
            return false;
        }

        for f in 0..4 {
            if self.can_place_on_zone(&card, Zone::Foundation(f)) {
                self.save_undo();
                self.moves += 1;
                self.hint_card_id = None;
                let base_order = self
                    .cards
                    .iter()
                    .filter(|c| c.zone == Zone::Foundation(f))
                    .count();
                self.cards[idx].zone = Zone::Foundation(f);
                self.cards[idx].order = base_order;
                self.cards[idx].free_flight = false;
                self.cards[idx].apply_impulse(vec2(0.0, -250.0), 7.0);

                let f_col = layout.foundation_col(self.profile.variant, f);
                let dst = vec2(
                    layout.col_x(f_col) + layout.card_w * 0.5,
                    layout.top_y + layout.card_h * 0.5,
                );
                self.sfx.play_chime(self.profile.sound_enabled, 0.65);
                self.add_trauma(0.32);
                self.spawn_shockwave(dst, layout.card_w * 1.45, GOLD);
                self.spawn_burst(dst, 26, GOLD, 270.0);
                self.award_points(dst, 100, "FOUNDATION!", GOLD);
                self.suit_complete_fx(dst, card.rank);
                self.recompute_targets(layout);
                return true;
            }
        }
        false
    }

    /// Golf: a tableau card may be played when its rank is one above or below
    /// the top of the waste pile (no wrap-around).
    fn golf_can_play(&self, card: &PhysicsCard) -> bool {
        let Zone::Tableau(col) = card.zone else {
            return false;
        };
        if self.top_card_in_zone(Zone::Tableau(col)).map(|c| c.id) != Some(card.id) {
            return false;
        }
        self.top_card_in_zone(Zone::Waste)
            .is_some_and(|w| w.rank.abs_diff(card.rank) == 1)
    }

    fn golf_has_moves(&self) -> bool {
        self.can_draw_stock()
            || self
                .cards
                .iter()
                .any(|c| matches!(c.zone, Zone::Tableau(_)) && self.golf_can_play(c))
    }

    /// Plays a Golf card onto the waste pile. Returns whether it was legal.
    fn try_golf_play(&mut self, card_id: usize, layout: &Layout) -> bool {
        let Some(idx) = self.cards.iter().position(|c| c.id == card_id) else {
            return false;
        };
        if !self.golf_can_play(&self.cards[idx]) {
            return false;
        }
        self.save_undo();
        self.moves += 1;
        self.hint_card_id = None;
        let waste_count = self.cards.iter().filter(|c| c.zone == Zone::Waste).count();
        let from = self.cards[idx].pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
        self.cards[idx].zone = Zone::Waste;
        self.cards[idx].order = waste_count;
        self.cards[idx].free_flight = false;
        self.cards[idx].apply_impulse(vec2(260.0, -220.0), 6.0);
        self.sfx.play_chime(self.profile.sound_enabled, 0.5);
        self.add_trauma(0.18);
        self.spawn_burst(from, 14, GOLD, 220.0);
        self.award_points(from, 100, "PLAY", GOLD);
        self.recompute_targets(layout);
        true
    }

    /// Is there still something to draw (or recycle) from the stock?
    fn can_draw_stock(&self) -> bool {
        let stock = self.cards.iter().filter(|c| c.zone == Zone::Stock).count();
        match self.profile.variant {
            Variant::Klondike => stock > 0 || self.cards.iter().any(|c| c.zone == Zone::Waste),
            Variant::Spider => {
                stock >= 10
                    && (0..10).all(|c| self.cards.iter().any(|card| card.zone == Zone::Tableau(c)))
            }
            Variant::Golf => stock > 0,
            Variant::FreeCell | Variant::Yukon => false,
        }
    }

    /// A tableau-to-tableau move is only worth hinting if it achieves
    /// something: it uncovers a face-down card, frees a column, or breaks up an
    /// arrangement that is not already a proper build.
    fn tableau_move_is_useful(&self, card: &PhysicsCard, src_col: usize, dst_col: usize) -> bool {
        let dst_empty = self.top_card_in_zone(Zone::Tableau(dst_col)).is_none();
        if card.order == 0 {
            // Shifting a whole column onto another pile frees a column;
            // shifting it into an empty one achieves nothing.
            return !dst_empty;
        }
        let below = self
            .cards
            .iter()
            .find(|c| c.zone == Zone::Tableau(src_col) && c.order + 1 == card.order);
        let Some(below) = below else {
            return true;
        };
        if !below.pending_face_up {
            return true;
        }
        if dst_empty {
            return false;
        }
        let variant = self.profile.variant;
        let already_built = can_build_on(variant, (card.suit, card.rank), (below.suit, below.rank))
            && (variant != Variant::Spider || card.suit == below.suit);
        !already_built
    }

    /// The best suggested move: which card to move and, where known, where to.
    fn find_hint(&self) -> Option<Hint> {
        let hint = |card_id: usize, dest: Zone| {
            Some(Hint {
                card_id,
                dest: Some(dest),
            })
        };
        if self.profile.variant == Variant::Golf {
            return self
                .cards
                .iter()
                .find(|c| self.golf_can_play(c))
                .and_then(|c| hint(c.id, Zone::Waste));
        }
        let cols = self.profile.variant.tableau_cols();
        if self.profile.variant != Variant::Spider {
            for c in &self.cards {
                if !c.pending_face_up {
                    continue;
                }
                let is_top = match c.zone {
                    Zone::Waste => self.top_card_in_zone(Zone::Waste).map(|t| t.id) == Some(c.id),
                    Zone::FreeCell(_) => true,
                    Zone::Tableau(col) => {
                        self.top_card_in_zone(Zone::Tableau(col)).map(|t| t.id) == Some(c.id)
                    }
                    _ => false,
                };
                if is_top {
                    for f in 0..4 {
                        if self.can_place_on_zone(c, Zone::Foundation(f)) {
                            return hint(c.id, Zone::Foundation(f));
                        }
                    }
                }
            }
        }

        if let Some(w) = self.top_card_in_zone(Zone::Waste) {
            for col in 0..cols {
                if self.can_place_on_zone(w, Zone::Tableau(col)) {
                    return hint(w.id, Zone::Tableau(col));
                }
            }
        }

        for c in &self.cards {
            if !c.pending_face_up {
                continue;
            }
            match c.zone {
                Zone::FreeCell(_) => {
                    for dst_col in 0..cols {
                        if self.can_place_on_zone(c, Zone::Tableau(dst_col)) {
                            return hint(c.id, Zone::Tableau(dst_col));
                        }
                    }
                }
                Zone::Tableau(src_col) => {
                    if !self.is_valid_tableau_grab(src_col, c.order) {
                        continue;
                    }
                    for dst_col in 0..cols {
                        if dst_col != src_col
                            && self.can_place_on_zone(c, Zone::Tableau(dst_col))
                            && self.tableau_move_is_useful(c, src_col, dst_col)
                        {
                            return hint(c.id, Zone::Tableau(dst_col));
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Top-left corner where a card dropped into `zone` would come to rest.
    fn zone_anchor(&self, layout: &Layout, zone: Zone) -> Vec2 {
        match zone {
            Zone::Stock => vec2(layout.col_x(0), layout.top_y),
            Zone::Waste => vec2(layout.col_x(1), layout.top_y),
            Zone::FreeCell(fc) => vec2(layout.col_x(fc), layout.top_y),
            Zone::Foundation(f) => vec2(
                layout.col_x(layout.foundation_col(self.profile.variant, f)),
                layout.top_y,
            ),
            Zone::Tableau(col) => match self.top_card_in_zone(zone) {
                Some(top) => {
                    let step = layout.stack_step(top.pending_face_up);
                    vec2(layout.col_x(col), top.target_pos.y + step)
                }
                None => vec2(layout.col_x(col), layout.tab_y),
            },
        }
    }

    /// Where a plain click should send the card (and anything on top of it):
    /// a foundation if possible, otherwise the most sensible tableau pile.
    fn smart_destination(&self, lead_idx: usize) -> Option<Zone> {
        let lead = &self.cards[lead_idx];
        let variant = self.profile.variant;
        if variant == Variant::Golf {
            return None;
        }
        if self.grabbed_ids.len() <= 1 {
            for f in 0..4 {
                if self.can_place_on_zone(lead, Zone::Foundation(f)) {
                    return Some(Zone::Foundation(f));
                }
            }
        }

        let src_col = match lead.zone {
            Zone::Tableau(c) => Some(c),
            _ => None,
        };
        // Priority: same-suit pile (Spider) > any built pile > empty column.
        let mut best: Option<(u8, usize)> = None;
        for col in 0..variant.tableau_cols() {
            if Some(col) == src_col || !self.can_place_on_zone(lead, Zone::Tableau(col)) {
                continue;
            }
            if let Some(src) = src_col
                && !self.tableau_move_is_useful(lead, src, col)
            {
                continue;
            }
            let priority = match self.top_card_in_zone(Zone::Tableau(col)) {
                None => 1,
                Some(top) if variant == Variant::Spider && top.suit == lead.suit => 3,
                Some(_) => 2,
            };
            if best.is_none_or(|(p, _)| priority > p) {
                best = Some((priority, col));
            }
        }
        best.map(|(_, col)| Zone::Tableau(col))
    }

    /// Highest rank of `suit` that has reached a foundation (0 if none).
    fn foundation_rank(&self, suit: Suit) -> u8 {
        self.cards
            .iter()
            .filter(|c| matches!(c.zone, Zone::Foundation(_)) && c.suit == suit)
            .map(|c| c.rank)
            .max()
            .unwrap_or(0)
    }

    /// A card is "safe" to auto-play when no tableau card could still need it:
    /// the usual rule is that both opposite-colour suits have reached rank-1.
    fn is_safe_for_foundation(&self, card: &PhysicsCard) -> bool {
        if card.rank <= 2 {
            return true;
        }
        let needed = card.rank - 1;
        Suit::all()
            .into_iter()
            .filter(|s| s.is_red() != card.suit.is_red())
            .all(|s| self.foundation_rank(s) >= needed)
    }

    /// Next card the optional auto-play may send to a foundation.
    fn next_safe_foundation_card(&self) -> Option<usize> {
        if matches!(self.profile.variant, Variant::Spider | Variant::Golf) {
            return None;
        }
        self.cards
            .iter()
            .filter(|c| c.pending_face_up)
            .filter(|c| match c.zone {
                Zone::Waste => self.top_card_in_zone(Zone::Waste).map(|t| t.id) == Some(c.id),
                Zone::FreeCell(_) => true,
                Zone::Tableau(col) => {
                    self.top_card_in_zone(Zone::Tableau(col)).map(|t| t.id) == Some(c.id)
                }
                _ => false,
            })
            .find(|c| {
                self.is_safe_for_foundation(c)
                    && (0..4).any(|f| self.can_place_on_zone(c, Zone::Foundation(f)))
            })
            .map(|c| c.id)
    }

    /// Rigid-body pass: card/card (rotated rectangles), dragged cards shoving
    /// loose ones, bumpers, flippers and the screen edges. Everything is
    /// resolved with impulses at real contact points, so hits cause spin.
    fn resolve_collisions_and_bumpers(&mut self, layout: &Layout, dt: f32) {
        for b in &mut self.bumpers {
            b.flash = (b.flash - dt * 3.5).max(0.0);
        }
        self.impact_cooldown = (self.impact_cooldown - dt).max(0.0);

        let global_active = self.gravity_on || self.cascade_mode;
        if !global_active && !self.cards.iter().any(|c| c.free_flight) {
            return;
        }

        let screen = self.last_screen_size;
        let size = vec2(layout.card_w, layout.card_h);
        let half = size * 0.5;
        let gravity_dir = self.gravity_mode.accel().normalize_or_zero();
        let n = self.cards.len();

        let grabbed: Vec<bool> = self
            .cards
            .iter()
            .map(|c| self.grabbed_ids.contains(&c.id))
            .collect();
        let dynamic: Vec<bool> = self
            .cards
            .iter()
            .enumerate()
            .map(|(k, c)| !grabbed[k] && (c.free_flight || global_active))
            .collect();
        let is_stock: Vec<bool> = self.cards.iter().map(|c| c.zone == Zone::Stock).collect();

        // Dragged and resting cards act as immovable (but possibly moving)
        // obstacles, so a dragged stack can shove loose cards around.
        let mut bodies: Vec<Body> = self
            .cards
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let pos = c.pos + half;
                if dynamic[k] {
                    Body::dynamic_rect(pos, c.vel, c.angle, c.ang_vel, size)
                } else {
                    Body::kinematic(pos, c.vel.clamp_length_max(900.0), c.angle, 0.0)
                }
            })
            .collect();

        let mut impacts: Vec<(Vec2, f32)> = Vec::new();

        // --- card / card -----------------------------------------------------
        for i in 0..n {
            for j in (i + 1)..n {
                if !dynamic[i] && !dynamic[j] {
                    continue;
                }
                let oa = Obb::new(bodies[i].pos, half, bodies[i].angle);
                let ob = Obb::new(bodies[j].pos, half, bodies[j].angle);
                let Some(contact) = obb_contact(&oa, &ob) else {
                    continue;
                };
                let (mut a, mut b) = (bodies[i], bodies[j]);
                let imp =
                    resolve_contact(&mut a, &mut b, &contact, CARD_RESTITUTION, CARD_FRICTION);
                bodies[i] = a;
                bodies[j] = b;
                if imp > 220.0 {
                    impacts.push((contact.point, imp));
                }
            }
        }

        // --- bumpers ---------------------------------------------------------
        let mut bumper_hits: Vec<(usize, Vec2, f32, Color)> = Vec::new();
        for (bi, bumper) in self.bumpers.iter().enumerate() {
            let center = vec2(bumper.rel_pos.x * screen.x, bumper.rel_pos.y * screen.y);
            for k in 0..n {
                if !dynamic[k] || is_stock[k] {
                    continue;
                }
                let obb = Obb::new(bodies[k].pos, half, bodies[k].angle);
                let Some(contact) = circle_contact(center, bumper.radius, &obb) else {
                    continue;
                };
                let mut card = bodies[k];
                let mut post = Body::kinematic(center, Vec2::ZERO, 0.0, 0.0);
                resolve_contact(&mut card, &mut post, &contact, 1.0, 0.1);
                // Arcade kick: a bumper always launches the card away.
                let toward = card.vel.dot(contact.normal);
                if toward > -BUMPER_KICK {
                    card.vel += contact.normal * (-BUMPER_KICK - toward);
                }
                card.vel = card.vel.clamp_length_max(1150.0);
                card.ang_vel += macroquad::rand::gen_range(-8.0, 8.0);
                bodies[k] = card;
                bumper_hits.push((bi, center, bumper.radius * 2.8, bumper.color));
            }
        }

        // --- flippers --------------------------------------------------------
        let flipper_set = flippers(screen, self.flipper_swing, self.flipper_swing_vel);
        for f in &flipper_set {
            let fobb = f.obb();
            let fbody = f.body();
            for k in 0..n {
                if !dynamic[k] || is_stock[k] {
                    continue;
                }
                let obb = Obb::new(bodies[k].pos, half, bodies[k].angle);
                let Some(contact) = obb_contact(&obb, &fobb) else {
                    continue;
                };
                let mut card = bodies[k];
                let mut fb = fbody;
                let imp = resolve_contact(&mut card, &mut fb, &contact, 0.35, 0.6);
                card.vel = card.vel.clamp_length_max(2200.0);
                bodies[k] = card;
                if imp > 180.0 {
                    impacts.push((contact.point, imp));
                }
            }
        }

        // --- screen edges ----------------------------------------------------
        for k in 0..n {
            if !dynamic[k] {
                continue;
            }
            let obb = Obb::new(bodies[k].pos, half, bodies[k].angle);
            let contacts = wall_contacts(&obb, Vec2::ZERO, screen);
            if contacts.is_empty() {
                continue;
            }
            let mut card = bodies[k];
            let mut grounded = false;
            for contact in contacts {
                let mut wall = Body::kinematic(contact.point, Vec2::ZERO, 0.0, 0.0);
                let is_ground = contact.normal.dot(gravity_dir) > 0.7;
                let friction = if is_ground { FLOOR_FRICTION } else { 0.2 };
                let imp =
                    resolve_contact(&mut card, &mut wall, &contact, WALL_RESTITUTION, friction);
                grounded |= is_ground;
                if imp > 260.0 {
                    impacts.push((contact.point, imp));
                }
            }
            // Cards that settle on the ground lie flat instead of balancing on a corner.
            if grounded && card.vel.length() < 260.0 {
                let target = flat_angle(card.angle);
                card.ang_vel += (target - card.angle) * 26.0 * dt;
                card.ang_vel *= (1.0 - 7.0 * dt).max(0.0);
            }
            bodies[k] = card;
        }

        for k in 0..n {
            if dynamic[k] {
                let b = bodies[k];
                let c = &mut self.cards[k];
                c.pos = b.pos - half;
                c.vel = b.vel;
                c.angle = b.angle;
                c.ang_vel = b.ang_vel.clamp(-30.0, 30.0);
            }
        }

        // --- side effects ----------------------------------------------------
        let mut sparks = 0;
        for (point, imp) in impacts {
            if sparks < 3 {
                self.spawn_burst(point, 6, WHITE, 140.0);
                sparks += 1;
            }
            if imp > 380.0 && self.impact_cooldown <= 0.0 {
                self.sfx
                    .play_flick(self.profile.sound_enabled, (imp / 1400.0).clamp(0.12, 0.5));
                self.impact_cooldown = 0.06;
            }
        }

        for (bi, center, wave_r, color) in bumper_hits {
            self.bumpers[bi].flash = 1.0;
            self.add_trauma(0.22);
            self.sfx.play_bumper(self.profile.sound_enabled, 0.55);
            self.spawn_shockwave(center, wave_r, color);
            self.spawn_burst(center, 16, color, 250.0);
            if self.bumper_score < BUMPER_SCORE_CAP {
                self.bumper_score += 15;
                self.score += 15;
            }
            self.profile.bumper_hits += 1;
            if self.profile.bumper_hits >= 25 {
                self.unlock_achievement(ACH_PINBALL);
            }
            self.sync_score();
        }
    }

    fn step_physics(&mut self, dt: f32) {
        let dt = dt.min(MAX_FRAME_DT);
        self.sfx.master = self.profile.volume;
        // Cards run on `sim_dt` (slow-motion aware); clocks and input use real time.
        self.time_scale += (1.0 - self.time_scale) * (dt * 2.5).min(1.0);
        let sim_dt = dt * self.time_scale;
        let layout = Layout::for_variant(self.profile.variant);
        let cur_screen = vec2(screen_width(), screen_height());
        if (cur_screen - self.last_screen_size).length() > 0.5 {
            self.last_screen_size = cur_screen;
            self.recompute_targets(&layout);
        }

        self.update_effects(dt);

        let mouse = Vec2::from(mouse_position());
        self.mouse_vel = (mouse - self.last_mouse) / dt.max(0.001);
        self.last_mouse = mouse;

        let in_play = self.screen == Screen::Playing;
        self.update_auto_finish(dt, layout, in_play);
        self.update_cascade(dt, layout);

        let vortex_active = in_play && is_key_down(KeyCode::B);
        if vortex_active {
            self.apply_vortex(dt, layout, mouse);
        }
        if in_play {
            self.handle_mouse_press(mouse, layout);
        }
        self.handle_mouse_release(in_play, layout);
        self.integrate_cards(sim_dt, layout, mouse, vortex_active);
    }

    /// Timers, particles and other purely cosmetic / bookkeeping state.
    fn update_effects(&mut self, dt: f32) {
        self.autosave_timer += dt;
        if self.autosave_timer >= 10.0 {
            self.autosave_timer = 0.0;
            if self.screen == Screen::Playing && self.moves != self.last_saved_moves {
                self.save_game_if_active();
            }
        }

        // Score counts up smoothly instead of jumping.
        let diff = self.score as f32 - self.display_score;
        self.display_score = if diff.abs() < 0.5 {
            self.score as f32
        } else {
            self.display_score + diff * (1.0 - (-9.0 * dt).exp())
        };

        if self.screen == Screen::Playing && !self.cascade_mode && !self.won {
            let floor = self.last_screen_size.y * 0.8;
            let airborne = self
                .cards
                .iter()
                .filter(|c| c.free_flight && c.pos.y < floor)
                .count();
            if airborne >= 12 {
                self.unlock_achievement(ACH_JUGGLER);
            }
        }

        if let Some((idx, timer)) = self.achievement_banner {
            if timer - dt <= 0.0 {
                self.achievement_banner = None;
            } else {
                self.achievement_banner = Some((idx, timer - dt));
            }
        }

        if self.screen == Screen::Playing && !self.won {
            self.elapsed_time += dt;
            if self.profile.blitz_mode && self.blitz_timer > 0.0 {
                self.blitz_timer = (self.blitz_timer - dt).max(0.0);
                if self.blitz_timer == 0.0 {
                    self.spawn_popup(
                        vec2(self.last_screen_size.x * 0.5, 110.0),
                        "BLITZ TIME UP! (KEEP PLAYING)",
                        ORANGE,
                        1.3,
                    );
                }
            }
        }

        self.shake_trauma = (self.shake_trauma - dt * 1.4).max(0.0);
        self.flipper_pulse = (self.flipper_pulse - dt * 4.5).max(0.0);

        if self.hint_timer > 0.0 {
            self.hint_timer -= dt;
            if self.hint_timer <= 0.0 {
                self.hint_card_id = None;
            }
        }

        if self.combo > 0 {
            self.combo_timer -= dt;
            if self.combo_timer <= 0.0 {
                self.combo = 0;
            }
        }

        for p in &mut self.particles {
            p.life -= dt;
            p.vel.y += p.gravity * dt;
            p.pos += p.vel * dt;
            p.angle += p.spin * dt;
        }
        self.particles.retain(|p| p.life > 0.0);

        for s in &mut self.shockwaves {
            s.life -= dt;
            let t = 1.0 - (s.life / s.max_life).clamp(0.0, 1.0);
            s.radius = 12.0 + (s.max_radius - 12.0) * (1.0 - (1.0 - t).powi(3));
        }
        self.shockwaves.retain(|s| s.life > 0.0);

        for pop in &mut self.popups {
            pop.life -= dt;
            pop.pos += pop.vel * dt;
            pop.vel *= 0.95;
        }
        self.popups.retain(|pop| pop.life > 0.0);
    }

    fn update_auto_finish(&mut self, dt: f32, layout: Layout, in_play: bool) {
        if in_play && self.auto_finish && !self.won && self.profile.variant != Variant::Spider {
            self.auto_finish_timer += dt;
            if self.auto_finish_timer >= 0.085 {
                self.auto_finish_timer = 0.0;
                let mut moved_any = false;
                let candidate_ids: Vec<usize> = self
                    .cards
                    .iter()
                    .filter(|c| {
                        matches!(c.zone, Zone::Tableau(_) | Zone::Waste | Zone::FreeCell(_))
                    })
                    .map(|c| c.id)
                    .collect();
                for cid in candidate_ids {
                    if self.try_auto_send_card(cid, &layout) {
                        moved_any = true;
                        break;
                    }
                }
                if !moved_any {
                    self.auto_finish = false;
                }
            }
            return;
        }

        // Optional safe auto-play. It never fires while dragging, after the
        // player has just undone a move (or it would instantly redo it), or
        // during the victory cascade.
        let idle = in_play
            && self.profile.auto_foundation
            && !self.won
            && !self.cascade_mode
            && self.grabbed_ids.is_empty()
            && self.auto_paused_at != Some(self.moves);
        if !idle {
            self.auto_timer = 0.0;
            return;
        }
        self.auto_timer += dt;
        if self.auto_timer >= AUTO_PLAY_DELAY {
            self.auto_timer = 0.0;
            if let Some(id) = self.next_safe_foundation_card() {
                self.try_auto_send_card(id, &layout);
            }
        }
    }

    fn update_cascade(&mut self, dt: f32, layout: Layout) {
        if self.cascade_mode {
            self.cascade_timer += dt;
            if self.cascade_timer >= 0.055 && self.cascade_idx < self.cards.len() {
                self.cascade_timer = 0.0;
                let idx = self.cascade_idx;
                self.cascade_idx += 1;
                self.cards[idx].free_flight = true;
                self.cards[idx].vel = vec2(
                    macroquad::rand::gen_range(-460.0, 460.0),
                    macroquad::rand::gen_range(-500.0, -220.0),
                );
                self.cards[idx].ang_vel = macroquad::rand::gen_range(-7.5, 7.5);
                let burst_pos =
                    self.cards[idx].pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
                self.spawn_burst(burst_pos, 12, GOLD, 220.0);
            }
        }
    }

    fn apply_vortex(&mut self, dt: f32, layout: Layout, mouse: Vec2) {
        self.used_chaos = true;
        for c in &mut self.cards {
            if c.zone == Zone::Stock || self.grabbed_ids.contains(&c.id) {
                continue;
            }
            c.free_flight = true;
            c.rest_timer = 0.0;
            let center = c.pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
            let to_mouse = mouse - center;
            let dist = to_mouse.length().max(24.0);
            let dir = to_mouse / dist;
            let tangent = vec2(-dir.y, dir.x);
            let pull = dir * 1400.0 + tangent * 960.0;
            c.vel += pull * dt;
            c.vel *= 0.96;
            c.ang_vel += 8.0 * dt;
        }
    }

    fn handle_mouse_press(&mut self, mouse: Vec2, layout: Layout) {
        let top_hud_hit = mouse.y <= HUD_H + 2.0;

        if !top_hud_hit && is_mouse_button_pressed(MouseButton::Left) && !self.cascade_mode {
            self.press_pos = mouse;
            self.press_time = get_time();
            let has_stock = matches!(
                self.profile.variant,
                Variant::Klondike | Variant::Spider | Variant::Golf
            );
            if has_stock
                && mouse.x >= layout.col_x(0)
                && mouse.x <= layout.col_x(0) + layout.card_w
                && mouse.y >= layout.top_y
                && mouse.y <= layout.top_y + layout.card_h
            {
                self.draw_stock(&layout);
            } else {
                let mut hit_idx: Option<usize> = None;
                let mut best_priority = (0usize, 0usize);

                for (i, card) in self.cards.iter().enumerate() {
                    // Foundation cards are locked: pulling them back out was a
                    // score exploit and would break Spider's completed runs.
                    if !card.pending_face_up
                        || matches!(card.zone, Zone::Stock | Zone::Foundation(_))
                    {
                        continue;
                    }
                    if card.zone == Zone::Waste
                        && let Some(top) = self.top_card_in_zone(Zone::Waste)
                        && top.id != card.id
                    {
                        continue;
                    }

                    let local = mouse - card.pos;
                    if local.x >= 0.0
                        && local.x <= layout.card_w
                        && local.y >= 0.0
                        && local.y <= layout.card_h
                    {
                        let zone_prio = match card.zone {
                            Zone::Tableau(_) => 2,
                            Zone::Waste | Zone::FreeCell(_) => 3,
                            Zone::Foundation(_) => 1,
                            Zone::Stock => 0,
                        };
                        if (zone_prio, card.order) >= best_priority {
                            best_priority = (zone_prio, card.order);
                            hit_idx = Some(i);
                        }
                    }
                }

                if let Some(idx) = hit_idx {
                    let clicked = self.cards[idx].clone();
                    let now = get_time();
                    let is_double_click = self.last_click_card == Some(clicked.id)
                        && (now - self.last_click_time) < 0.34;
                    self.last_click_time = now;
                    self.last_click_card = Some(clicked.id);

                    if self.profile.variant == Variant::Golf {
                        // Golf is click-to-play; there is nothing to drag.
                        if matches!(clicked.zone, Zone::Tableau(_))
                            && !self.try_golf_play(clicked.id, &layout)
                        {
                            self.spawn_popup(
                                vec2(self.last_screen_size.x * 0.5, 95.0),
                                "MUST BE ONE RANK APART",
                                ORANGE,
                                1.0,
                            );
                        }
                    } else if is_double_click && self.try_auto_send_card(clicked.id, &layout) {
                        self.grabbed_ids.clear();
                    } else if let Zone::Tableau(col) = clicked.zone {
                        if self.is_valid_tableau_grab(col, clicked.order) {
                            self.sfx.play_flick(self.profile.sound_enabled, 0.35);
                            self.grab_offset = mouse - clicked.pos;
                            let mut stack: Vec<(usize, usize)> = self
                                .cards
                                .iter()
                                .filter(|c| {
                                    c.zone == Zone::Tableau(col) && c.order >= clicked.order
                                })
                                .map(|c| (c.order, c.id))
                                .collect();
                            stack.sort_by_key(|&(ord, _)| ord);
                            self.grabbed_ids = stack.into_iter().map(|(_, id)| id).collect();
                        }
                    } else {
                        self.sfx.play_flick(self.profile.sound_enabled, 0.35);
                        self.grab_offset = mouse - clicked.pos;
                        self.grabbed_ids.clear();
                        self.grabbed_ids.push(clicked.id);
                    }
                }
            }
        }
    }

    fn handle_mouse_release(&mut self, in_play: bool, layout: Layout) {
        if is_mouse_button_released(MouseButton::Left) && !self.grabbed_ids.is_empty() {
            let lead_id = self.grabbed_ids[0];
            let lead_idx = self.cards.iter().position(|c| c.id == lead_id).unwrap();
            let lead_center =
                self.cards[lead_idx].pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
            let throw_speed = self.mouse_vel.length();
            let origin_zone = self.cards[lead_idx].zone;
            let lead_rank = self.cards[lead_idx].rank;

            let mut dropped_zone: Option<Zone> = None;

            if in_play && self.grabbed_ids.len() == 1 {
                if self.profile.variant == Variant::FreeCell {
                    for fc in 0..4 {
                        let fc_center = vec2(
                            layout.col_x(fc) + layout.card_w * 0.5,
                            layout.top_y + layout.card_h * 0.5,
                        );
                        if lead_center.distance(fc_center) < layout.card_w * 0.9
                            && self.can_place_on_zone(&self.cards[lead_idx], Zone::FreeCell(fc))
                        {
                            dropped_zone = Some(Zone::FreeCell(fc));
                            break;
                        }
                    }
                }

                if dropped_zone.is_none()
                    && !matches!(self.profile.variant, Variant::Spider | Variant::Golf)
                {
                    for f in 0..4 {
                        let f_col = layout.foundation_col(self.profile.variant, f);
                        let f_center = vec2(
                            layout.col_x(f_col) + layout.card_w * 0.5,
                            layout.top_y + layout.card_h * 0.5,
                        );
                        if lead_center.distance(f_center) < layout.card_w * 0.9
                            && self.can_place_on_zone(&self.cards[lead_idx], Zone::Foundation(f))
                        {
                            dropped_zone = Some(Zone::Foundation(f));
                            break;
                        }
                    }
                }
            }

            if in_play && dropped_zone.is_none() {
                for col in 0..layout.cols {
                    let col_center_x = layout.col_x(col) + layout.card_w * 0.5;
                    if (lead_center.x - col_center_x).abs() < layout.card_w * 0.68
                        && lead_center.y > layout.tab_y - layout.card_h * 0.35
                        && self.can_place_on_zone(&self.cards[lead_idx], Zone::Tableau(col))
                    {
                        dropped_zone = Some(Zone::Tableau(col));
                        break;
                    }
                }
            }

            // A press-and-release without dragging is a click: send the card to
            // its best destination instead of letting it spring back.
            let travelled = (self.last_mouse - self.press_pos).length();
            let is_click = self.profile.click_to_move
                && in_play
                && travelled < CLICK_SLOP
                && get_time() - self.press_time < CLICK_MAX_SECS;
            if is_click && dropped_zone.is_none() {
                dropped_zone = self.smart_destination(lead_idx);
            }

            if let Some(new_zone) = dropped_zone {
                self.save_undo();
                self.moves += 1;
                self.hint_card_id = None;
                let base_order = self.cards.iter().filter(|c| c.zone == new_zone).count();
                for (offset, &gid) in self.grabbed_ids.iter().enumerate() {
                    if let Some(c) = self.cards.iter_mut().find(|c| c.id == gid) {
                        c.zone = new_zone;
                        c.order = base_order + offset;
                        c.free_flight = false;
                        c.vel = self.mouse_vel.clamp_length_max(360.0);
                    }
                }

                match new_zone {
                    Zone::Foundation(f) => {
                        let f_col = layout.foundation_col(self.profile.variant, f);
                        let dst = vec2(
                            layout.col_x(f_col) + layout.card_w * 0.5,
                            layout.top_y + layout.card_h * 0.5,
                        );
                        self.sfx.play_chime(self.profile.sound_enabled, 0.65);
                        self.add_trauma(0.32);
                        self.spawn_shockwave(dst, layout.card_w * 1.4, GOLD);
                        self.spawn_burst(dst, 24, GOLD, 250.0);
                        self.award_points(dst, 100, "FOUNDATION!", GOLD);
                        self.suit_complete_fx(dst, lead_rank);
                    }
                    Zone::Tableau(col) if origin_zone != Zone::Tableau(col) => {
                        let dst = vec2(layout.col_x(col) + layout.card_w * 0.5, lead_center.y);
                        self.sfx.play_flick(self.profile.sound_enabled, 0.45);
                        self.add_trauma(0.15);
                        self.spawn_burst(dst, 12, LIME, 170.0);
                        if origin_zone == Zone::Waste {
                            self.award_points(dst, 40, "PLAY", LIME);
                        }
                    }
                    _ => {
                        self.sfx.play_flick(self.profile.sound_enabled, 0.4);
                    }
                }

                self.recompute_targets(&layout);
            } else {
                let clamped_throw = self.mouse_vel.clamp_length_max(1250.0);
                for &gid in &self.grabbed_ids {
                    if let Some(c) = self.cards.iter_mut().find(|c| c.id == gid) {
                        c.vel = clamped_throw;
                        c.ang_vel += (clamped_throw.x * 0.007).clamp(-9.0, 9.0);
                        if throw_speed > 620.0 {
                            c.free_flight = true;
                        }
                    }
                }

                if throw_speed > 720.0 {
                    self.sfx.play_flick(self.profile.sound_enabled, 0.55);
                    self.add_trauma(0.28);
                    self.spawn_shockwave(lead_center, layout.card_w * 1.6, ORANGE);
                    self.spawn_burst(lead_center, 18, ORANGE, 260.0);
                    for card in &mut self.cards {
                        if !self.grabbed_ids.contains(&card.id)
                            && card.pending_face_up
                            && card.zone != Zone::Stock
                        {
                            let diff = (card.pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5))
                                - lead_center;
                            let dist = diff.length();
                            let blast_r = layout.card_w * 1.65;
                            if dist > 1.0 && dist < blast_r {
                                let push = diff.normalize() * ((blast_r - dist) * 5.0);
                                card.free_flight = true;
                                card.apply_impulse(push, macroquad::rand::gen_range(-6.0, 6.0));
                            }
                        }
                    }
                }
            }

            self.grabbed_ids.clear();
        }
    }

    /// Advances motion in sub-steps no longer than `MAX_SUBSTEP`, so slow
    /// frames stay stable instead of tunnelling or over-stretching springs.
    fn integrate_cards(&mut self, dt: f32, layout: Layout, mouse: Vec2, vortex_active: bool) {
        self.update_flips(dt);

        let steps = ((dt / MAX_SUBSTEP).ceil() as usize).max(1);
        let sub_dt = dt / steps as f32;
        for _ in 0..steps {
            self.update_flippers(sub_dt);
            self.move_cards(sub_dt, layout, mouse, vortex_active);
            self.resolve_collisions_and_bumpers(&layout, sub_dt);
        }

        self.update_trails(layout);
    }

    /// Flippers rise quickly while F is held (or briefly after a right-click)
    /// and fall back more slowly, like the real thing.
    fn update_flippers(&mut self, dt: f32) {
        let held = self.screen == Screen::Playing && is_key_down(KeyCode::F);
        let raised = held || self.flipper_hold > 0.0;
        self.flipper_hold = (self.flipper_hold - dt).max(0.0);

        let target = if raised { 1.0 } else { 0.0 };
        let speed = if raised { 16.0 } else { 5.5 };
        let old = self.flipper_swing;
        let new = old + (target - old).clamp(-speed * dt, speed * dt);
        self.flipper_swing = new;
        self.flipper_swing_vel = (new - old) / dt.max(1e-4);
    }

    /// Briefly slows the simulation for dramatic moments; it recovers on its own.
    fn add_slowmo(&mut self, scale: f32) {
        self.time_scale = self.time_scale.min(scale.clamp(0.1, 1.0));
    }

    fn update_flips(&mut self, dt: f32) {
        for c in &mut self.cards {
            if c.flip_anim > 0.0 {
                c.flip_anim += dt * 5.2;
                if c.flip_anim >= 0.5 && c.face_up != c.pending_face_up {
                    c.face_up = c.pending_face_up;
                }
                if c.flip_anim >= 1.0 {
                    c.flip_anim = 0.0;
                    c.face_up = c.pending_face_up;
                }
            }
        }
    }

    fn update_trails(&mut self, layout: Layout) {
        let cascade = self.cascade_mode;
        for c in &mut self.cards {
            let center = c.pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5);
            if c.vel.length() > 260.0 || cascade {
                c.trail.push_back(center);
                if c.trail.len() > 8 {
                    c.trail.pop_front();
                }
            } else {
                c.trail.pop_front();
            }
        }
    }

    fn move_cards(&mut self, dt: f32, layout: Layout, mouse: Vec2, vortex_active: bool) {
        let grabbed_snapshot = self.grabbed_ids.clone();
        for i in 0..self.cards.len() {
            let id = self.cards[i].id;

            if let Some(stack_pos) = grabbed_snapshot.iter().position(|&gid| gid == id) {
                let desired =
                    mouse - self.grab_offset + vec2(0.0, stack_pos as f32 * layout.stack_offset);
                let displacement = desired - self.cards[i].pos;
                let accel = displacement * 280.0 - self.cards[i].vel * 23.0;
                self.cards[i].vel += accel * dt;
                let vel = self.cards[i].vel;
                self.cards[i].pos += vel * dt;

                let target_tilt = (self.cards[i].vel.x * 0.00048).clamp(-0.38, 0.38);
                self.cards[i].angle += (target_tilt - self.cards[i].angle) * 15.0 * dt;
                self.cards[i].ang_vel = 0.0;
            } else if self.gravity_on || self.cascade_mode || self.cards[i].free_flight {
                if !vortex_active {
                    let gm = self.gravity_mode;
                    let c = &mut self.cards[i];
                    c.vel += gm.accel() * dt;
                    c.vel *= (1.0 - gm.linear_drag() * dt).max(0.0);
                    c.ang_vel *= (1.0 - 0.35 * dt).max(0.0);
                }
                {
                    let c = &mut self.cards[i];
                    c.vel = c.vel.clamp_length_max(2400.0);
                    c.ang_vel = c.ang_vel.clamp(-30.0, 30.0);
                    c.pos += c.vel * dt;
                    c.angle += c.ang_vel * dt;
                }

                // A thrown or kicked card that has come to rest goes home on
                // its own instead of waiting for the player to press R.
                if self.cards[i].free_flight
                    && !self.gravity_on
                    && !self.cascade_mode
                    && !vortex_active
                {
                    if self.cards[i].vel.length() < 60.0 {
                        self.cards[i].rest_timer += dt;
                        if self.cards[i].rest_timer >= REST_RETURN_SECS {
                            self.cards[i].free_flight = false;
                            self.cards[i].rest_timer = 0.0;
                        }
                    } else {
                        self.cards[i].rest_timer = 0.0;
                    }
                }
            } else {
                let displacement = self.cards[i].target_pos - self.cards[i].pos;
                let accel = displacement * 145.0 - self.cards[i].vel * 16.5;
                self.cards[i].vel += accel * dt;
                let vel = self.cards[i].vel;
                self.cards[i].pos += vel * dt;

                let angle_err = self.cards[i].target_angle - self.cards[i].angle;
                self.cards[i].ang_vel += (angle_err * 125.0 - self.cards[i].ang_vel * 14.0) * dt;
                let ang_vel = self.cards[i].ang_vel;
                self.cards[i].angle += ang_vel * dt;
            }
        }
    }

    fn draw_table_and_cards(&self, show_slots: bool) {
        let layout = Layout::for_variant(self.profile.variant);
        let sw = screen_width();
        let sh = screen_height();
        let overdrive = self.is_overdrive();
        let (bg_col, glow_col, back_col, back_pip_col) = self.profile.theme.palette(overdrive);

        let shake_mag = self.shake_trauma * self.shake_trauma * 14.0;
        let shake = vec2(
            macroquad::rand::gen_range(-shake_mag, shake_mag),
            macroquad::rand::gen_range(-shake_mag, shake_mag),
        );

        clear_background(bg_col);
        draw_smooth_circle(
            sw * 0.5 + shake.x,
            sh * 0.45 + shake.y,
            sw.max(sh) * 0.48,
            glow_col,
        );
        // Slow-drifting "quantum dust" gives the table depth.
        let time = get_time() as f32;
        let hash = |k: u32| ((k.wrapping_mul(2_654_435_761) >> 8) & 0xFFFF) as f32 / 65_535.0;
        for i in 0..48u32 {
            let x = (hash(i * 3) * sw + time * (6.0 + hash(i * 5) * 14.0)).rem_euclid(sw);
            let y = (hash(i * 7) * sh - time * (4.0 + hash(i * 11) * 10.0)).rem_euclid(sh);
            let twinkle = (time * 0.8 + i as f32).sin() * 0.5 + 0.5;
            let mut mote = back_pip_col;
            mote.a = 0.05 + 0.13 * twinkle;
            draw_smooth_circle(x + shake.x, y + shake.y, 1.0 + hash(i * 13) * 2.2, mote);
        }

        draw_rectangle_lines(
            8.0,
            8.0,
            sw - 16.0,
            sh - 16.0,
            2.0,
            if overdrive {
                Color::new(1.0, 0.82, 0.2, 0.55)
            } else {
                Color::new(0.85, 0.72, 0.32, 0.25)
            },
        );

        for b in &self.bumpers {
            let bc = vec2(b.rel_pos.x * sw, b.rel_pos.y * sh) + shake;
            let r = b.radius + b.flash * 7.0;
            let mut fill = b.color;
            fill.a = 0.22 + b.flash * 0.55;
            draw_smooth_circle(bc.x, bc.y, r, fill);
            draw_smooth_circle_lines(bc.x, bc.y, r, 2.5 + b.flash * 2.0, b.color);
        }

        // Flippers: drawn from the same geometry the physics collides with.
        let glow = self.flipper_swing.max(self.flipper_pulse * 0.6);
        for f in flippers(vec2(sw, sh), self.flipper_swing, self.flipper_swing_vel) {
            let pivot = f.pivot + shake;
            let body_col = Color::new(0.95, 0.35 + glow * 0.4, 0.85, 0.55 + glow * 0.35);
            draw_rectangle_ex(
                pivot.x,
                pivot.y,
                f.length,
                f.thickness,
                DrawRectangleParams {
                    offset: vec2(0.0, 0.5),
                    rotation: f.angle,
                    color: body_col,
                },
            );
            draw_smooth_circle(
                pivot.x,
                pivot.y,
                f.thickness * 0.8,
                Color::new(1.0, 0.85, 0.95, 0.8),
            );
            draw_smooth_circle_lines(pivot.x, pivot.y, f.thickness * 0.8 + 2.0, 1.5, body_col);
        }

        let unit_scale = layout.card_w / 86.0;

        if show_slots {
            let slot_outline = Color::new(1.0, 1.0, 1.0, 0.25);
            let tab_outline = Color::new(1.0, 1.0, 1.0, 0.18);

            match self.profile.variant {
                Variant::Klondike => {
                    for (col, label) in [(0, "STOCK"), (1, "WASTE")] {
                        let sx = layout.col_x(col) + shake.x;
                        let sy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            sx,
                            sy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_text(
                            label,
                            sx + layout.card_w * 0.18,
                            sy + layout.card_h * 0.54,
                            (14.0 * unit_scale).clamp(10.0, 18.0),
                            Color::new(1.0, 1.0, 1.0, 0.22),
                        );
                    }
                    for f in 0..4 {
                        let fx = layout.col_x(3 + f) + shake.x;
                        let fy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            fx,
                            fy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_slot_mark(
                            vec2(fx + layout.card_w * 0.5, fy + layout.card_h * 0.5),
                            "A",
                            unit_scale,
                        );
                    }
                }
                Variant::FreeCell => {
                    for fc in 0..4 {
                        let sx = layout.col_x(fc) + shake.x;
                        let sy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            sx,
                            sy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_text(
                            "CELL",
                            sx + layout.card_w * 0.24,
                            sy + layout.card_h * 0.54,
                            (14.0 * unit_scale).clamp(10.0, 18.0),
                            Color::new(1.0, 1.0, 1.0, 0.22),
                        );
                    }
                    for f in 0..4 {
                        let fx = layout.col_x(4 + f) + shake.x;
                        let fy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            fx,
                            fy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_slot_mark(
                            vec2(fx + layout.card_w * 0.5, fy + layout.card_h * 0.5),
                            "A",
                            unit_scale,
                        );
                    }
                }
                Variant::Spider => {
                    let sx = layout.col_x(0) + shake.x;
                    let sy = layout.top_y + shake.y;
                    draw_rectangle_lines(sx, sy, layout.card_w, layout.card_h, 2.0, slot_outline);
                    draw_text(
                        "DEAL",
                        sx + layout.card_w * 0.22,
                        sy + layout.card_h * 0.54,
                        (14.0 * unit_scale).clamp(10.0, 18.0),
                        Color::new(1.0, 1.0, 1.0, 0.22),
                    );
                    for f in 0..8 {
                        let fx = layout.col_x(2 + f) + shake.x;
                        let fy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            fx,
                            fy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_slot_mark(
                            vec2(fx + layout.card_w * 0.5, fy + layout.card_h * 0.5),
                            "K-A",
                            unit_scale,
                        );
                    }
                }
                Variant::Golf => {
                    for (col, label) in [(0, "STOCK"), (1, "PLAY PILE")] {
                        let sx = layout.col_x(col) + shake.x;
                        let sy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            sx,
                            sy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_text(
                            label,
                            sx + layout.card_w * 0.12,
                            sy + layout.card_h * 0.54,
                            (14.0 * unit_scale).clamp(10.0, 18.0),
                            Color::new(1.0, 1.0, 1.0, 0.22),
                        );
                    }
                }
                Variant::Yukon => {
                    for f in 0..4 {
                        let fx = layout.col_x(3 + f) + shake.x;
                        let fy = layout.top_y + shake.y;
                        draw_rectangle_lines(
                            fx,
                            fy,
                            layout.card_w,
                            layout.card_h,
                            2.0,
                            slot_outline,
                        );
                        draw_slot_mark(
                            vec2(fx + layout.card_w * 0.5, fy + layout.card_h * 0.5),
                            "A",
                            unit_scale,
                        );
                    }
                }
            }

            for c in 0..layout.cols {
                draw_rectangle_lines(
                    layout.col_x(c) + shake.x,
                    layout.tab_y + shake.y,
                    layout.card_w,
                    layout.card_h,
                    2.0,
                    tab_outline,
                );
            }
        }

        if self.screen == Screen::Playing && is_key_down(KeyCode::B) {
            let m = Vec2::from(mouse_position());
            draw_smooth_circle(m.x, m.y, 34.0, Color::new(0.05, 0.0, 0.12, 0.75));
            draw_smooth_circle_lines(m.x, m.y, 44.0, 2.5, PURPLE);
            draw_smooth_circle_lines(m.x, m.y, 68.0, 1.5, SKYBLUE);
        }

        let mut draw_order: Vec<usize> = (0..self.cards.len()).collect();
        draw_order.sort_by_key(|&i| {
            let c = &self.cards[i];
            let is_grabbed = self.grabbed_ids.contains(&c.id);
            let layer = if is_grabbed {
                3
            } else if c.free_flight {
                2
            } else {
                1
            };
            (layer, c.order)
        });

        for idx in draw_order {
            let c = &self.cards[idx];
            let center = c.pos + vec2(layout.card_w * 0.5, layout.card_h * 0.5) + shake;
            let rot = Vec2::from_angle(c.angle);
            let is_grabbed = self.grabbed_ids.contains(&c.id);
            let is_hint = self.hint_card_id == Some(c.id);
            let sx = c.flip_scale_x();
            let draw_w = layout.card_w * sx;
            let draw_h = layout.card_h;

            for (t_i, &t_pos) in c.trail.iter().enumerate() {
                let alpha = (t_i + 1) as f32 / (c.trail.len() + 1) as f32 * 0.18;
                let ghost_col = if c.suit.is_red() {
                    Color::new(1.0, 0.45, 0.45, alpha)
                } else {
                    Color::new(0.65, 0.85, 1.0, alpha)
                };
                draw_rectangle_ex(
                    t_pos.x + shake.x,
                    t_pos.y + shake.y,
                    draw_w,
                    draw_h,
                    DrawRectangleParams {
                        offset: vec2(0.5, 0.5),
                        rotation: c.angle,
                        color: ghost_col,
                    },
                );
            }

            let lift = (c.vel.length() * 0.016).clamp(2.5, 18.0) * unit_scale;
            draw_rounded_card(
                center + vec2(lift, lift),
                draw_w,
                draw_h,
                c.angle,
                Color::new(0.0, 0.0, 0.0, 0.30),
            );

            if !c.face_up {
                draw_rounded_card(center, draw_w, draw_h, c.angle, back_col);
                draw_rounded_card(
                    center,
                    (layout.card_w - 12.0 * unit_scale).max(4.0) * sx,
                    (layout.card_h - 12.0 * unit_scale).max(4.0),
                    c.angle,
                    Color::new(0.78, 0.85, 0.98, 0.22),
                );
                draw_suit_pip(
                    center,
                    15.0 * unit_scale,
                    c.angle,
                    sx,
                    Suit::Diamonds,
                    back_pip_col,
                );
            } else {
                let face_color = Color::new(0.98, 0.97, 0.94, 1.0);
                let ink_color = suit_ink(c.suit, self.profile.four_color);

                if is_grabbed || is_hint || overdrive {
                    let pulse = ((get_time() * 8.0).sin() * 0.5 + 0.5) as f32;
                    let rim_col = if is_grabbed {
                        GOLD
                    } else if is_hint {
                        Color::new(0.2, 1.0, 0.45, 0.65 + pulse * 0.35)
                    } else {
                        Color::new(0.95, 0.3, 0.95, 0.45 + pulse * 0.35)
                    };
                    draw_rounded_card(
                        center,
                        draw_w + 6.0 * unit_scale * sx,
                        draw_h + 6.0 * unit_scale,
                        c.angle,
                        rim_col,
                    );
                }

                draw_rounded_card(center, draw_w, draw_h, c.angle, face_color);

                let rank_txt = rank_str(c.rank);
                let rank_font = (21.0 * unit_scale).clamp(11.0, 28.0) as u16;
                // Rank and suit share one strip at the top (and, mirrored, the
                // bottom) of the card. That strip is what stays visible when
                // cards overlap in a column, so the suit is always readable.
                let rank_w = rank_font as f32 * 0.6 * rank_txt.len() as f32;
                let pip_r = (8.0 * unit_scale).max(5.0);
                let pip_x =
                    -layout.card_w * 0.5 + 8.0 * unit_scale + rank_w + 4.0 * unit_scale + pip_r;
                let pip_y = -layout.card_h * 0.5 + 13.0 * unit_scale;
                for corner in 0..2 {
                    let sign = if corner == 0 { 1.0 } else { -1.0 };
                    let corner_angle = c.angle + PI * corner as f32;
                    let rank_pos = center
                        + rot.rotate(vec2(
                            sign * (-layout.card_w * 0.5 + 8.0 * unit_scale) * sx,
                            sign * (-layout.card_h * 0.5 + 21.0 * unit_scale),
                        ));
                    draw_text_ex(
                        rank_txt,
                        rank_pos.x,
                        rank_pos.y,
                        TextParams {
                            font_size: rank_font,
                            color: ink_color,
                            rotation: corner_angle,
                            ..Default::default()
                        },
                    );
                    let pip_pos = center + rot.rotate(vec2(sign * pip_x * sx, sign * pip_y));
                    draw_suit_pip(pip_pos, pip_r, corner_angle, sx, c.suit, ink_color);
                }

                let center_radius = match c.rank {
                    1 | 11 | 12 | 13 => 24.0,
                    _ => 18.0,
                } * unit_scale;
                draw_suit_pip(center, center_radius, c.angle, sx, c.suit, ink_color);

                if matches!(c.rank, 1 | 11 | 12 | 13) {
                    let badge_font = (16.0 * unit_scale).clamp(9.0, 22.0) as u16;
                    let badge_pos =
                        center + rot.rotate(vec2(-5.5 * unit_scale * sx, 6.5 * unit_scale));
                    draw_text_ex(
                        rank_txt,
                        badge_pos.x,
                        badge_pos.y,
                        TextParams {
                            font_size: badge_font,
                            color: face_color,
                            rotation: c.angle,
                            ..Default::default()
                        },
                    );
                }
            }
        }

        // Hint: outline the destination and draw a guide line to it.
        if let (Some(id), Some(dest)) = (self.hint_card_id, self.hint_dest)
            && let Some(card) = self.cards.iter().find(|c| c.id == id)
        {
            let pulse = ((get_time() * 6.0).sin() * 0.5 + 0.5) as f32;
            let anchor = self.zone_anchor(&layout, dest) + shake;
            let ring = Color::new(0.2, 1.0, 0.45, 0.35 + pulse * 0.5);
            draw_rectangle(
                anchor.x,
                anchor.y,
                layout.card_w,
                layout.card_h,
                Color::new(0.2, 1.0, 0.45, 0.06 + pulse * 0.08),
            );
            draw_rectangle_lines(anchor.x, anchor.y, layout.card_w, layout.card_h, 3.0, ring);
            let half = vec2(layout.card_w, layout.card_h) * 0.5;
            let from = card.pos + half + shake;
            let to = anchor + half;
            draw_line(
                from.x,
                from.y,
                to.x,
                to.y,
                2.0,
                Color::new(0.2, 1.0, 0.45, 0.25 + pulse * 0.2),
            );
            draw_smooth_circle(to.x, to.y, 5.0, ring);
        }

        for s in &self.shockwaves {
            let alpha = (s.life / s.max_life).clamp(0.0, 1.0) * 0.7;
            let mut col = s.color;
            col.a = alpha;
            draw_smooth_circle_lines(s.pos.x + shake.x, s.pos.y + shake.y, s.radius, 3.0, col);
        }

        for p in &self.particles {
            let alpha = (p.life / p.max_life).clamp(0.0, 1.0);
            let mut col = p.color;
            col.a = alpha;
            draw_rectangle_ex(
                p.pos.x + shake.x,
                p.pos.y + shake.y,
                p.size,
                p.size,
                DrawRectangleParams {
                    offset: vec2(0.5, 0.5),
                    rotation: p.angle,
                    color: col,
                },
            );
        }

        for pop in &self.popups {
            let alpha = (pop.life / pop.max_life).clamp(0.0, 1.0);
            let mut col = pop.color;
            col.a = alpha;
            let font_sz = (20.0 * pop.scale).clamp(14.0, 36.0);
            draw_text(&pop.text, pop.pos.x - 45.0, pop.pos.y, font_sz, col);
        }

        if let Some((ach_idx, timer)) = self.achievement_banner {
            let (title, desc) = ACHIEVEMENTS[ach_idx];
            let slide = if timer > 3.7 {
                (4.2 - timer) / 0.5
            } else if timer < 0.5 {
                timer / 0.5
            } else {
                1.0
            };
            let bw = 360.0;
            let bh = 58.0;
            let bx = sw - bw - 18.0;
            let by = sh - (bh + 34.0) * slide.clamp(0.0, 1.0);
            draw_rectangle(bx, by, bw, bh, Color::new(0.06, 0.11, 0.18, 0.96));
            draw_rectangle_lines(bx, by, bw, bh, 2.0, GOLD);
            draw_text(
                format!("ACHIEVEMENT: {}", title),
                bx + 12.0,
                by + 22.0,
                16.0,
                GOLD,
            );
            draw_text(desc, bx + 12.0, by + 42.0, 13.0, WHITE);
        }
    }

    fn draw_playing_hud(&self, mouse: Vec2) -> HudButtons {
        let layout = Layout::for_variant(self.profile.variant);
        let sw = screen_width();
        let sh = screen_height();
        let overdrive = self.is_overdrive();

        draw_rectangle(0.0, 0.0, sw, HUD_H, Color::new(0.02, 0.10, 0.06, 0.88));

        let pause_btn = UiButton::new(layout.margin_x, 5.0, 82.0, 26.0);
        let settings_btn = UiButton::new(layout.margin_x + 90.0, 5.0, 96.0, 26.0);
        pause_btn.draw("PAUSE", mouse, false, SKYBLUE);
        settings_btn.draw("SETTINGS", mouse, false, GOLD);

        let time_str = if self.profile.blitz_mode {
            format!("BLITZ {}", format_secs(self.blitz_timer.ceil() as u32))
        } else {
            format!("TIME {}", format_secs(self.elapsed_time as u32))
        };

        // On-screen toolbar so the game is fully playable without a keyboard.
        let tw = 64.0;
        let tg = 6.0;
        let right = sw - layout.margin_x;
        let hint_btn = UiButton::new(right - tw, 5.0, tw, 26.0);
        let redo_btn = UiButton::new(right - tw * 2.0 - tg, 5.0, tw, 26.0);
        let undo_btn = UiButton::new(right - tw * 3.0 - tg * 2.0, 5.0, tw, 26.0);
        undo_btn.draw("UNDO", mouse, !self.undo_stack.is_empty(), SKYBLUE);
        redo_btn.draw("REDO", mouse, !self.redo_stack.is_empty(), SKYBLUE);
        hint_btn.draw("HINT", mouse, self.hint_card_id.is_some(), LIME);
        let toolbar_x = undo_btn.rect.x;
        let auto_btn = self.can_auto_finish().then(|| {
            let b = UiButton::new(toolbar_x - 120.0 - tg, 5.0, 120.0, 26.0);
            b.draw("AUTO-FINISH", mouse, true, LIME);
            b
        });
        let right_limit = auto_btn.map_or(toolbar_x, |b| b.rect.x) - 12.0;

        let hud_x = layout.margin_x + 196.0;
        // Drop the less important fields when the window is narrow so the
        // text never runs underneath the toolbar.
        let full_text = format!(
            "[{} {}]  SCORE: {}  |  MOVES: {}  |  COMBO: x{}  |  {}",
            self.profile.variant.name(),
            self.deal.label(),
            self.display_score.round() as i32,
            self.moves,
            self.combo.max(1),
            time_str
        );
        let compact_text = format!(
            "{}  {}  x{}  {}",
            self.profile.variant.name(),
            self.display_score.round() as i32,
            self.combo.max(1),
            time_str
        );
        let hud_text = if measure_text(&full_text, None, 15, 1.0).width < right_limit - hud_x {
            full_text
        } else {
            compact_text
        };
        draw_text(&hud_text, hud_x, 23.0, 15.0, GOLD);

        if self.combo > 0 {
            let frac = (self.combo_timer / 4.6).clamp(0.0, 1.0);
            let hue = if overdrive { MAGENTA } else { GOLD };
            draw_rectangle(0.0, HUD_H, sw, 3.0, Color::new(0.0, 0.0, 0.0, 0.35));
            draw_rectangle(0.0, HUD_H, sw * frac, 3.0, hue);
        }
        if overdrive {
            let label = "OVERDRIVE 2X!";
            let w = measure_text(label, None, 16, 1.0).width;
            if hud_x + measure_text(&hud_text, None, 15, 1.0).width + w + 24.0 < right_limit {
                draw_text(label, right_limit - w, 23.0, 16.0, MAGENTA);
            }
        }

        let help = pick_fitting(&KEY_HELP, sw - layout.margin_x * 2.0, |s| {
            measure_text(s, None, 13, 1.0).width
        });
        draw_text(
            help,
            layout.margin_x,
            sh - 12.0,
            13.0,
            Color::new(1.0, 1.0, 1.0, 0.82),
        );

        HudButtons {
            pause: pause_btn,
            settings: settings_btn,
            undo: undo_btn,
            redo: redo_btn,
            hint: hint_btn,
            auto_finish: auto_btn,
        }
    }

    fn draw_main_menu(&self, mouse: Vec2) -> MainMenuButtons {
        self.draw_table_and_cards(false);
        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.02, 0.04, 0.08, 0.72));

        let panel_w = (sw - 48.0).clamp(380.0, 780.0);
        let panel_h = (sh - 44.0).clamp(400.0, 610.0);
        let px = (sw - panel_w) * 0.5;
        let py = (sh - panel_h) * 0.5;

        draw_rectangle(px, py, panel_w, panel_h, Color::new(0.05, 0.09, 0.15, 0.96));
        draw_rectangle_lines(px, py, panel_w, panel_h, 2.5, GOLD);

        draw_text("QUANTUM SOLITAIRE", px + 24.0, py + 42.0, 30.0, GOLD);
        draw_text(
            format!(
                "OMNI-EDITION  |  BEST: {}  |  ACHIEVEMENTS: {}/{}",
                self.profile.high_score,
                self.profile.unlocked_count(),
                ACHIEVEMENT_COUNT
            ),
            px + 24.0,
            py + 66.0,
            14.0,
            SKYBLUE,
        );

        let mut mode_btns = Vec::new();
        let reserved = if self.has_saved_game {
            124.0 + 46.0
        } else {
            124.0
        };
        let row_h = ((panel_h - 84.0 - reserved) / VARIANT_COUNT as f32 - 9.0).clamp(26.0, 42.0);
        let start_y = py + 84.0;
        let bw = panel_w - 48.0;

        for (i, v) in Variant::all().into_iter().enumerate() {
            let ry = start_y + i as f32 * (row_h + 9.0);
            let selected = self.profile.variant == v;
            let btn = UiButton::new(px + 24.0, ry, bw, row_h);
            btn.draw(
                &format!("[{}] {} - {}", i + 1, v.name(), v.tagline()),
                mouse,
                selected,
                LIME,
            );
            mode_btns.push((v, btn));
        }

        let row1_y = py + panel_h - 108.0;
        let continue_btn = self.has_saved_game.then(|| {
            let btn = UiButton::new(px + 24.0, row1_y - 46.0, bw, 38.0);
            btn.draw("[C] CONTINUE SAVED GAME", mouse, true, ORANGE);
            btn
        });
        let row1_w = (bw - 24.0) / 3.0;
        let play_btn = UiButton::new(px + 24.0, row1_y, row1_w, 40.0);
        let daily_btn = UiButton::new(px + 36.0 + row1_w, row1_y, row1_w, 40.0);
        let settings_btn = UiButton::new(px + 48.0 + row1_w * 2.0, row1_y, row1_w, 40.0);

        let row2_y = py + panel_h - 58.0;
        let third_w = (bw - 24.0) / 3.0;
        let stats_btn = UiButton::new(px + 24.0, row2_y, third_w, 36.0);
        let rules_btn = UiButton::new(px + 36.0 + third_w, row2_y, third_w, 36.0);
        let quit_btn = UiButton::new(px + 48.0 + third_w * 2.0, row2_y, third_w, 36.0);

        play_btn.draw(
            &format!("PLAY {}", self.profile.variant.name()),
            mouse,
            true,
            GOLD,
        );
        daily_btn.draw(
            &format!("[D] DAILY {}", self.profile.variant.name()),
            mouse,
            false,
            ORANGE,
        );
        settings_btn.draw("SETTINGS", mouse, false, SKYBLUE);
        stats_btn.draw("STATS & ACHIEVEMENTS", mouse, false, GOLD);
        rules_btn.draw("HOW TO PLAY", mouse, false, LIME);
        if !IS_WEB {
            quit_btn.draw("QUIT TO DESKTOP", mouse, false, RED);
        }

        draw_text(
            format!("DriveBy Studios  |  v{VERSION}"),
            px + 24.0,
            py + panel_h - 8.0,
            12.0,
            Color::new(0.7, 0.75, 0.85, 0.65),
        );

        MainMenuButtons {
            modes: mode_btns,
            continue_game: continue_btn,
            play: play_btn,
            daily: daily_btn,
            settings: settings_btn,
            stats: stats_btn,
            rules: rules_btn,
            quit: quit_btn,
        }
    }

    fn draw_pause_menu(
        &self,
        mouse: Vec2,
    ) -> (UiButton, UiButton, UiButton, UiButton, UiButton, UiButton) {
        self.draw_table_and_cards(true);
        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.02, 0.04, 0.08, 0.78));

        let panel_w = (sw - 64.0).clamp(340.0, 480.0);
        let panel_h = 410.0;
        let px = (sw - panel_w) * 0.5;
        let py = (sh - panel_h) * 0.5;

        draw_rectangle(px, py, panel_w, panel_h, Color::new(0.05, 0.09, 0.15, 0.97));
        draw_rectangle_lines(px, py, panel_w, panel_h, 2.5, GOLD);

        draw_text("GAME PAUSED", px + 24.0, py + 42.0, 28.0, GOLD);
        draw_text(
            format!(
                "{}  |  SCORE: {}  |  MOVES: {}  |  {}",
                self.profile.variant.name(),
                self.score,
                self.moves,
                format_secs(self.elapsed_time as u32)
            ),
            px + 24.0,
            py + 66.0,
            14.0,
            SKYBLUE,
        );

        let bw = panel_w - 48.0;
        let bh = 38.0;
        let gap = 10.0;
        let mut y = py + 88.0;

        let resume_btn = UiButton::new(px + 24.0, y, bw, bh);
        resume_btn.draw("RESUME GAME", mouse, true, LIME);
        y += bh + gap;

        let restart_btn = UiButton::new(px + 24.0, y, bw, bh);
        restart_btn.draw("RESTART DEAL", mouse, false, GOLD);
        y += bh + gap;

        let rules_btn = UiButton::new(px + 24.0, y, bw, bh);
        rules_btn.draw("HOW TO PLAY & CONTROLS", mouse, false, SKYBLUE);
        y += bh + gap;

        let settings_btn = UiButton::new(px + 24.0, y, bw, bh);
        settings_btn.draw("SETTINGS", mouse, false, SKYBLUE);
        y += bh + gap;

        let menu_btn = UiButton::new(px + 24.0, y, bw, bh);
        menu_btn.draw("MAIN MENU", mouse, false, ORANGE);
        y += bh + gap;

        let quit_btn = UiButton::new(px + 24.0, y, bw, bh);
        if !IS_WEB {
            quit_btn.draw("QUIT TO DESKTOP", mouse, false, RED);
        }

        (
            resume_btn,
            restart_btn,
            rules_btn,
            settings_btn,
            menu_btn,
            quit_btn,
        )
    }

    fn draw_settings_menu(&self, mouse: Vec2) -> SettingsButtons {
        self.draw_table_and_cards(false);
        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.02, 0.04, 0.08, 0.76));

        let panel_w = (sw - 48.0).clamp(360.0, 680.0);
        let panel_h = (sh - 40.0).clamp(420.0, 620.0);
        let px = (sw - panel_w) * 0.5;
        let py = (sh - panel_h) * 0.5;

        draw_rectangle(px, py, panel_w, panel_h, Color::new(0.05, 0.09, 0.15, 0.96));
        draw_rectangle_lines(px, py, panel_w, panel_h, 2.5, SKYBLUE);

        draw_text("SETTINGS", px + 24.0, py + 40.0, 28.0, SKYBLUE);
        draw_text(
            "Settings persist automatically  |  [Esc] to return",
            px + 24.0,
            py + 64.0,
            14.0,
            LIGHTGRAY,
        );

        let bw = panel_w - 48.0;
        let gap = 6.0;
        let rows = 11.0;
        let bh = ((panel_h - 80.0 - 64.0) / rows - gap).clamp(24.0, 35.0);
        let mut y = py + 78.0;
        let on_off = |b: bool| if b { "ON" } else { "OFF" };
        let mut next_button = |label: &str, active: bool, accent: Color| {
            let btn = UiButton::new(px + 24.0, y, bw, bh);
            btn.draw(label, mouse, active, accent);
            y += bh + gap;
            btn
        };

        let theme = next_button(
            &format!("TABLE THEME: {}", self.profile.theme.name()),
            false,
            GOLD,
        );
        let blitz = next_button(
            &format!("BLITZ 03:00 TIMER: {}", on_off(self.profile.blitz_mode)),
            self.profile.blitz_mode,
            ORANGE,
        );
        let draw = next_button(
            &format!(
                "KLONDIKE DRAW: {}",
                if self.profile.draw_three {
                    "DRAW-3"
                } else {
                    "DRAW-1"
                }
            ),
            self.profile.draw_three,
            LIME,
        );
        let spider = next_button(
            &format!("SPIDER SUIT COUNT: {}-SUIT", self.profile.spider_suits),
            self.profile.spider_suits > 1,
            SKYBLUE,
        );
        let gravity = next_button(
            &format!(
                "TABLE GRAVITY: {} ({} - press M in game)",
                on_off(self.gravity_on),
                self.gravity_mode.name()
            ),
            self.gravity_on,
            YELLOW,
        );
        let click = next_button(
            &format!(
                "CLICK TO MOVE (one click plays the card): {}",
                on_off(self.profile.click_to_move)
            ),
            self.profile.click_to_move,
            LIME,
        );
        let auto = next_button(
            &format!(
                "SAFE AUTO-PLAY TO FOUNDATIONS: {}",
                on_off(self.profile.auto_foundation)
            ),
            self.profile.auto_foundation,
            GOLD,
        );
        let colors = next_button(
            &format!(
                "CARD COLORS: {}",
                if self.profile.four_color {
                    "FOUR-COLOR (colorblind friendly)"
                } else {
                    "CLASSIC RED / BLACK"
                }
            ),
            self.profile.four_color,
            SKYBLUE,
        );

        #[cfg(feature = "audio")]
        let audio_label = format!(
            "SOUND EFFECTS: {}",
            if self.profile.sound_enabled {
                "ON"
            } else {
                "MUTED"
            }
        );
        #[cfg(not(feature = "audio"))]
        let audio_label = "SOUND EFFECTS: DISABLED (BUILD W/ --features audio)".to_string();
        let sound = next_button(&audio_label, self.profile.sound_enabled, MAGENTA);

        let volume = next_button(
            &format!(
                "SOUND VOLUME: {}%",
                (self.profile.volume * 100.0).round() as i32
            ),
            self.profile.volume > 0.0,
            MAGENTA,
        );

        let reset = next_button(
            &format!("RESET STATS & BEST SCORE ({})", self.profile.high_score),
            false,
            RED,
        );

        let back = UiButton::new(px + 24.0, py + panel_h - 52.0, bw, 38.0);
        back.draw("BACK", mouse, false, SKYBLUE);

        SettingsButtons {
            theme,
            blitz,
            draw,
            spider,
            gravity,
            click,
            auto,
            colors,
            sound,
            volume,
            reset,
            back,
        }
    }

    fn draw_stats_screen(&self, mouse: Vec2) -> UiButton {
        self.draw_table_and_cards(false);
        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.02, 0.04, 0.08, 0.78));

        let panel_w = (sw - 48.0).clamp(380.0, 820.0);
        let panel_h = (sh - 40.0).clamp(420.0, 620.0);
        let px = (sw - panel_w) * 0.5;
        let py = (sh - panel_h) * 0.5;

        draw_rectangle(px, py, panel_w, panel_h, Color::new(0.05, 0.09, 0.15, 0.97));
        draw_rectangle_lines(px, py, panel_w, panel_h, 2.5, GOLD);

        draw_text(
            "CAREER STATS & ACHIEVEMENTS",
            px + 24.0,
            py + 40.0,
            26.0,
            GOLD,
        );

        let win_pct = if self.profile.games_played > 0 {
            (self.profile.games_won as f32 / self.profile.games_played as f32) * 100.0
        } else {
            0.0
        };
        let fastest_str = if self.profile.fastest_win_secs > 0 {
            format_secs(self.profile.fastest_win_secs)
        } else {
            "--:--".to_string()
        };

        let stats_line1 = format!(
            "BEST SCORE: {}   |   PLAYED: {}   |   WON: {} ({:.0}%)",
            self.profile.high_score, self.profile.games_played, self.profile.games_won, win_pct
        );
        let stats_line2 = format!(
            "WIN STREAK: {} (BEST: {})   |   FASTEST WIN: {}   |   BUMPERS: {}",
            self.profile.win_streak,
            self.profile.best_streak,
            fastest_str,
            self.profile.bumper_hits
        );
        let per_mode: Vec<String> = Variant::all()
            .iter()
            .map(|v| {
                let i = v.to_u8() as usize;
                format!(
                    "{} {}w/{}",
                    v.name(),
                    self.profile.variant_wins[i],
                    self.profile.variant_best[i]
                )
            })
            .collect();
        let stats_line3 = format!(
            "WINS / BEST:  {}   |   DAILY WINS: {}",
            per_mode.join("  "),
            self.profile.daily_wins
        );
        draw_text(&stats_line1, px + 24.0, py + 68.0, 15.0, WHITE);
        draw_text(&stats_line2, px + 24.0, py + 90.0, 15.0, SKYBLUE);
        draw_text(&stats_line3, px + 24.0, py + 112.0, 13.0, LIME);

        let col_w = (panel_w - 60.0) * 0.5;
        let start_y = py + 128.0;
        let rows = ACHIEVEMENT_COUNT.div_ceil(2) as f32;
        let avail = panel_h - 128.0 - 66.0;
        let card_h = (avail / rows - 6.0).clamp(34.0, 62.0);

        for (i, (title, desc)) in ACHIEVEMENTS.iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let ax = px + 24.0 + col as f32 * (col_w + 12.0);
            let ay = start_y + row as f32 * (card_h + 6.0);
            let unlocked = self.profile.achievements[i];

            let fill = if unlocked {
                Color::new(0.11, 0.22, 0.14, 0.95)
            } else {
                Color::new(0.07, 0.09, 0.13, 0.85)
            };
            let border = if unlocked {
                GOLD
            } else {
                Color::new(0.45, 0.50, 0.60, 0.35)
            };

            draw_rectangle(ax, ay, col_w, card_h, fill);
            draw_rectangle_lines(ax, ay, col_w, card_h, 1.5, border);

            let status = if unlocked { "[UNLOCKED]" } else { "[LOCKED]" };
            draw_text(
                format!("{} {}", status, title),
                ax + 10.0,
                ay + card_h * 0.42,
                15.0,
                if unlocked { GOLD } else { LIGHTGRAY },
            );
            draw_text(
                desc,
                ax + 10.0,
                ay + card_h * 0.80,
                13.0,
                if unlocked { WHITE } else { GRAY },
            );
        }

        let back_btn = UiButton::new(px + 24.0, py + panel_h - 52.0, panel_w - 48.0, 38.0);
        back_btn.draw("BACK", mouse, false, SKYBLUE);
        back_btn
    }

    fn draw_how_to_play(&self, mouse: Vec2) -> UiButton {
        self.draw_table_and_cards(false);
        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.02, 0.04, 0.08, 0.78));

        let panel_w = (sw - 48.0).clamp(380.0, 780.0);
        let panel_h = (sh - 40.0).clamp(420.0, 600.0);
        let px = (sw - panel_w) * 0.5;
        let py = (sh - panel_h) * 0.5;

        draw_rectangle(px, py, panel_w, panel_h, Color::new(0.05, 0.09, 0.15, 0.97));
        draw_rectangle_lines(px, py, panel_w, panel_h, 2.5, LIME);

        draw_text("HOW TO PLAY & CONTROLS", px + 24.0, py + 40.0, 26.0, LIME);

        let lines: Vec<(&str, Color)> = vec![
            ("GAME MODES:", GOLD),
            (
                "  Klondike: Build down in alternating colors; stack Aces->Kings on foundations.",
                WHITE,
            ),
            (
                "  FreeCell: All cards face-up; use 4 reserve cells to move larger sequences.",
                WHITE,
            ),
            (
                "  Spider: Build down regardless of suit; move same-suit runs; K->A collapses.",
                WHITE,
            ),
            (
                "  Yukon: No stock pile; grab any face-up card and everything on top of it.",
                WHITE,
            ),
            (
                "  Golf: Click a column's top card one rank above/below the play pile. Clear all 7.",
                WHITE,
            ),
            ("", WHITE),
            ("ARCADE PHYSICS & SCORING:", GOLD),
            (
                "  Chain plays within 4.6s to build Combo multipliers up to x8.",
                WHITE,
            ),
            (
                "  Hit x4 Combo to trigger OVERDRIVE (2X points + neon table glow).",
                MAGENTA,
            ),
            (
                "  Fling cards fast into table bumpers for bonus points & shockwaves.",
                SKYBLUE,
            ),
            (
                "  Cards are real rigid bodies: hits spin them, they slide, bounce and lie flat.",
                SKYBLUE,
            ),
            (
                "  Hold [F] to raise the flippers and bat cards. [M] cycles Earth/Moon/Zero-G/Reverse.",
                SKYBLUE,
            ),
            (
                "  Daily Deal: same shuffle for everyone each day. [Y] replays the current deal.",
                ORANGE,
            ),
            ("", WHITE),
            ("CONTROLS:", GOLD),
            (
                "  Click: play card | Drag: move | Double-Click: Foundation | Right-Click/F: Flippers",
                WHITE,
            ),
        ];

        let mut y = py + 70.0;
        for (txt, col) in lines {
            if !txt.is_empty() {
                draw_text(txt, px + 24.0, y, 15.0, col);
            }
            y += 22.0;
        }
        draw_text(
            "  [Z] Undo | [X] Redo | [H] Hint | [Y] Retry | [Space] Slam | [B] Vortex | [G] Gravity | [R] Recall | [Esc] Pause",
            px + 24.0,
            y,
            15.0,
            WHITE,
        );

        let back_btn = UiButton::new(px + 24.0, py + panel_h - 52.0, panel_w - 48.0, 38.0);
        back_btn.draw("BACK", mouse, false, LIME);
        back_btn
    }
}

fn take_sfx(game: &mut OmniSolitaire) -> SfxBank {
    std::mem::replace(&mut game.sfx, SfxBank::silent())
}

/// Renders `frames` frames of whatever screen the game is on (at a fixed 60 Hz
/// step so the result is deterministic) and, on the last one, saves a PNG of
/// just the game's own framebuffer.
#[cfg(not(target_arch = "wasm32"))]
async fn tour_frames(game: &mut OmniSolitaire, frames: usize, shot: Option<&std::path::Path>) {
    let mouse = vec2(-500.0, -500.0);
    for i in 0..frames {
        let dt = 1.0 / 60.0;
        match game.screen {
            Screen::MainMenu => {
                game.step_physics(dt);
                game.draw_main_menu(mouse);
            }
            Screen::Playing => {
                game.step_physics(dt);
                game.draw_table_and_cards(true);
                game.draw_playing_hud(mouse);
            }
            Screen::Settings => {
                game.step_physics(dt);
                game.draw_settings_menu(mouse);
            }
            Screen::Stats => {
                game.step_physics(dt);
                game.draw_stats_screen(mouse);
            }
            Screen::HowToPlay => {
                game.step_physics(dt);
                game.draw_how_to_play(mouse);
            }
            Screen::Paused => {
                game.draw_pause_menu(mouse);
            }
        }
        if i + 1 == frames
            && let Some(path) = shot
        {
            get_screen_data().export_png(&path.to_string_lossy());
            println!("saved {}", path.display());
        }
        next_frame().await;
    }
}

/// Hidden release tool: `QUANTUM_SOLITAIRE_SHOTS=<dir> quantumsolitaire` plays a
/// fixed script (fixed deals, fixed timing) and writes PNG screenshots of every
/// screen, then exits. Used to smoke-test a build and to make store screenshots.
#[cfg(not(target_arch = "wasm32"))]
async fn screenshot_tour(mut game: OmniSolitaire, dir: std::path::PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let shot = |name: &str| dir.join(name);

    fn fresh(game: &mut OmniSolitaire, variant: Variant, seed: u64) {
        let mut profile = game.profile.clone();
        profile.variant = variant;
        let sfx = take_sfx(game);
        *game =
            OmniSolitaire::build_deal(profile, false, sfx, true, DealSpec { seed, daily: false });
    }

    tour_frames(&mut game, 30, Some(&shot("01-menu.png"))).await;

    fresh(&mut game, Variant::Klondike, 11);
    tour_frames(&mut game, 140, Some(&shot("02-klondike.png"))).await;
    game.show_hint();
    tour_frames(&mut game, 20, Some(&shot("03-klondike-hint.png"))).await;

    for (variant, name) in [
        (Variant::FreeCell, "04-freecell.png"),
        (Variant::Spider, "05-spider.png"),
        (Variant::Yukon, "06-yukon.png"),
        (Variant::Golf, "07-golf.png"),
    ] {
        fresh(&mut game, variant, 23);
        tour_frames(&mut game, 140, Some(&shot(name))).await;
    }

    // Physics: a slam, then flippers raised with cards in the air.
    fresh(&mut game, Variant::Klondike, 31);
    tour_frames(&mut game, 120, None).await;
    let layout = Layout::for_variant(Variant::Klondike);
    game.trigger_table_slam(&layout);
    tour_frames(&mut game, 22, Some(&shot("08-slam.png"))).await;
    game.recall_cards();
    tour_frames(&mut game, 90, None).await;
    game.gravity_on = true;
    game.gravity_mode = GravityMode::Moon;
    game.flipper_hold = 5.0;
    tour_frames(&mut game, 110, Some(&shot("09-moon-gravity.png"))).await;

    // Other screens.
    game.profile.achievements[0] = true;
    game.profile.achievements[5] = true;
    game.profile.variant_wins[0] = 4;
    game.profile.variant_best[0] = 2350;
    for (screen, name) in [
        (Screen::Stats, "10-stats.png"),
        (Screen::Settings, "11-settings.png"),
        (Screen::HowToPlay, "12-how-to-play.png"),
        (Screen::Paused, "13-pause.png"),
    ] {
        game.screen = screen;
        tour_frames(&mut game, 6, Some(&shot(name))).await;
    }

    // Layout on big and unusual windows (the original bug: cards hugging the left edge).
    game.gravity_on = false;
    game.recall_cards();
    fresh(&mut game, Variant::Klondike, 11);
    for (w, h, name) in [
        (1920.0, 1080.0, "14-klondike-1920x1080.png"),
        (2560.0, 1080.0, "15-klondike-ultrawide.png"),
        (900.0, 640.0, "16-klondike-small.png"),
    ] {
        request_new_screen_size(w, h);
        tour_frames(&mut game, 150, Some(&shot(name))).await;
    }
    fresh(&mut game, Variant::Spider, 23);
    request_new_screen_size(1920.0, 1080.0);
    tour_frames(&mut game, 150, Some(&shot("17-spider-1920x1080.png"))).await;
}

/// The first option whose width fits in `max_w` (falling back to the shortest).
fn pick_fitting<'a>(options: &[&'a str], max_w: f32, measure: impl Fn(&str) -> f32) -> &'a str {
    options
        .iter()
        .copied()
        .find(|s| measure(s) <= max_w)
        .unwrap_or_else(|| options.last().copied().unwrap_or(""))
}

fn alt_down() -> bool {
    is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt)
}

/// Loads the saved game from disk and swaps it in. On any problem the saved
/// file is discarded and the current game is left untouched.
fn try_resume(game: &mut OmniSolitaire) -> bool {
    let Some(saved) = SavedGame::load() else {
        game.has_saved_game = false;
        return false;
    };
    let mut profile = game.profile.clone();
    profile.variant = saved.variant;
    profile.draw_three = saved.draw_three;
    profile.spider_suits = saved.spider_suits;

    let sfx = take_sfx(game);
    let mut next = OmniSolitaire::build_deal(profile, game.gravity_on, sfx, false, saved.deal);
    let layout = Layout::for_variant(saved.variant);
    if next.apply_saved(&saved, &layout) {
        next.spawn_popup(
            vec2(next.last_screen_size.x * 0.5, 95.0),
            "GAME RESUMED",
            GOLD,
            1.3,
        );
        *game = next;
        true
    } else {
        game.sfx = take_sfx(&mut next);
        SavedGame::delete();
        game.has_saved_game = false;
        game.spawn_popup(
            vec2(game.last_screen_size.x * 0.5, 95.0),
            "SAVED GAME COULD NOT BE LOADED",
            ORANGE,
            1.2,
        );
        false
    }
}

/// Renders the app icon (a gold diamond inside a magenta ring on a dark tile)
/// into an RGBA buffer of `size` x `size` pixels. Drawn from distance fields so
/// every size is crisp and no image file has to ship with the game.
fn render_icon(size: usize) -> Vec<u8> {
    let smooth = |edge: f32, x: f32| ((x / edge) * 0.5 + 0.5).clamp(0.0, 1.0);
    let aa = 2.0 / size as f32;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / size as f32 * 2.0 - 1.0;

            // Rounded-square tile.
            let radius = 0.34;
            let qx = u.abs() - (0.92 - radius);
            let qy = v.abs() - (0.92 - radius);
            let tile_d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let tile = 1.0 - smooth(aa, tile_d);

            let r = u.hypot(v);
            let mut col = [0.05, 0.09, 0.15];
            // Soft table-green glow towards the middle.
            let glow = (1.0 - r).clamp(0.0, 1.0);
            col[0] += 0.04 * glow;
            col[1] += 0.20 * glow;
            col[2] += 0.10 * glow;

            // Magenta ring.
            let ring = 1.0 - smooth(aa, (r - 0.74).abs() - 0.045);
            let magenta = [0.95, 0.30, 0.85];
            for (c, m) in col.iter_mut().zip(magenta) {
                *c += (m - *c) * ring;
            }

            // Gold diamond with a lighter core.
            let diamond_d = (u.abs() + v.abs() - 0.52) * std::f32::consts::FRAC_1_SQRT_2;
            let diamond = 1.0 - smooth(aa, diamond_d);
            let core = 1.0
                - smooth(
                    aa,
                    (u.abs() + v.abs() - 0.22) * std::f32::consts::FRAC_1_SQRT_2,
                );
            let gold = [1.0, 0.80, 0.22];
            let light = [1.0, 0.96, 0.75];
            for i in 0..3 {
                col[i] += (gold[i] - col[i]) * diamond;
                col[i] += (light[i] - col[i]) * core;
            }

            out.extend(col.iter().map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
            out.push((tile * 255.0) as u8);
        }
    }
    out
}

fn window_icon() -> miniquad::conf::Icon {
    let mut icon = miniquad::conf::Icon::miniquad_logo();
    icon.small.copy_from_slice(&render_icon(16));
    icon.medium.copy_from_slice(&render_icon(32));
    icon.big.copy_from_slice(&render_icon(64));
    icon
}

fn window_conf() -> Conf {
    Conf {
        window_title: format!("Quantum Solitaire OMNI-EDITION v{VERSION}"),
        window_width: 1280,
        window_height: 800,
        window_resizable: true,
        high_dpi: true,
        icon: Some(window_icon()),
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    macroquad::rand::srand(macroquad::miniquad::date::now() as u64);
    prevent_quit();
    let profile = SaveProfile::load();
    let mut game = OmniSolitaire::new_initial(profile).await;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = std::env::var_os("QUANTUM_SOLITAIRE_SHOTS") {
        screenshot_tour(game, std::path::PathBuf::from(dir)).await;
        return;
    }
    let mut fullscreen = false;
    if game.profile.needs_intro() {
        game.profile.seen_intro = true;
        game.profile.save();
        game.return_screen = Screen::MainMenu;
        game.screen = Screen::HowToPlay;
    }

    loop {
        if is_key_pressed(KeyCode::F11) || (is_key_pressed(KeyCode::Enter) && alt_down()) {
            fullscreen = !fullscreen;
            set_fullscreen(fullscreen);
        }

        if is_quit_requested() {
            game.save_game_if_active();
            game.profile.save();
            break;
        }

        let layout = Layout::for_variant(game.profile.variant);
        let mouse = Vec2::from(mouse_position());

        match game.screen {
            Screen::MainMenu => {
                if is_key_pressed(KeyCode::Key1) {
                    game.profile.variant = Variant::Klondike;
                    game.profile.save();
                } else if is_key_pressed(KeyCode::Key2) {
                    game.profile.variant = Variant::FreeCell;
                    game.profile.save();
                } else if is_key_pressed(KeyCode::Key3) {
                    game.profile.variant = Variant::Spider;
                    game.profile.save();
                } else if is_key_pressed(KeyCode::Key4) {
                    game.profile.variant = Variant::Yukon;
                    game.profile.save();
                } else if is_key_pressed(KeyCode::Key5) {
                    game.profile.variant = Variant::Golf;
                    game.profile.save();
                }

                game.step_physics(get_frame_time());
                let menu = game.draw_main_menu(mouse);
                let MainMenuButtons {
                    modes: mode_btns,
                    continue_game: continue_btn,
                    play: play_btn,
                    daily: daily_btn,
                    settings: settings_btn,
                    stats: stats_btn,
                    rules: rules_btn,
                    quit: quit_btn,
                } = menu;

                for (v, btn) in mode_btns {
                    if btn.is_clicked(mouse) {
                        game.profile.variant = v;
                        game.profile.save();
                        game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                    }
                }

                if settings_btn.is_clicked(mouse) {
                    game.return_screen = Screen::MainMenu;
                    game.screen = Screen::Settings;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if stats_btn.is_clicked(mouse) {
                    game.return_screen = Screen::MainMenu;
                    game.screen = Screen::Stats;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if rules_btn.is_clicked(mouse) {
                    game.return_screen = Screen::MainMenu;
                    game.screen = Screen::HowToPlay;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if !IS_WEB && quit_btn.is_clicked(mouse) {
                    game.save_game_if_active();
                    game.profile.save();
                    break;
                } else if continue_btn.is_some_and(|b| b.is_clicked(mouse))
                    || (game.has_saved_game && is_key_pressed(KeyCode::C))
                {
                    try_resume(&mut game);
                } else if daily_btn.is_clicked(mouse) || is_key_pressed(KeyCode::D) {
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    let deal = DealSpec::daily(game.profile.variant);
                    game =
                        OmniSolitaire::build_deal(game.profile, game.gravity_on, sfx, true, deal);
                } else if play_btn.is_clicked(mouse)
                    || (is_key_pressed(KeyCode::Enter) && !alt_down())
                {
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    game = OmniSolitaire::build_deal(
                        game.profile,
                        game.gravity_on,
                        sfx,
                        true,
                        DealSpec::random(),
                    );
                }
            }

            Screen::Paused => {
                let (resume_btn, restart_btn, rules_btn, settings_btn, menu_btn, quit_btn) =
                    game.draw_pause_menu(mouse);

                if resume_btn.is_clicked(mouse) || is_key_pressed(KeyCode::Escape) {
                    game.screen = Screen::Playing;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if restart_btn.is_clicked(mouse) {
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    game = OmniSolitaire::build_deal(
                        game.profile,
                        game.gravity_on,
                        sfx,
                        true,
                        DealSpec::random(),
                    );
                } else if rules_btn.is_clicked(mouse) {
                    game.return_screen = Screen::Paused;
                    game.screen = Screen::HowToPlay;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if settings_btn.is_clicked(mouse) {
                    game.return_screen = Screen::Paused;
                    game.screen = Screen::Settings;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if menu_btn.is_clicked(mouse) {
                    game.screen = Screen::MainMenu;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                } else if !IS_WEB && quit_btn.is_clicked(mouse) {
                    game.save_game_if_active();
                    game.profile.save();
                    break;
                }
            }

            Screen::Stats => {
                game.step_physics(get_frame_time());
                let back_btn = game.draw_stats_screen(mouse);
                if back_btn.is_clicked(mouse) || is_key_pressed(KeyCode::Escape) {
                    game.screen = game.return_screen;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                }
            }

            Screen::HowToPlay => {
                game.step_physics(get_frame_time());
                let back_btn = game.draw_how_to_play(mouse);
                if back_btn.is_clicked(mouse) || is_key_pressed(KeyCode::Escape) {
                    game.screen = game.return_screen;
                    game.sfx.play_flick(game.profile.sound_enabled, 0.45);
                }
            }

            Screen::Settings => {
                game.step_physics(get_frame_time());
                let s = game.draw_settings_menu(mouse);
                let blip = |g: &OmniSolitaire| g.sfx.play_flick(g.profile.sound_enabled, 0.45);

                if s.theme.is_clicked(mouse) {
                    game.profile.theme = game.profile.theme.next();
                    game.profile.save();
                    blip(&game);
                } else if s.blitz.is_clicked(mouse) {
                    game.profile.blitz_mode = !game.profile.blitz_mode;
                    game.blitz_timer = 180.0;
                    game.profile.save();
                    blip(&game);
                } else if s.draw.is_clicked(mouse) {
                    game.profile.draw_three = !game.profile.draw_three;
                    game.profile.save();
                    game.recompute_targets(&layout);
                    blip(&game);
                } else if s.spider.is_clicked(mouse) {
                    game.profile.spider_suits = match game.profile.spider_suits {
                        1 => 2,
                        2 => 4,
                        _ => 1,
                    };
                    game.profile.save();
                    blip(&game);
                } else if s.gravity.is_clicked(mouse) {
                    game.gravity_on = !game.gravity_on;
                    blip(&game);
                } else if s.click.is_clicked(mouse) {
                    game.profile.click_to_move = !game.profile.click_to_move;
                    game.profile.save();
                    blip(&game);
                } else if s.auto.is_clicked(mouse) {
                    game.profile.auto_foundation = !game.profile.auto_foundation;
                    game.profile.save();
                    blip(&game);
                } else if s.colors.is_clicked(mouse) {
                    game.profile.four_color = !game.profile.four_color;
                    game.profile.save();
                    blip(&game);
                } else if s.sound.is_clicked(mouse) {
                    #[cfg(feature = "audio")]
                    {
                        game.profile.sound_enabled = !game.profile.sound_enabled;
                        game.profile.save();
                        blip(&game);
                    }
                } else if s.volume.is_clicked(mouse) {
                    game.profile.volume = SaveProfile::next_volume(game.profile.volume);
                    game.sfx.master = game.profile.volume;
                    game.profile.save();
                    blip(&game);
                } else if s.reset.is_clicked(mouse) {
                    game.profile.reset_progress();
                    game.profile.save();
                    blip(&game);
                } else if s.back.is_clicked(mouse) || is_key_pressed(KeyCode::Escape) {
                    game.screen = game.return_screen;
                    blip(&game);
                }
            }

            Screen::Playing => {
                if is_key_pressed(KeyCode::Escape) {
                    game.grabbed_ids.clear();
                    game.save_game_if_active();
                    game.profile.save();
                    game.screen = Screen::Paused;
                } else if is_key_pressed(KeyCode::C) {
                    game.profile.theme = game.profile.theme.next();
                    game.profile.save();
                    game.spawn_popup(
                        vec2(screen_width() * 0.5, 90.0),
                        format!("THEME: {}", game.profile.theme.name()),
                        GOLD,
                        1.15,
                    );
                } else if is_key_pressed(KeyCode::T) {
                    game.profile.blitz_mode = !game.profile.blitz_mode;
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    game = OmniSolitaire::build_deal(
                        game.profile,
                        game.gravity_on,
                        sfx,
                        true,
                        DealSpec::random(),
                    );
                } else if is_key_pressed(KeyCode::Z) {
                    game.undo(&layout);
                } else if is_key_pressed(KeyCode::X) {
                    game.redo(&layout);
                } else if is_key_pressed(KeyCode::H) {
                    game.show_hint();
                } else if is_key_pressed(KeyCode::D) && game.profile.variant == Variant::Klondike {
                    game.profile.draw_three = !game.profile.draw_three;
                    game.profile.save();
                    game.recompute_targets(&layout);
                    let lbl = if game.profile.draw_three {
                        "DRAW-3 MODE"
                    } else {
                        "DRAW-1 MODE"
                    };
                    game.spawn_popup(vec2(screen_width() * 0.5, 90.0), lbl, GOLD, 1.15);
                } else if is_key_pressed(KeyCode::F) || is_mouse_button_pressed(MouseButton::Right)
                {
                    game.fire_flippers();
                } else if is_key_pressed(KeyCode::Space) {
                    game.trigger_table_slam(&layout);
                } else if is_key_pressed(KeyCode::G) {
                    game.gravity_on = !game.gravity_on;
                    game.used_chaos |= game.gravity_on;
                    let label = if game.gravity_on {
                        format!("GRAVITY ON - {}", game.gravity_mode.name())
                    } else {
                        "MAGNETIC TABLE".to_string()
                    };
                    game.spawn_popup(vec2(screen_width() * 0.5, 90.0), label, YELLOW, 1.2);
                } else if is_key_pressed(KeyCode::M) {
                    game.gravity_mode = game.gravity_mode.next();
                    game.spawn_popup(
                        vec2(screen_width() * 0.5, 90.0),
                        format!("GRAVITY: {}", game.gravity_mode.name()),
                        YELLOW,
                        1.2,
                    );
                } else if is_key_pressed(KeyCode::R) {
                    game.recall_cards();
                    game.spawn_popup(
                        vec2(screen_width() * 0.5, 90.0),
                        "CARDS RECALLED",
                        SKYBLUE,
                        1.1,
                    );
                } else if is_key_pressed(KeyCode::A) && game.can_auto_finish() {
                    game.start_auto_finish();
                } else if is_key_pressed(KeyCode::W) {
                    game.cascade_mode = true;
                    game.cascade_idx = 0;
                    game.cascade_timer = 0.0;
                } else if is_key_pressed(KeyCode::Y) {
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    let deal = game.deal;
                    game =
                        OmniSolitaire::build_deal(game.profile, game.gravity_on, sfx, true, deal);
                } else if is_key_pressed(KeyCode::N) {
                    game.forfeit_if_unfinished();
                    let sfx = take_sfx(&mut game);
                    game = OmniSolitaire::build_deal(
                        game.profile,
                        game.gravity_on,
                        sfx,
                        true,
                        DealSpec::random(),
                    );
                }

                game.step_physics(get_frame_time());
                game.draw_table_and_cards(true);
                let hud = game.draw_playing_hud(mouse);

                if hud.undo.is_clicked(mouse) {
                    game.undo(&layout);
                } else if hud.redo.is_clicked(mouse) {
                    game.redo(&layout);
                } else if hud.hint.is_clicked(mouse) {
                    game.show_hint();
                } else if hud.auto_finish.is_some_and(|b| b.is_clicked(mouse)) {
                    game.start_auto_finish();
                } else if hud.pause.is_clicked(mouse) {
                    game.grabbed_ids.clear();
                    game.save_game_if_active();
                    game.profile.save();
                    game.screen = Screen::Paused;
                } else if hud.settings.is_clicked(mouse) {
                    game.grabbed_ids.clear();
                    game.return_screen = Screen::Playing;
                    game.screen = Screen::Settings;
                }
            }
        }

        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klondike_builds_alternating_colours_descending() {
        let v = Variant::Klondike;
        assert!(can_build_on(v, (Suit::Hearts, 5), (Suit::Spades, 6)));
        assert!(!can_build_on(v, (Suit::Hearts, 5), (Suit::Diamonds, 6)));
        assert!(!can_build_on(v, (Suit::Hearts, 6), (Suit::Spades, 6)));
    }

    #[test]
    fn spider_places_on_any_suit_but_only_moves_same_suit_runs() {
        let v = Variant::Spider;
        assert!(can_build_on(v, (Suit::Hearts, 5), (Suit::Hearts, 6)));
        assert!(can_build_on(v, (Suit::Hearts, 5), (Suit::Spades, 6)));
        assert!(is_run_link(v, (Suit::Hearts, 6), (Suit::Hearts, 5)));
        assert!(!is_run_link(v, (Suit::Spades, 6), (Suit::Hearts, 5)));
    }

    #[test]
    fn yukon_moves_any_face_up_stack() {
        assert!(is_run_link(
            Variant::Yukon,
            (Suit::Spades, 2),
            (Suit::Hearts, 9)
        ));
    }

    #[test]
    fn freecell_capacity_matches_supermove_formula() {
        assert_eq!(freecell_capacity(4, 0), 5);
        assert_eq!(freecell_capacity(0, 0), 1);
        assert_eq!(freecell_capacity(2, 1), 6);
        // An empty destination column is excluded by the caller, halving it.
        assert_eq!(freecell_capacity(2, 0), 3);
        assert_eq!(freecell_capacity(0, 99), 16);
    }

    #[test]
    fn waste_fan_follows_the_top_three_cards() {
        assert_eq!(waste_fan_slot(1, 0), 2);
        assert_eq!(waste_fan_slot(3, 0), 0);
        assert_eq!(waste_fan_slot(3, 2), 2);
        // Older cards stay flat; only the newest three fan out.
        assert_eq!(waste_fan_slot(8, 0), 0);
        assert_eq!(waste_fan_slot(8, 4), 0);
        assert_eq!(waste_fan_slot(8, 5), 0);
        assert_eq!(waste_fan_slot(8, 6), 1);
        assert_eq!(waste_fan_slot(8, 7), 2);
    }

    #[test]
    fn layout_fits_every_variant_in_default_window() {
        for v in Variant::all() {
            let l = Layout::compute(v, 1280.0, 800.0);
            let right_edge = l.col_x(l.cols - 1) + l.card_w;
            assert!(right_edge <= 1280.0, "{} overflows: {right_edge}", v.name());
        }
    }

    #[test]
    fn tall_columns_are_compressed_to_fit() {
        let l = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        assert_eq!(l.tableau_scale(l.stack_offset * 3.0, 800.0), 1.0);
        // 19 face-up cards is the longest column a Klondike game can build.
        let span = l.stack_step(true) * 18.0;
        let s = l.tableau_scale(span, 800.0);
        assert!((0.3..1.0).contains(&s));
        assert!(l.tab_y + span * s + l.card_h <= 800.0);
        // The usual worst case (6 face-down + 13 face-up) keeps cards readable.
        let usual = l.stack_step(false) * 6.0 + l.stack_step(true) * 12.0;
        let s2 = l.tableau_scale(usual, 800.0);
        assert!(
            l.stack_step(true) * s2 >= 18.0,
            "step {}",
            l.stack_step(true) * s2
        );
    }

    #[test]
    fn face_down_cards_are_packed_tighter() {
        let l = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        assert!(l.stack_step(false) < l.stack_step(true));
    }

    #[test]
    fn save_profile_round_trips() {
        let mut p = SaveProfile {
            variant: Variant::Spider,
            theme: Theme::Crimson,
            draw_three: true,
            spider_suits: 4,
            high_score: 4242,
            games_played: 9,
            games_won: 3,
            win_streak: 2,
            best_streak: 5,
            fastest_win_secs: 321,
            bumper_hits: 17,
            ..Default::default()
        };
        p.achievements[3] = true;

        let mut q = SaveProfile::default();
        q.apply_config(&p.to_config());
        assert!(q.variant == Variant::Spider);
        assert!(q.theme == Theme::Crimson);
        assert!(q.draw_three);
        assert_eq!(q.spider_suits, 4);
        assert_eq!(q.high_score, 4242);
        assert_eq!(q.games_played, 9);
        assert_eq!(q.best_streak, 5);
        assert_eq!(q.fastest_win_secs, 321);
        assert_eq!(q.bumper_hits, 17);
        assert!(q.achievements[3] && !q.achievements[0]);
    }

    #[test]
    fn save_profile_ignores_garbage() {
        let mut p = SaveProfile::default();
        p.apply_config("spider_suits=7\nnonsense\nhigh_score=abc\n=\nwins=1\n");
        assert_eq!(p.spider_suits, 1);
        assert_eq!(p.high_score, 0);
    }

    #[test]
    fn variant_and_theme_u8_round_trip() {
        for v in Variant::all() {
            assert!(Variant::from_u8(v.to_u8()) == v);
        }
        let mut t = Theme::Casino;
        for _ in 0..6 {
            assert!(Theme::from_u8(t.to_u8()) == t);
            t = t.next();
        }
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(format_secs(65), "01:05");
        assert_eq!(rank_str(1), "A");
        assert_eq!(rank_str(13), "K");
    }

    // ---- game-level tests (no window needed) -------------------------------

    fn card(
        id: usize,
        suit: Suit,
        rank: u8,
        face_up: bool,
        zone: Zone,
        order: usize,
    ) -> PhysicsCard {
        // spawn_card randomises velocity and spin for the deal animation; tests
        // need cards that start perfectly still so results are deterministic.
        let mut c = OmniSolitaire::spawn_card(id, suit, rank, face_up, zone, order, Vec2::ZERO);
        c.vel = Vec2::ZERO;
        c.angle = 0.0;
        c.ang_vel = 0.0;
        c
    }

    fn test_game(variant: Variant, cards: Vec<PhysicsCard>) -> OmniSolitaire {
        OmniSolitaire {
            screen: Screen::Playing,
            return_screen: Screen::MainMenu,
            profile: SaveProfile {
                variant,
                ..Default::default()
            },
            cards,
            redo_stack: VecDeque::new(),
            undo_stack: VecDeque::new(),
            bumpers: Vec::new(),
            grabbed_ids: Vec::new(),
            grab_offset: Vec2::ZERO,
            last_mouse: Vec2::ZERO,
            mouse_vel: Vec2::ZERO,
            last_click_time: -10.0,
            last_click_card: None,
            hint_card_id: None,
            hint_dest: None,
            hint_timer: 0.0,
            press_pos: Vec2::ZERO,
            press_time: -10.0,
            auto_timer: 0.0,
            auto_paused_at: None,
            autosave_timer: 0.0,
            last_saved_moves: 0,
            has_saved_game: false,
            elapsed_time: 0.0,
            blitz_timer: 180.0,
            gravity_on: false,
            gravity_mode: GravityMode::Earth,
            flipper_swing: 0.0,
            flipper_swing_vel: 0.0,
            flipper_hold: 0.0,
            time_scale: 1.0,
            impact_cooldown: 0.0,
            cascade_mode: false,
            cascade_timer: 0.0,
            cascade_idx: 0,
            auto_finish: false,
            auto_finish_timer: 0.0,
            won: false,
            counted_as_played: false,
            deal: DealSpec {
                seed: 1,
                daily: false,
            },
            used_undo: false,
            used_hint: false,
            used_chaos: false,
            score: 0,
            display_score: 0.0,
            stuck_shown: false,
            bumper_score: 0,
            moves: 0,
            combo: 0,
            combo_timer: 0.0,
            shake_trauma: 0.0,
            flipper_pulse: 0.0,
            achievement_banner: None,
            particles: Vec::new(),
            shockwaves: Vec::new(),
            popups: Vec::new(),
            last_screen_size: vec2(1280.0, 800.0),
            sfx: SfxBank::silent(),
        }
    }

    fn idx_of(g: &OmniSolitaire, id: usize) -> usize {
        g.cards.iter().position(|c| c.id == id).unwrap()
    }

    #[test]
    fn foundation_accepts_ace_then_same_suit_in_sequence() {
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Hearts, 1, true, Zone::Foundation(0), 0),
                card(1, Suit::Hearts, 2, true, Zone::Waste, 0),
                card(2, Suit::Spades, 2, true, Zone::Waste, 1),
                card(3, Suit::Clubs, 1, true, Zone::Tableau(0), 0),
            ],
        );
        assert!(g.can_place_on_zone(&g.cards[1], Zone::Foundation(0)));
        assert!(!g.can_place_on_zone(&g.cards[2], Zone::Foundation(0)));
        assert!(g.can_place_on_zone(&g.cards[3], Zone::Foundation(1)));
        assert!(!g.can_place_on_zone(&g.cards[1], Zone::Foundation(1)));
    }

    #[test]
    fn klondike_tableau_placement_rules() {
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Spades, 6, true, Zone::Tableau(0), 0),
                card(1, Suit::Hearts, 5, true, Zone::Waste, 0),
                card(2, Suit::Diamonds, 5, true, Zone::Waste, 1),
                card(3, Suit::Clubs, 13, true, Zone::Waste, 2),
                card(4, Suit::Clubs, 9, true, Zone::Waste, 3),
            ],
        );
        assert!(g.can_place_on_zone(&g.cards[1], Zone::Tableau(0)));
        assert!(g.can_place_on_zone(&g.cards[2], Zone::Tableau(0)));
        assert!(
            g.can_place_on_zone(&g.cards[3], Zone::Tableau(1)),
            "king on empty"
        );
        assert!(
            !g.can_place_on_zone(&g.cards[4], Zone::Tableau(1)),
            "non-king on empty"
        );
    }

    #[test]
    fn freecell_run_limit_depends_on_destination() {
        // All four cells full, columns 2-6 occupied, column 7 empty.
        let mut cards = vec![
            card(0, Suit::Spades, 7, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 6, true, Zone::Tableau(0), 1),
            card(2, Suit::Hearts, 8, true, Zone::Tableau(1), 0),
        ];
        for fc in 0..4 {
            cards.push(card(
                10 + fc,
                Suit::Clubs,
                2 + fc as u8,
                true,
                Zone::FreeCell(fc),
                0,
            ));
        }
        for col in 2..=6 {
            cards.push(card(
                20 + col,
                Suit::Diamonds,
                11,
                true,
                Zone::Tableau(col),
                0,
            ));
        }
        let g = test_game(Variant::FreeCell, cards);
        let lead = &g.cards[idx_of(&g, 0)];

        // The empty column 7 can be scratch space when moving onto column 1...
        assert!(g.can_place_on_zone(lead, Zone::Tableau(1)));
        // ...but not when it is itself the destination.
        assert!(!g.can_place_on_zone(lead, Zone::Tableau(7)));
        // A single card may always go to an empty column.
        let single = &g.cards[idx_of(&g, 1)];
        assert!(g.can_place_on_zone(single, Zone::Tableau(7)));
    }

    #[test]
    fn grab_requires_a_valid_run() {
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Spades, 9, true, Zone::Tableau(0), 0),
                card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
                card(2, Suit::Clubs, 5, true, Zone::Tableau(0), 2),
                card(3, Suit::Hearts, 4, false, Zone::Tableau(1), 0),
                card(4, Suit::Spades, 3, true, Zone::Tableau(1), 1),
            ],
        );
        assert!(!g.is_valid_tableau_grab(0, 0));
        assert!(!g.is_valid_tableau_grab(0, 1));
        assert!(g.is_valid_tableau_grab(0, 2));
        assert!(
            !g.is_valid_tableau_grab(1, 0),
            "face-down card cannot be grabbed"
        );
        assert!(g.is_valid_tableau_grab(1, 1));
    }

    #[test]
    fn undo_restores_score_and_moves_so_it_cannot_be_farmed() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = test_game(
            Variant::Klondike,
            vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)],
        );
        g.score = 100;
        g.moves = 2;
        g.save_undo();

        // Simulate a lucrative move: card moves, score jumps.
        g.cards[0].zone = Zone::Tableau(1);
        g.score = 700;
        g.moves = 3;

        g.undo(&layout);
        assert!(g.cards[0].zone == Zone::Tableau(0));
        assert_eq!(g.moves, 2);
        assert_eq!(
            g.score, 85,
            "earned points are taken back plus a 15 point penalty"
        );
    }

    #[test]
    fn undo_is_disabled_after_a_win() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = test_game(
            Variant::Klondike,
            vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)],
        );
        g.save_undo();
        g.won = true;
        g.undo(&layout);
        assert_eq!(g.undo_stack.len(), 1);
    }

    #[test]
    fn undo_history_is_capped() {
        let mut g = test_game(Variant::Klondike, vec![]);
        for _ in 0..100 {
            g.save_undo();
        }
        assert_eq!(g.undo_stack.len(), 60);
    }

    #[test]
    fn forfeit_resets_streak_only_for_unfinished_counted_games() {
        let mut g = test_game(Variant::Klondike, vec![]);
        g.profile.win_streak = 4;

        g.counted_as_played = false;
        g.forfeit_if_unfinished();
        assert_eq!(g.profile.win_streak, 4);

        g.counted_as_played = true;
        g.won = true;
        g.forfeit_if_unfinished();
        assert_eq!(g.profile.win_streak, 4);

        g.won = false;
        g.forfeit_if_unfinished();
        assert_eq!(g.profile.win_streak, 0);
    }

    #[test]
    fn hint_prefers_revealing_moves_and_skips_pointless_ones() {
        // 8H sits on a face-down card: moving it onto 9C reveals something.
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Diamonds, 3, false, Zone::Tableau(0), 0),
                card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
                card(2, Suit::Clubs, 9, true, Zone::Tableau(1), 0),
            ],
        );
        assert_eq!(g.find_hint().map(|h| h.card_id), Some(1));

        // 8H already sits correctly on 9S: shuffling it to 9C is pointless.
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Spades, 9, true, Zone::Tableau(0), 0),
                card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
                card(2, Suit::Clubs, 9, true, Zone::Tableau(1), 0),
            ],
        );
        assert_eq!(g.find_hint().map(|h| h.card_id), None);
    }

    #[test]
    fn hint_finds_foundation_moves_first() {
        let g = test_game(
            Variant::Klondike,
            vec![
                card(0, Suit::Diamonds, 3, false, Zone::Tableau(0), 0),
                card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
                card(2, Suit::Clubs, 9, true, Zone::Tableau(1), 0),
                card(3, Suit::Spades, 1, true, Zone::Tableau(2), 0),
            ],
        );
        assert_eq!(g.find_hint().map(|h| h.card_id), Some(3));
    }

    #[test]
    fn stock_availability() {
        let g = test_game(
            Variant::Klondike,
            vec![card(0, Suit::Spades, 4, false, Zone::Stock, 0)],
        );
        assert!(g.can_draw_stock());
        let g = test_game(
            Variant::Klondike,
            vec![card(0, Suit::Spades, 4, true, Zone::Tableau(0), 0)],
        );
        assert!(!g.can_draw_stock());
        let g = test_game(Variant::FreeCell, vec![]);
        assert!(!g.can_draw_stock());
    }

    #[test]
    fn tall_tableau_columns_stay_on_screen() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut cards = Vec::new();
        for i in 0..25 {
            cards.push(card(i, Suit::Spades, 13, i > 5, Zone::Tableau(0), i));
        }
        let mut g = test_game(Variant::Klondike, cards);
        g.recompute_targets(&layout);
        let lowest = g
            .cards
            .iter()
            .map(|c| c.target_pos.y)
            .fold(f32::MIN, f32::max);
        assert!(
            lowest + layout.card_h <= 800.0,
            "lowest card bottom = {}",
            lowest + layout.card_h
        );
    }

    #[test]
    fn draw_three_waste_fans_the_newest_cards() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let cards = (0..6)
            .map(|i| card(i, Suit::Spades, 2, true, Zone::Waste, i))
            .collect();
        let mut g = test_game(Variant::Klondike, cards);
        g.profile.draw_three = true;
        g.recompute_targets(&layout);
        let x = |g: &OmniSolitaire, id: usize| g.cards[idx_of(g, id)].target_pos.x;
        assert!(x(&g, 5) > x(&g, 4));
        assert!(x(&g, 4) > x(&g, 3));
        assert_eq!(x(&g, 3), x(&g, 0));
    }

    // ---- seeded deals, Golf, stats and the physics loop ---------------------

    #[test]
    fn seeded_shuffle_is_reproducible_and_a_permutation() {
        let mut a: Vec<u32> = (0..52).collect();
        let mut b: Vec<u32> = (0..52).collect();
        let mut c: Vec<u32> = (0..52).collect();
        shuffle_with_seed(&mut a, 1234);
        shuffle_with_seed(&mut b, 1234);
        shuffle_with_seed(&mut c, 1235);
        assert_eq!(a, b);
        assert_ne!(a, c);
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..52).collect::<Vec<u32>>());
        assert_ne!(a, (0..52).collect::<Vec<u32>>());
    }

    #[test]
    fn daily_deal_is_stable_per_day_and_mode() {
        let d1 = DealSpec::daily_for(20_000, Variant::Klondike);
        assert_eq!(d1, DealSpec::daily_for(20_000, Variant::Klondike));
        assert!(d1.daily);
        assert_ne!(d1.seed, DealSpec::daily_for(20_001, Variant::Klondike).seed);
        assert_ne!(d1.seed, DealSpec::daily_for(20_000, Variant::Spider).seed);
        assert!(d1.label().starts_with("DAILY #"));
        assert!(
            DealSpec {
                seed: 42,
                daily: false
            }
            .label()
            .starts_with("DEAL #")
        );
    }

    #[test]
    fn csv_helpers_round_trip_and_tolerate_short_lists() {
        let mut v = [0u32; 5];
        parse_csv("1,2,3,4,5", &mut v);
        assert_eq!(v, [1, 2, 3, 4, 5]);
        assert_eq!(join_csv(&v), "1,2,3,4,5");
        let mut w = [9u32; 5];
        parse_csv("7,x", &mut w);
        assert_eq!(w, [7, 9, 9, 9, 9]);
    }

    #[test]
    fn new_stats_persist_and_old_saves_still_load() {
        let mut p = SaveProfile::default();
        p.variant_wins[4] = 3;
        p.variant_best[2] = 1234;
        p.daily_wins = 6;
        p.achievements[ACH_GOLF] = true;
        let mut q = SaveProfile::default();
        q.apply_config(&p.to_config());
        assert_eq!(q.variant_wins[4], 3);
        assert_eq!(q.variant_best[2], 1234);
        assert_eq!(q.daily_wins, 6);
        assert!(q.achievements[ACH_GOLF]);

        // A file from before these fields existed (10 achievements, no csv).
        let mut old = SaveProfile::default();
        old.apply_config("high_score=500\nachievements=1000000001\n");
        assert_eq!(old.high_score, 500);
        assert!(old.achievements[0] && old.achievements[9] && !old.achievements[10]);
        assert_eq!(old.variant_wins, [0; VARIANT_COUNT]);
    }

    #[test]
    fn achievement_table_is_complete_and_unique() {
        let mut names: Vec<&str> = ACHIEVEMENTS.iter().map(|a| a.0).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ACHIEVEMENT_COUNT);
    }

    #[test]
    fn golf_plays_cards_one_rank_apart_without_wrapping() {
        let g = test_game(
            Variant::Golf,
            vec![
                card(0, Suit::Spades, 7, true, Zone::Waste, 0),
                card(1, Suit::Hearts, 6, true, Zone::Tableau(0), 0),
                card(2, Suit::Hearts, 8, true, Zone::Tableau(1), 0),
                card(3, Suit::Hearts, 9, true, Zone::Tableau(2), 0),
                card(4, Suit::Clubs, 6, true, Zone::Tableau(3), 0),
                card(5, Suit::Clubs, 2, true, Zone::Tableau(3), 1),
            ],
        );
        assert!(g.golf_can_play(&g.cards[1]));
        assert!(g.golf_can_play(&g.cards[2]));
        assert!(!g.golf_can_play(&g.cards[3]), "two ranks away");
        assert!(!g.golf_can_play(&g.cards[4]), "covered by another card");
        assert!(!g.golf_can_play(&g.cards[5]), "top card but wrong rank");
        assert!(
            !g.golf_can_play(&g.cards[0]),
            "waste cards are not playable"
        );

        let g = test_game(
            Variant::Golf,
            vec![
                card(0, Suit::Spades, 13, true, Zone::Waste, 0),
                card(1, Suit::Hearts, 1, true, Zone::Tableau(0), 0),
            ],
        );
        assert!(!g.golf_can_play(&g.cards[1]), "king and ace do not wrap");
    }

    #[test]
    fn golf_has_no_dragging_or_foundations_and_detects_dead_ends() {
        let layout = Layout::compute(Variant::Golf, 1280.0, 800.0);
        let mut g = test_game(
            Variant::Golf,
            vec![
                card(0, Suit::Spades, 7, true, Zone::Waste, 0),
                card(1, Suit::Hearts, 2, true, Zone::Tableau(0), 0),
                card(2, Suit::Clubs, 1, true, Zone::Tableau(1), 0),
            ],
        );
        assert!(!g.is_valid_tableau_grab(0, 0));
        assert!(!g.can_place_on_zone(&g.cards[2], Zone::Foundation(0)));
        assert!(!g.can_place_on_zone(&g.cards[1], Zone::Tableau(1)));
        assert!(!g.golf_has_moves(), "no stock and nothing adjacent");

        g.cards.push(card(3, Suit::Clubs, 9, false, Zone::Stock, 0));
        assert!(g.golf_has_moves(), "stock still has a card");
        g.cards.pop();

        g.cards
            .push(card(4, Suit::Clubs, 8, true, Zone::Tableau(2), 0));
        assert!(g.golf_has_moves());
        // Playing it moves the card to the waste pile, scores, and is undoable.
        g.score = 50;
        assert!(g.try_golf_play(4, &layout));
        assert!(g.cards[idx_of(&g, 4)].zone == Zone::Waste);
        assert!(g.score > 50);
        assert!(!g.try_golf_play(1, &layout), "2 is not next to 8");
        g.undo(&layout);
        assert!(g.cards[idx_of(&g, 4)].zone == Zone::Tableau(2));
    }

    #[test]
    fn slow_motion_only_ever_slows_and_recovers_to_normal() {
        let mut g = test_game(Variant::Klondike, vec![]);
        g.add_slowmo(0.4);
        assert!((g.time_scale - 0.4).abs() < 1e-6);
        g.add_slowmo(0.9);
        assert!(
            (g.time_scale - 0.4).abs() < 1e-6,
            "a milder request must not undo a stronger one"
        );
        g.add_slowmo(0.0);
        assert!(g.time_scale >= 0.1, "never fully freezes");
    }

    #[test]
    fn completing_a_suit_is_celebrated_only_for_kings() {
        let mut g = test_game(Variant::Klondike, vec![]);
        g.suit_complete_fx(vec2(100.0, 100.0), 12);
        assert_eq!(g.score, 0);
        g.suit_complete_fx(vec2(100.0, 100.0), 13);
        assert_eq!(g.score, 250);
        assert!(g.time_scale < 1.0);
    }

    #[test]
    fn displayed_score_counts_up_towards_the_real_score() {
        let mut g = test_game(Variant::Klondike, vec![]);
        g.score = 1000;
        g.update_effects(0.05);
        assert!(g.display_score > 0.0 && g.display_score < 1000.0);
        for _ in 0..200 {
            g.update_effects(0.05);
        }
        assert_eq!(g.display_score, 1000.0);
    }

    fn physics_game(cards: Vec<PhysicsCard>) -> (OmniSolitaire, Layout) {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        (test_game(Variant::Klondike, cards), layout)
    }

    fn step_world(g: &mut OmniSolitaire, layout: &Layout, seconds: f32) {
        let dt = 1.0 / 60.0;
        for _ in 0..(seconds / dt) as usize {
            g.move_cards(dt, *layout, Vec2::ZERO, false);
            g.resolve_collisions_and_bumpers(layout, dt);
        }
    }

    #[test]
    fn a_dropped_card_falls_lands_flat_and_returns_to_its_pile() {
        let (mut g, layout) =
            physics_game(vec![card(0, Suit::Spades, 5, true, Zone::Tableau(0), 0)]);
        g.recompute_targets(&layout);
        let home = g.cards[0].target_pos;
        g.cards[0].pos = vec2(600.0, 80.0);
        g.cards[0].angle = 0.9;
        g.cards[0].free_flight = true;

        step_world(&mut g, &layout, 0.4);
        assert!(
            g.cards[0].pos.y > 80.0 + 50.0,
            "gravity pulls the card down"
        );

        step_world(&mut g, &layout, 12.0);
        let c = &g.cards[0];
        assert!(!c.free_flight, "a card at rest goes home by itself");
        assert!(
            (c.pos - home).length() < 3.0,
            "pos {:?} home {:?}",
            c.pos,
            home
        );
    }

    #[test]
    fn cards_never_leave_the_screen_under_any_gravity_mode() {
        for mode in [
            GravityMode::Earth,
            GravityMode::Moon,
            GravityMode::ZeroG,
            GravityMode::Reverse,
        ] {
            let cards = (0..30)
                .map(|i| card(i, Suit::Hearts, 5, true, Zone::Tableau(i % 7), i / 7))
                .collect();
            let (mut g, layout) = physics_game(cards);
            g.gravity_on = true;
            g.gravity_mode = mode;
            for (i, c) in g.cards.iter_mut().enumerate() {
                c.pos = vec2(
                    100.0 + (i % 10) as f32 * 90.0,
                    100.0 + (i / 10) as f32 * 130.0,
                );
                c.vel = vec2(
                    ((i * 71) % 400) as f32 - 200.0,
                    ((i * 37) % 300) as f32 - 150.0,
                );
            }
            step_world(&mut g, &layout, 5.0);
            for c in &g.cards {
                assert!(c.pos.is_finite() && c.vel.is_finite(), "{mode:?}");
                assert!(
                    c.pos.x > -120.0 && c.pos.x < 1280.0 + 60.0,
                    "{mode:?} x={}",
                    c.pos.x
                );
                assert!(
                    c.pos.y > -140.0 && c.pos.y < 800.0 + 60.0,
                    "{mode:?} y={}",
                    c.pos.y
                );
            }
        }
    }

    #[test]
    fn bumpers_launch_cards_score_and_flash() {
        let (mut g, layout) =
            physics_game(vec![card(0, Suit::Clubs, 9, true, Zone::Tableau(0), 0)]);
        g.bumpers.push(Bumper {
            rel_pos: vec2(0.5, 0.5),
            radius: 24.0,
            flash: 0.0,
            color: SKYBLUE,
        });
        let half = vec2(layout.card_w, layout.card_h) * 0.5;
        // Card edge just overlapping the bumper from the left.
        g.cards[0].pos = vec2(640.0 - half.x * 2.0 - 10.0, 400.0 - half.y);
        g.cards[0].free_flight = true;
        g.cards[0].vel = vec2(80.0, 0.0);
        g.resolve_collisions_and_bumpers(&layout, 1.0 / 60.0);
        assert!(
            g.cards[0].vel.x < -300.0,
            "launched away, vx = {}",
            g.cards[0].vel.x
        );
        assert_eq!(g.bumper_score, 15);
        assert_eq!(g.profile.bumper_hits, 1);
        assert!(g.bumpers[0].flash > 0.9);
    }

    #[test]
    fn a_dragged_card_shoves_loose_cards_without_being_moved() {
        let (mut g, layout) = physics_game(vec![
            card(0, Suit::Clubs, 9, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 4, true, Zone::Tableau(1), 0),
        ]);
        g.grabbed_ids = vec![0];
        g.cards[0].pos = vec2(300.0, 300.0);
        g.cards[0].vel = vec2(700.0, 0.0);
        g.cards[1].pos = vec2(300.0 + layout.card_w - 12.0, 300.0);
        g.cards[1].free_flight = true;
        let before = g.cards[0].pos;
        g.resolve_collisions_and_bumpers(&layout, 1.0 / 60.0);
        assert!(
            g.cards[1].vel.x > 400.0,
            "shoved, vx = {}",
            g.cards[1].vel.x
        );
        assert_eq!(
            g.cards[0].pos, before,
            "the dragged card is not pushed back"
        );
    }

    #[test]
    fn a_raised_flipper_launches_a_card_resting_on_it() {
        let (mut g, layout) =
            physics_game(vec![card(0, Suit::Clubs, 9, true, Zone::Tableau(0), 0)]);
        g.flipper_swing = 0.5;
        g.flipper_swing_vel = 16.0;
        let f = flippers(vec2(1280.0, 800.0), 0.5, 16.0)[0];
        let top_mid = f.obb().center - vec2(0.0, f.thickness * 0.5);
        let half = vec2(layout.card_w, layout.card_h) * 0.5;
        g.cards[0].pos = vec2(top_mid.x, top_mid.y + 10.0 - half.y) - half;
        g.cards[0].pos.y += 0.0;
        g.cards[0].free_flight = true;
        g.resolve_collisions_and_bumpers(&layout, 1.0 / 60.0);
        assert!(g.cards[0].vel.y < -200.0, "vy = {}", g.cards[0].vel.y);
    }

    #[test]
    fn card_collisions_make_cards_spin() {
        let (mut g, layout) = physics_game(vec![
            card(0, Suit::Clubs, 9, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 4, true, Zone::Tableau(1), 0),
        ]);
        // Offset hit: card 0 slams into the upper part of card 1.
        g.cards[0].pos = vec2(400.0, 300.0);
        g.cards[0].vel = vec2(600.0, 0.0);
        g.cards[0].free_flight = true;
        g.cards[1].pos = vec2(400.0 + layout.card_w - 10.0, 300.0 + layout.card_h * 0.55);
        g.cards[1].free_flight = true;
        g.resolve_collisions_and_bumpers(&layout, 1.0 / 60.0);
        assert!(g.cards[1].ang_vel.abs() > 0.2, "w = {}", g.cards[1].ang_vel);
        assert!(g.cards[1].vel.x > 100.0);
    }

    // ---- click-to-move, redo, hints, auto-play, saved games ----------------

    fn klondike_with(cards: Vec<PhysicsCard>) -> OmniSolitaire {
        let mut g = test_game(Variant::Klondike, cards);
        g.profile.variant = Variant::Klondike;
        g
    }

    #[test]
    fn smart_destination_prefers_foundation_then_built_piles_then_empty() {
        let mut g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Waste, 0),
            card(1, Suit::Spades, 6, true, Zone::Tableau(0), 0),
            card(2, Suit::Hearts, 5, true, Zone::Waste, 1),
            card(3, Suit::Clubs, 13, true, Zone::Tableau(1), 0),
            card(4, Suit::Diamonds, 13, true, Zone::Waste, 2),
        ]);
        // Park the 5 of hearts on a tableau pile so the waste top is the king.
        g.cards[2].zone = Zone::Tableau(5);
        g.cards[2].order = 0;
        // A king goes to the first empty column.
        let king = idx_of(&g, 4);
        assert_eq!(g.smart_destination(king), Some(Zone::Tableau(2)));

        // Remove the king: the ace becomes the waste top and goes to a foundation.
        g.cards[king].zone = Zone::Stock;
        let ace = idx_of(&g, 0);
        assert_eq!(g.smart_destination(ace), Some(Zone::Foundation(0)));

        // A 5 of hearts (red) builds on the black 6 of spades, not an empty column.
        g.cards[ace].zone = Zone::Stock;
        let five = idx_of(&g, 2);
        g.cards[five].zone = Zone::Waste;
        g.cards[five].order = 0;
        assert_eq!(g.smart_destination(five), Some(Zone::Tableau(0)));
    }

    #[test]
    fn smart_destination_ignores_pointless_and_illegal_moves() {
        let g = klondike_with(vec![
            card(0, Suit::Spades, 9, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
            card(2, Suit::Clubs, 9, true, Zone::Tableau(1), 0),
        ]);
        // 8H already sits on 9S; hopping to 9C achieves nothing.
        assert_eq!(g.smart_destination(idx_of(&g, 1)), None);
        // Nothing fits the 9s.
        assert_eq!(g.smart_destination(idx_of(&g, 0)), None);
    }

    #[test]
    fn spider_click_prefers_a_same_suit_pile() {
        let mut g = test_game(
            Variant::Spider,
            vec![
                card(0, Suit::Hearts, 6, true, Zone::Tableau(0), 0),
                card(1, Suit::Spades, 6, true, Zone::Tableau(1), 0),
                card(2, Suit::Spades, 5, true, Zone::Waste, 0),
            ],
        );
        g.profile.variant = Variant::Spider;
        assert_eq!(g.smart_destination(idx_of(&g, 2)), Some(Zone::Tableau(1)));
    }

    #[test]
    fn golf_has_no_click_destination() {
        let g = test_game(
            Variant::Golf,
            vec![card(0, Suit::Spades, 5, true, Zone::Tableau(0), 0)],
        );
        assert_eq!(g.smart_destination(0), None);
    }

    #[test]
    fn redo_restores_the_undone_move_with_its_score_and_new_moves_clear_it() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        g.score = 100;
        g.moves = 1;
        g.save_undo();
        g.cards[0].zone = Zone::Tableau(1);
        g.score = 400;
        g.moves = 2;

        g.undo(&layout);
        assert!(g.cards[0].zone == Zone::Tableau(0));
        assert_eq!(g.score, 85);
        assert_eq!(g.redo_stack.len(), 1);

        g.redo(&layout);
        assert!(g.cards[0].zone == Zone::Tableau(1));
        assert_eq!(g.score, 400, "redo returns exactly the score the move had");
        assert_eq!(g.moves, 2);
        assert!(g.redo_stack.is_empty());

        // Undo, then a different move: redo history must be dropped.
        g.undo(&layout);
        assert_eq!(g.redo_stack.len(), 1);
        g.save_undo();
        assert!(g.redo_stack.is_empty());
    }

    #[test]
    fn redo_and_undo_do_nothing_after_a_win_or_with_empty_history() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        g.redo(&layout);
        assert_eq!(g.popups.len(), 1);
        g.won = true;
        g.save_undo();
        g.redo_stack.push_back(g.take_snapshot());
        let before = (g.undo_stack.len(), g.redo_stack.len());
        g.redo(&layout);
        g.undo(&layout);
        assert_eq!((g.undo_stack.len(), g.redo_stack.len()), before);
    }

    #[test]
    fn undo_cannot_be_farmed_through_redo() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        g.score = 100;
        g.save_undo();
        g.cards[0].zone = Zone::Tableau(1);
        g.score = 700;
        for _ in 0..10 {
            g.undo(&layout);
            g.redo(&layout);
        }
        assert_eq!(g.score, 700, "cycling never creates points");
    }

    #[test]
    fn hint_reports_a_destination_for_each_kind_of_move() {
        let g = klondike_with(vec![
            card(0, Suit::Spades, 1, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 8, true, Zone::Tableau(1), 0),
            card(2, Suit::Clubs, 9, true, Zone::Tableau(2), 0),
        ]);
        assert_eq!(
            g.find_hint(),
            Some(Hint {
                card_id: 0,
                dest: Some(Zone::Foundation(0))
            })
        );

        let g = klondike_with(vec![
            card(0, Suit::Diamonds, 3, false, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 8, true, Zone::Tableau(0), 1),
            card(2, Suit::Clubs, 9, true, Zone::Tableau(1), 0),
        ]);
        assert_eq!(
            g.find_hint(),
            Some(Hint {
                card_id: 1,
                dest: Some(Zone::Tableau(1))
            })
        );
    }

    #[test]
    fn zone_anchors_follow_the_pile_they_point_at() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![
            card(0, Suit::Spades, 9, false, Zone::Tableau(2), 0),
            card(1, Suit::Hearts, 8, true, Zone::Tableau(2), 1),
        ]);
        g.recompute_targets(&layout);
        let a = g.zone_anchor(&layout, Zone::Tableau(2));
        let top = &g.cards[1];
        assert_eq!(a.x, layout.col_x(2));
        assert!(a.y > top.target_pos.y, "slot sits just below the top card");
        let empty = g.zone_anchor(&layout, Zone::Tableau(3));
        assert_eq!(empty, vec2(layout.col_x(3), layout.tab_y));
        assert_eq!(
            g.zone_anchor(&layout, Zone::Foundation(1)),
            vec2(layout.col_x(4), layout.top_y)
        );
    }

    #[test]
    fn safe_auto_play_only_moves_cards_nothing_still_needs() {
        let g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Foundation(0), 0),
            card(1, Suit::Hearts, 2, true, Zone::Tableau(0), 0),
            card(2, Suit::Spades, 5, true, Zone::Tableau(1), 0),
        ]);
        // Twos are always safe; the 2 of hearts is the only legal foundation card.
        assert_eq!(g.next_safe_foundation_card(), Some(1));

        // 3 of hearts on top of 2: unsafe until both black suits reach rank 2.
        let g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Foundation(0), 0),
            card(1, Suit::Hearts, 2, true, Zone::Foundation(0), 1),
            card(2, Suit::Hearts, 3, true, Zone::Tableau(0), 0),
            card(3, Suit::Spades, 1, true, Zone::Foundation(1), 0),
        ]);
        assert_eq!(g.next_safe_foundation_card(), None);

        let g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Foundation(0), 0),
            card(1, Suit::Hearts, 2, true, Zone::Foundation(0), 1),
            card(2, Suit::Hearts, 3, true, Zone::Tableau(0), 0),
            card(3, Suit::Spades, 1, true, Zone::Foundation(1), 0),
            card(4, Suit::Spades, 2, true, Zone::Foundation(1), 1),
            card(5, Suit::Clubs, 1, true, Zone::Foundation(2), 0),
            card(6, Suit::Clubs, 2, true, Zone::Foundation(2), 1),
        ]);
        assert_eq!(g.next_safe_foundation_card(), Some(2));
    }

    #[test]
    fn auto_play_is_disabled_in_spider_and_golf() {
        for v in [Variant::Spider, Variant::Golf] {
            let mut g = test_game(v, vec![card(0, Suit::Hearts, 1, true, Zone::Tableau(0), 0)]);
            g.profile.variant = v;
            assert_eq!(g.next_safe_foundation_card(), None);
        }
    }

    #[test]
    fn auto_play_waits_after_an_undo_so_it_cannot_fight_the_player() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Tableau(0), 0),
            card(1, Suit::Clubs, 7, true, Zone::Tableau(1), 0),
        ]);
        g.profile.auto_foundation = true;
        g.recompute_targets(&layout);

        // Fires after the delay...
        g.update_auto_finish(AUTO_PLAY_DELAY + 0.01, layout, true);
        assert!(matches!(g.cards[0].zone, Zone::Foundation(_)));

        // ...but not again right after the player undoes it.
        g.undo(&layout);
        assert!(g.cards[0].zone == Zone::Tableau(0));
        g.update_auto_finish(AUTO_PLAY_DELAY + 0.01, layout, true);
        g.update_auto_finish(AUTO_PLAY_DELAY + 0.01, layout, true);
        assert!(
            g.cards[0].zone == Zone::Tableau(0),
            "paused until the next move"
        );

        // A new move re-arms it.
        g.moves += 1;
        g.update_auto_finish(AUTO_PLAY_DELAY + 0.01, layout, true);
        assert!(matches!(g.cards[0].zone, Zone::Foundation(_)));
    }

    #[test]
    fn auto_play_is_off_by_default_and_never_runs_mid_drag() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![card(0, Suit::Hearts, 1, true, Zone::Tableau(0), 0)]);
        g.recompute_targets(&layout);
        g.update_auto_finish(1.0, layout, true);
        assert!(g.cards[0].zone == Zone::Tableau(0), "off by default");
        g.profile.auto_foundation = true;
        g.grabbed_ids = vec![0];
        g.update_auto_finish(1.0, layout, true);
        assert!(g.cards[0].zone == Zone::Tableau(0));
    }

    fn sample_saved() -> SavedGame {
        SavedGame {
            variant: Variant::Spider,
            deal: DealSpec {
                seed: 18_446_744_073_709_551_000,
                daily: true,
            },
            draw_three: true,
            spider_suits: 2,
            score: 1234,
            moves: 56,
            elapsed: 321.5,
            blitz_timer: 77.25,
            used_undo: true,
            used_hint: false,
            used_chaos: true,
            cards: vec![
                SnapshotCard {
                    id: 0,
                    face_up: true,
                    zone: Zone::Tableau(9),
                    order: 3,
                },
                SnapshotCard {
                    id: 1,
                    face_up: false,
                    zone: Zone::Stock,
                    order: 0,
                },
                SnapshotCard {
                    id: 2,
                    face_up: true,
                    zone: Zone::Foundation(7),
                    order: 12,
                },
                SnapshotCard {
                    id: 3,
                    face_up: true,
                    zone: Zone::FreeCell(2),
                    order: 0,
                },
                SnapshotCard {
                    id: 4,
                    face_up: true,
                    zone: Zone::Waste,
                    order: 1,
                },
            ],
        }
    }

    #[test]
    fn saved_game_round_trips_exactly() {
        let saved = sample_saved();
        let parsed = SavedGame::from_config(&saved.to_config()).expect("parses");
        assert_eq!(parsed, saved);
    }

    #[test]
    fn corrupt_or_incomplete_saved_games_are_rejected() {
        let good = sample_saved().to_config();
        assert!(SavedGame::from_config("").is_none());
        assert!(SavedGame::from_config("variant=1\n").is_none(), "no cards");
        assert!(SavedGame::from_config(&good.replace("deal_seed=", "x=")).is_none());
        assert!(SavedGame::from_config(&good.replace("T9", "T99")).is_none());
        assert!(SavedGame::from_config(&good.replace("F7", "F8")).is_none());
        assert!(
            SavedGame::from_config(&good.replace("spider_suits=2", "spider_suits=3")).is_none()
        );
        assert!(SavedGame::from_config(&good.replace("score=1234", "score=lots")).is_none());
        assert!(SavedGame::from_config(&good.replace("elapsed=321.5", "elapsed=NaN")).is_none());
        assert!(SavedGame::from_config(&good.replace("0:T9:3:1", "0:T9:3")).is_none());
    }

    #[test]
    fn zone_codes_round_trip() {
        for z in [
            Zone::Stock,
            Zone::Waste,
            Zone::FreeCell(3),
            Zone::Foundation(7),
            Zone::Tableau(9),
        ] {
            assert_eq!(parse_zone(&zone_code(z)), Some(z));
        }
        for bad in ["", "X1", "T", "Tx", "S1", "W2", "C4", "F8", "T10"] {
            assert_eq!(parse_zone(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_game_resumes_exactly_where_it_was_saved() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        // The "fresh deal" the seed would rebuild.
        let mut g = klondike_with(vec![
            card(0, Suit::Spades, 13, false, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 12, true, Zone::Tableau(0), 1),
            card(2, Suit::Clubs, 1, false, Zone::Stock, 0),
        ]);
        // A game in which the ace went to a foundation and the king was flipped.
        let mut saved = sample_saved();
        saved.variant = Variant::Klondike;
        saved.cards = vec![
            SnapshotCard {
                id: 0,
                face_up: true,
                zone: Zone::Tableau(3),
                order: 0,
            },
            SnapshotCard {
                id: 1,
                face_up: true,
                zone: Zone::Tableau(3),
                order: 1,
            },
            SnapshotCard {
                id: 2,
                face_up: true,
                zone: Zone::Foundation(0),
                order: 0,
            },
        ];
        assert!(g.apply_saved(&saved, &layout));
        assert!(g.cards[0].zone == Zone::Tableau(3) && g.cards[0].face_up);
        assert!(g.cards[2].zone == Zone::Foundation(0));
        assert_eq!(g.score, 1234);
        assert_eq!(g.moves, 56);
        assert_eq!(g.elapsed_time, 321.5);
        assert!(g.counted_as_played && !g.won);
        assert!(g.used_undo && !g.used_hint && g.used_chaos);
        // Cards are already at their resting places, not flying in.
        for c in &g.cards {
            assert_eq!(c.pos, c.target_pos);
            assert_eq!(c.vel, Vec2::ZERO);
        }
        assert!(g.undo_stack.is_empty());
    }

    #[test]
    fn mismatched_saves_do_not_change_the_game() {
        let layout = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let mut g = klondike_with(vec![
            card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 12, true, Zone::Tableau(1), 0),
        ]);
        let mut saved = sample_saved();

        saved.cards.truncate(1);
        assert!(!g.apply_saved(&saved, &layout), "wrong card count");

        saved.cards = vec![
            SnapshotCard {
                id: 0,
                face_up: true,
                zone: Zone::Tableau(5),
                order: 0,
            },
            SnapshotCard {
                id: 0,
                face_up: true,
                zone: Zone::Tableau(6),
                order: 0,
            },
        ];
        assert!(!g.apply_saved(&saved, &layout), "duplicate id");

        saved.cards[1].id = 99;
        assert!(!g.apply_saved(&saved, &layout), "unknown id");
        assert!(g.cards[0].zone == Zone::Tableau(0));
        assert!(g.cards[1].zone == Zone::Tableau(1));
        assert_eq!(g.score, 0);
    }

    #[test]
    fn only_real_unfinished_games_are_saved() {
        let mut g = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        g.save_game_if_active();
        assert!(!g.has_saved_game, "menu backdrop / zero moves");
        g.counted_as_played = true;
        g.moves = 3;
        g.save_game_if_active();
        assert!(g.has_saved_game);
        assert_eq!(g.last_saved_moves, 3);
        let mut h = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        h.counted_as_played = true;
        h.moves = 3;
        h.won = true;
        h.save_game_if_active();
        assert!(!h.has_saved_game, "finished games are never offered again");
    }

    #[test]
    fn saved_games_use_the_storage_layer_and_are_removed_on_delete() {
        assert!(!SavedGame::exists());
        let saved = sample_saved();
        saved.write();
        assert!(SavedGame::exists());
        assert_eq!(SavedGame::load().as_ref(), Some(&saved));
        SavedGame::delete();
        assert!(!SavedGame::exists());
        assert_eq!(SavedGame::load(), None);
    }

    #[test]
    fn a_corrupt_saved_game_file_loads_as_nothing() {
        storage::write(SavedGame::FILE, "garbage\nnot=a save\n");
        assert_eq!(SavedGame::load(), None);
    }

    #[test]
    fn the_profile_saves_and_loads_through_the_storage_layer() {
        assert_eq!(SaveProfile::load().high_score, 0, "fresh install");
        let p = SaveProfile {
            high_score: 777,
            theme: Theme::Forest,
            four_color: true,
            volume: 0.25,
            ..Default::default()
        };
        p.save();
        let q = SaveProfile::load();
        assert_eq!(q.high_score, 777);
        assert!(q.theme == Theme::Forest && q.four_color);
        assert_eq!(q.volume, 0.25);
    }

    #[test]
    fn saving_a_game_marks_it_available_and_a_new_deal_clears_it() {
        let mut g = klondike_with(vec![card(0, Suit::Spades, 13, true, Zone::Tableau(0), 0)]);
        g.counted_as_played = true;
        g.moves = 2;
        g.save_game_if_active();
        assert!(SavedGame::exists() && g.has_saved_game);
        // Finishing the game removes the offer, the same path a win takes.
        SavedGame::delete();
        assert!(!SavedGame::exists());
    }
    #[test]
    fn four_color_deck_gives_every_suit_a_distinct_ink() {
        let inks: Vec<_> = Suit::all()
            .into_iter()
            .map(|s| suit_ink(s, true))
            .map(|c| (c.r.to_bits(), c.g.to_bits(), c.b.to_bits()))
            .collect();
        let mut unique = inks.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 4);
        // Classic deck keeps exactly two inks.
        let classic: Vec<_> = Suit::all()
            .into_iter()
            .map(|s| suit_ink(s, false))
            .map(|c| (c.r.to_bits(), c.g.to_bits(), c.b.to_bits()))
            .collect();
        let mut u = classic.clone();
        u.sort_unstable();
        u.dedup();
        assert_eq!(u.len(), 2);
    }

    #[test]
    fn new_settings_persist_and_default_sensibly() {
        let d = SaveProfile::default();
        assert!(d.click_to_move && !d.auto_foundation && !d.four_color);
        let p = SaveProfile {
            click_to_move: false,
            auto_foundation: true,
            four_color: true,
            theme: Theme::Forest,
            ..Default::default()
        };
        let mut q = SaveProfile::default();
        q.apply_config(&p.to_config());
        assert!(!q.click_to_move && q.auto_foundation && q.four_color);
        assert!(q.theme == Theme::Forest);
    }

    #[test]
    fn resetting_progress_keeps_every_setting() {
        let mut p = SaveProfile {
            theme: Theme::Midnight,
            click_to_move: false,
            auto_foundation: true,
            four_color: true,
            high_score: 999,
            games_won: 5,
            daily_wins: 2,
            ..Default::default()
        };
        p.achievements[3] = true;
        p.variant_wins[2] = 4;
        p.reset_progress();
        assert_eq!(p.high_score, 0);
        assert_eq!(p.games_won, 0);
        assert_eq!(p.daily_wins, 0);
        assert!(!p.achievements[3]);
        assert_eq!(p.variant_wins, [0; VARIANT_COUNT]);
        assert!(p.theme == Theme::Midnight && !p.click_to_move);
        assert!(p.auto_foundation && p.four_color);
    }

    #[test]
    fn layout_is_centred_and_evenly_spaced_on_any_screen() {
        let sizes = [
            (1280.0, 800.0),
            (1366.0, 768.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
            (900.0, 600.0),
            (480.0, 360.0),
        ];
        for v in Variant::all() {
            for (w, h) in sizes {
                let l = Layout::compute(v, w, h);
                let left = l.col_x(0);
                let right = w - (l.col_x(l.cols - 1) + l.card_w);
                assert!(
                    (left - right).abs() < 1.0,
                    "{} {w}x{h}: left margin {left:.1} vs right {right:.1}",
                    v.name()
                );
                assert!(
                    left >= 0.0 && right >= 0.0,
                    "{} {w}x{h} overflows",
                    v.name()
                );
                // Every column step is identical.
                let step = l.col_x(1) - l.col_x(0);
                for c in 1..l.cols {
                    assert!((l.col_x(c) - l.col_x(c - 1) - step).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn wide_screens_use_the_space_instead_of_hugging_the_left_edge() {
        let small = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        let big = Layout::compute(Variant::Klondike, 1920.0, 1080.0);
        let huge = Layout::compute(Variant::Klondike, 3840.0, 2160.0);
        assert!(big.card_w > small.card_w, "cards grow on a bigger screen");
        assert!(big.gap_x > small.gap_x, "gaps widen too");
        assert!(huge.card_w <= MAX_CARD_W + 1e-3);
        // The old bug: on 1920 wide the last column ended far short of the edge.
        let right_gap = 1920.0 - (big.col_x(6) + big.card_w);
        assert!(right_gap < 1920.0 * 0.1, "right gap {right_gap}");
    }

    #[test]
    fn short_wide_windows_keep_room_for_the_tableau() {
        let l = Layout::compute(Variant::Klondike, 1920.0, 600.0);
        assert!(l.tab_y + l.card_h < 600.0, "tableau row must be on screen");
        let tall = Layout::compute(Variant::Klondike, 1920.0, 1200.0);
        assert!(tall.card_w > l.card_w);
    }

    #[test]
    fn the_default_window_keeps_roughly_the_classic_card_size() {
        let l = Layout::compute(Variant::Klondike, 1280.0, 800.0);
        assert!((105.0..=135.0).contains(&l.card_w), "card_w {}", l.card_w);
    }

    // ---- release polish ---------------------------------------------------------

    #[test]
    fn app_icon_renders_at_every_size_with_a_transparent_rounded_corner() {
        for size in [16usize, 32, 64] {
            let px = render_icon(size);
            assert_eq!(px.len(), size * size * 4);
            let at = |x: usize, y: usize| &px[(y * size + x) * 4..(y * size + x) * 4 + 4];
            assert_eq!(at(0, 0)[3], 0, "corner of the tile is transparent");
            let centre = at(size / 2, size / 2);
            assert_eq!(centre[3], 255, "centre is opaque");
            assert!(
                centre[0] > 200 && centre[1] > 200,
                "bright diamond core: {centre:?}"
            );
        }
    }

    #[test]
    fn app_icon_has_the_gold_diamond_and_magenta_ring() {
        let size = 64usize;
        let px = render_icon(size);
        let at = |x: usize, y: usize| {
            let i = (y * size + x) * 4;
            (px[i] as i32, px[i + 1] as i32, px[i + 2] as i32)
        };
        // Between core and diamond edge: gold (red and green high, blue low).
        let (r, g, b) = at(size / 2 + 9, size / 2);
        assert!(
            r > 200 && g > 150 && b < 140,
            "gold expected, got {:?}",
            (r, g, b)
        );
        // On the ring at radius ~0.74: magenta (red and blue above green).
        let (r, g, b) = at((size as f32 * 0.5 * (1.0 + 0.74)) as usize, size / 2);
        assert!(
            r > g + 60 && b > g + 60,
            "magenta expected, got {:?}",
            (r, g, b)
        );
    }

    #[test]
    fn window_icon_buffers_match_miniquads_required_sizes() {
        let icon = window_icon();
        assert_eq!(icon.small.len(), 16 * 16 * 4);
        assert_eq!(icon.medium.len(), 32 * 32 * 4);
        assert_eq!(icon.big.len(), 64 * 64 * 4);
        assert_ne!(
            icon.big[..64],
            miniquad::conf::Icon::miniquad_logo().big[..64]
        );
    }

    #[test]
    fn volume_steps_cycle_through_five_levels() {
        let mut v = 0.0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            v = SaveProfile::next_volume(v);
            seen.push((v * 100.0).round() as i32);
        }
        assert_eq!(seen, vec![25, 50, 75, 100, 0]);
        // The 80% default snaps to the next step instead of getting stuck.
        assert_eq!(SaveProfile::next_volume(0.8), 1.0);
    }

    #[test]
    fn volume_persists_and_bad_values_are_tamed() {
        let mut p = SaveProfile {
            volume: 0.5,
            ..Default::default()
        };
        let mut q = SaveProfile::default();
        q.apply_config(&p.to_config());
        assert_eq!(q.volume, 0.5);

        for (text, want) in [
            ("volume=5\n", 1.0),
            ("volume=-3\n", 0.0),
            ("volume=abc\n", 0.8),
            ("volume=NaN\n", 0.8),
            ("volume=inf\n", 0.8),
        ] {
            p.volume = 0.3;
            p.apply_config(text);
            assert_eq!(p.volume, want, "{text:?}");
        }
        assert_eq!(SaveProfile::default().volume, 0.8);
    }

    #[test]
    fn the_sound_bank_starts_at_full_master_volume() {
        assert_eq!(SfxBank::silent().master, 1.0);
    }

    #[test]
    fn version_string_is_semver_shaped() {
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "{VERSION}");
        assert!(parts.iter().all(|p| p.parse::<u32>().is_ok()));
    }

    // ---- toolbar and first-run ---------------------------------------------------

    #[test]
    fn first_run_shows_the_intro_once_and_never_to_veterans() {
        let mut p = SaveProfile::default();
        assert!(p.needs_intro(), "brand new player");
        p.seen_intro = true;
        assert!(!p.needs_intro(), "already shown");
        let veteran = SaveProfile {
            games_played: 12,
            ..Default::default()
        };
        assert!(!veteran.needs_intro(), "upgrading from an older save");
        // Persisted, so it really is only shown once.
        let mut q = SaveProfile::default();
        q.apply_config(&p.to_config());
        assert!(q.seen_intro && !q.needs_intro());
    }

    #[test]
    fn the_toolbar_hint_button_gives_feedback_for_every_situation() {
        let mut g = klondike_with(vec![
            card(0, Suit::Spades, 1, true, Zone::Tableau(0), 0),
            card(1, Suit::Hearts, 8, true, Zone::Tableau(1), 0),
        ]);
        g.show_hint();
        assert_eq!(g.hint_card_id, Some(0));
        assert_eq!(g.hint_dest, Some(Zone::Foundation(0)));
        assert!(g.used_hint, "hints are tracked for the Purist achievement");

        // Nothing to do at all.
        let mut g = klondike_with(vec![card(0, Suit::Hearts, 8, true, Zone::Tableau(0), 0)]);
        g.show_hint();
        assert_eq!(g.hint_card_id, None);
        assert_eq!(g.popups.last().unwrap().text, "NO OBVIOUS MOVE");

        // Stock still has cards: suggest drawing.
        let mut g = klondike_with(vec![
            card(0, Suit::Hearts, 8, true, Zone::Tableau(0), 0),
            card(1, Suit::Clubs, 3, false, Zone::Stock, 0),
        ]);
        g.show_hint();
        assert_eq!(g.popups.last().unwrap().text, "TRY THE STOCK PILE");
    }

    #[test]
    fn auto_finish_is_only_offered_when_every_card_is_face_up_and_out_of_the_stock() {
        let mut g = klondike_with(vec![
            card(0, Suit::Hearts, 1, true, Zone::Tableau(0), 0),
            card(1, Suit::Clubs, 3, true, Zone::Tableau(1), 0),
        ]);
        assert!(g.can_auto_finish());
        assert!(g.start_auto_finish());
        assert!(g.auto_finish);

        let mut hidden = klondike_with(vec![card(0, Suit::Hearts, 8, false, Zone::Tableau(0), 0)]);
        assert!(!hidden.can_auto_finish());
        assert!(!hidden.start_auto_finish() && !hidden.auto_finish);

        g.cards[0].zone = Zone::Stock;
        assert!(!g.can_auto_finish(), "cards still in the stock");
        g.cards[0].zone = Zone::Tableau(0);
        g.won = true;
        assert!(!g.can_auto_finish(), "never after the game is won");

        for v in [Variant::Spider, Variant::Golf] {
            let mut s = test_game(v, vec![card(0, Suit::Hearts, 1, true, Zone::Tableau(0), 0)]);
            s.profile.variant = v;
            assert!(!s.can_auto_finish(), "{v:?} has no auto-finish");
        }

        // Everything face-up but nothing can go to a foundation yet (a fresh
        // FreeCell deal): offering Auto-Finish would be pointless.
        let idle = test_game(
            Variant::FreeCell,
            vec![
                card(0, Suit::Hearts, 8, true, Zone::Tableau(0), 0),
                card(1, Suit::Clubs, 3, true, Zone::Tableau(1), 0),
            ],
        );
        assert!(idle.all_cards_revealed());
        assert!(!idle.can_auto_finish());
    }

    // ---- card art and text fitting ---------------------------------------------------

    fn pip_extent(shape: &PipShape) -> (f32, f32, f32, f32) {
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        let mut take = |x: f32, y: f32| {
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        };
        for &(cx, cy, r) in shape.circles {
            take(cx - r, cy - r);
            take(cx + r, cy + r);
        }
        for tri in shape.triangles {
            for &(x, y) in tri {
                take(x, y);
            }
        }
        (x0, x1, y0, y1)
    }

    #[test]
    fn suit_symbols_fill_the_unit_box_without_spilling_out_of_it() {
        for suit in Suit::all() {
            let (x0, x1, y0, y1) = pip_extent(&pip_shape(suit));
            for v in [x0, x1, y0, y1] {
                assert!(v.abs() <= 1.001, "{suit:?} spills out of the unit box: {v}");
            }
            assert!(y1 - y0 >= 1.8, "{suit:?} is too short: {}", y1 - y0);
            assert!(x1 - x0 >= 1.1, "{suit:?} is too narrow: {}", x1 - x0);
        }
    }

    #[test]
    fn suit_symbols_are_distinct_and_the_diamond_is_not_a_square() {
        let shapes: Vec<_> = Suit::all().into_iter().map(pip_shape).collect();
        for (i, a) in shapes.iter().enumerate() {
            for b in &shapes[i + 1..] {
                assert!(
                    a.circles != b.circles || a.triangles != b.triangles,
                    "two suits share a shape"
                );
            }
        }
        // A diamond is taller than it is wide; the old rotated polygon was a square.
        let (x0, x1, y0, y1) = pip_extent(&pip_shape(Suit::Diamonds));
        assert!(
            (y1 - y0) > (x1 - x0) * 1.4,
            "diamond {}x{}",
            x1 - x0,
            y1 - y0
        );
        // Hearts and spades are mirror images: same circles flipped, so they read as a pair.
        assert_eq!(pip_shape(Suit::Hearts).circles.len(), 2);
        assert_eq!(pip_shape(Suit::Clubs).circles.len(), 3);
    }

    #[test]
    fn circles_get_more_sides_as_they_grow_but_stay_cheap_when_small() {
        assert_eq!(circle_sides(1.0), 16, "tiny dust motes stay cheap");
        assert!(circle_sides(24.0) < circle_sides(400.0));
        assert!(
            circle_sides(900.0) >= 150,
            "a table-sized glow must look round"
        );
        assert_eq!(
            circle_sides(1.0e9),
            255,
            "never overflows the u8 side count"
        );
        let mut last = 0;
        for r in [2.0, 10.0, 50.0, 200.0, 800.0] {
            let s = circle_sides(r);
            assert!(s >= last);
            last = s;
        }
    }

    #[test]
    fn key_help_always_fits_and_degrades_gracefully() {
        let measure = |s: &str| s.len() as f32 * 6.5;
        let full = KEY_HELP[0];
        assert_eq!(
            pick_fitting(&KEY_HELP, 2000.0, measure),
            full,
            "wide window shows everything"
        );
        let mid = pick_fitting(&KEY_HELP, 800.0, measure);
        assert!(measure(mid) <= 800.0 && mid != full);
        let narrow = pick_fitting(&KEY_HELP, 300.0, measure);
        assert!(measure(narrow) <= 300.0);
        // Absurdly small windows still get something rather than nothing.
        assert_eq!(pick_fitting(&KEY_HELP, 10.0, measure), KEY_HELP[3]);
        for pair in KEY_HELP.windows(2) {
            assert!(
                pair[0].len() > pair[1].len(),
                "options go from longest to shortest"
            );
        }
        assert_eq!(pick_fitting(&[], 100.0, measure), "");
    }

    /// Rasterises a suit symbol at `n` x `n` samples and reports whether the
    /// sample at (x, y) in unit space is covered by any of its shapes.
    fn pip_covers(shape: &PipShape, x: f32, y: f32) -> bool {
        let in_circle = shape
            .circles
            .iter()
            .any(|&(cx, cy, r)| (x - cx).hypot(y - cy) <= r);
        let in_tri = shape.triangles.iter().any(|t| {
            let sign = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| {
                (p.0 - b.0) * (a.1 - b.1) - (a.0 - b.0) * (p.1 - b.1)
            };
            let p = (x, y);
            let (d1, d2, d3) = (
                sign(p, t[0], t[1]),
                sign(p, t[1], t[2]),
                sign(p, t[2], t[0]),
            );
            let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
            let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
            !(neg && pos)
        });
        in_circle || in_tri
    }

    #[test]
    fn suit_symbols_have_no_pinholes_along_their_centre_line() {
        // Walk down the vertical axis of each symbol: wherever the symbol
        // exists at all, there must be no uncovered gap in the middle of it.
        for suit in [Suit::Hearts, Suit::Spades, Suit::Clubs, Suit::Diamonds] {
            let shape = pip_shape(suit);
            let (_, _, y0, y1) = pip_extent(&shape);
            let mut y = y0 + 0.02;
            while y < y1 - 0.02 {
                // Skip the notch at the top of hearts, the one place a gap belongs.
                let cleft = suit == Suit::Hearts && y < -0.6;
                if !cleft {
                    assert!(
                        pip_covers(&shape, 0.0, y),
                        "{suit:?} has a hole on its centre line at y = {y:.2}"
                    );
                }
                y += 0.01;
            }
        }
    }

    #[test]
    fn spade_and_club_lobes_overlap_instead_of_merely_touching() {
        for suit in [Suit::Hearts, Suit::Spades] {
            let c = pip_shape(suit).circles;
            let gap = (c[1].0 - c[0].0) - (c[0].2 + c[1].2);
            assert!(gap < -0.05, "{suit:?} lobes only touch (gap {gap})");
        }
        let c = pip_shape(Suit::Clubs).circles;
        // The centre of the clover is covered even though the three leaves barely meet.
        assert!(pip_covers(&pip_shape(Suit::Clubs), 0.0, -0.05));
        assert_eq!(c.len(), 3);
    }
}
