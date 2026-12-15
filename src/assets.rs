use std::path::Path;

pub const API_SCM: &str = include_str!("../games/api.scm");
pub const SHIM_SCM: &str = include_str!("scheme_shim.scm");

pub struct GameEntry {
    pub id: &'static str,
    pub source: &'static str,
}

macro_rules! game_entries {
    ($($id:literal),* $(,)?) => {
        &[
            $(
                GameEntry {
                    id: $id,
                    source: include_str!(concat!("../games/", $id, ".scm")),
                },
            )*
        ]
    };
}

pub const GAMES: &[GameEntry] = game_entries![
    "accordion",
    "agnes",
    "athena",
    "auld-lang-syne",
    "aunt-mary",
    "australian-patience",
    "backbone",
    "bakers-dozen",
    "bakers-game",
    "bear-river",
    "beleaguered-castle",
    "block-ten",
    "bristol",
    "camelot",
    "canfield",
    "carpet",
    "chessboard",
    "clock",
    "cover",
    "cruel",
    "diamond-mine",
    "doublets",
    "eagle-wing",
    "easthaven",
    "eight-off",
    "elevator",
    "eliminator",
    "escalator",
    "first-law",
    "fortress",
    "fortunes",
    "forty-thieves",
    "fourteen",
    "freecell",
    "gaps",
    "gay-gordons",
    "giant",
    "glenwood",
    "gold-mine",
    "golf",
    "gypsy",
    "hamilton",
    "helsinki",
    "hopscotch",
    "isabel",
    "jamestown",
    "jumbo",
    "kansas",
    "king-albert",
    "kings-audience",
    "klondike",
    "labyrinth",
    "lady-jane",
    "maze",
    "monte-carlo",
    "napoleons-tomb",
    "neighbor",
    "odessa",
    "osmosis",
    "peek",
    "pileon",
    "plait",
    "poker",
    "quatorze",
    "royal-east",
    "saratoga",
    "scorpion",
    "scuffle",
    "seahaven",
    "sir-tommy",
    "spider",
    "spider-three-decks",
    "spiderette",
    "straight-up",
    "streets-and-alleys",
    "ten-across",
    "terrace",
    "thieves",
    "thirteen",
    "thumb-and-pouch",
    "treize",
    "triple-peaks",
    "union-square",
    "valentine",
    "wall",
    "westhaven",
    "whitehead",
    "will-o-the-wisp",
    "yield",
    "yukon",
    "zebra",
];

pub struct DeckEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub svg: &'static [u8],
}

pub const EMBEDDED_DECKS: &[DeckEntry] = &[
    DeckEntry {
        id: "anglo",
        name: "Anglo (Classic)",
        svg: include_bytes!("../cards/anglo.svg"),
    },
    DeckEntry {
        id: "anglo_poker",
        name: "Anglo Poker",
        svg: include_bytes!("../cards/anglo_poker.svg"),
    },
    DeckEntry {
        id: "neoclassical",
        name: "Neoclassical",
        svg: include_bytes!("../cards/neoclassical.svg"),
    },
    DeckEntry {
        id: "neoclassical_4_color",
        name: "Neoclassical (4-Color)",
        svg: include_bytes!("../cards/neoclassical_4_color.svg"),
    },
    DeckEntry {
        id: "tango_nuevo",
        name: "Tango Nuevo",
        svg: include_bytes!("../cards/tango_nuevo.svg"),
    },
    DeckEntry {
        id: "minimum",
        name: "Minimum (Light)",
        svg: include_bytes!("../cards/minimum.svg"),
    },
    DeckEntry {
        id: "minimum_dark",
        name: "Minimum (Dark)",
        svg: include_bytes!("../cards/minimum_dark.svg"),
    },
    DeckEntry {
        id: "simplistic",
        name: "Simplistic",
        svg: include_bytes!("../cards/simplistic.svg"),
    },
    DeckEntry {
        id: "paris",
        name: "Paris",
        svg: include_bytes!("../cards/paris.svg"),
    },
];

pub fn get_game_source(id: &str) -> Option<&'static str> {
    GAMES.iter().find(|g| g.id == id).map(|g| g.source)
}

pub fn game_display_name(id: &str) -> String {
    id.split('-')
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn load_deck_bytes(deck_id: &str) -> Option<Vec<u8>> {
    if let Some(d) = EMBEDDED_DECKS.iter().find(|d| d.id == deck_id) {
        return Some(d.svg.to_vec());
    }
    // Also allow loading external .svg from ./cards/ or ../cards/
    for dir in [Path::new("cards"), Path::new("../cards")] {
        let p = dir.join(format!("{}.svg", deck_id));
        if let Ok(bytes) = std::fs::read(&p) {
            return Some(bytes);
        }
    }
    None
}
