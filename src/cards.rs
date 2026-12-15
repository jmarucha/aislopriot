use std::collections::HashMap;

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use resvg::tiny_skia;
use resvg::usvg;

use crate::assets::load_deck_bytes;
use crate::engine::Card;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardVisual {
    Face { suit: u8, rank: u8 },
    Back,
    Slot,
}

impl CardVisual {
    pub fn from_card(card: Card) -> Self {
        if card.face_down {
            CardVisual::Back
        } else {
            CardVisual::Face {
                suit: card.suit,
                rank: card.rank,
            }
        }
    }

    fn grid_cell(&self) -> (u32, u32) {
        match *self {
            CardVisual::Face { suit, rank } => {
                if rank == 0 {
                    // Joker: black at (0, 4), red at (1, 4)
                    (if suit == 1 || suit == 2 { 1 } else { 0 }, 4)
                } else {
                    ((rank.saturating_sub(1).min(12)) as u32, (suit.min(3)) as u32)
                }
            }
            CardVisual::Back => (2, 4),
            CardVisual::Slot => (3, 4),
        }
    }

    fn svg_ids(&self) -> Vec<String> {
        match *self {
            CardVisual::Back => vec!["back".to_string()],
            CardVisual::Slot => vec!["slot".to_string()],
            CardVisual::Face { suit, rank } => {
                if rank == 0 {
                    // Joker: suit 0/3 = black, 1/2 = red
                    let primary = if suit == 1 || suit == 2 {
                        "joker_red"
                    } else {
                        "joker_black"
                    };
                    return vec![primary.to_string(), "joker_black".to_string(), "joker_red".to_string()];
                }
                let suit_str = match suit {
                    0 => "club",
                    1 => "diamond",
                    2 => "heart",
                    3 => "spade",
                    _ => "club",
                };
                let rank_str = match rank {
                    1 => "1",
                    2 => "2",
                    3 => "3",
                    4 => "4",
                    5 => "5",
                    6 => "6",
                    7 => "7",
                    8 => "8",
                    9 => "9",
                    10 => "10",
                    11 => "jack",
                    12 => "queen",
                    13 => "king",
                    _ => "1",
                };
                vec![
                    format!("{}_{}", suit_str, rank_str),
                    format!("{}_{}", rank_str, suit_str),
                ]
            }
        }
    }
}

pub struct CardRenderer {
    deck_id: String,
    tree: Option<usvg::Tree>,
    aspect_ratio: f32, // width / height
    cached_size: (u32, u32),
    cache: HashMap<CardVisual, TextureHandle>,
}

impl CardRenderer {
    pub fn new(deck_id: &str) -> Self {
        let mut r = Self {
            deck_id: String::new(),
            tree: None,
            aspect_ratio: 0.715,
            cached_size: (0, 0),
            cache: HashMap::new(),
        };
        r.set_deck(deck_id);
        r
    }

    pub fn deck_id(&self) -> &str {
        &self.deck_id
    }

    pub fn aspect_ratio(&self) -> f32 {
        self.aspect_ratio
    }

    pub fn set_deck(&mut self, deck_id: &str) {
        if self.deck_id == deck_id && self.tree.is_some() {
            return;
        }
        self.deck_id = deck_id.to_string();
        self.cache.clear();
        self.cached_size = (0, 0);

        if let Some(bytes) = load_deck_bytes(deck_id) {
            let opt = usvg::Options::default();
            if let Ok(tree) = usvg::Tree::from_data(&bytes, &opt) {
                let cell_w = tree.size().width() / 13.0;
                let cell_h = tree.size().height() / 5.0;
                if cell_w > 0.0 && cell_h > 0.0 {
                    self.aspect_ratio = cell_w / cell_h;
                }
                self.tree = Some(tree);
                return;
            }
        }
        self.tree = None;
    }

    pub fn get_texture(
        &mut self,
        ctx: &egui::Context,
        visual: CardVisual,
        width_px: u32,
        height_px: u32,
    ) -> Option<&TextureHandle> {
        let w = width_px.clamp(24, 1024);
        let h = height_px.clamp(32, 1440);

        if self.cached_size != (w, h) {
            self.cache.clear();
            self.cached_size = (w, h);
        }

        if !self.cache.contains_key(&visual) {
            let img = self
                .render_svg_card(visual, w, h)
                .unwrap_or_else(|| Self::render_fallback_card(visual, w, h));
            let name = format!("card_{:?}_{}x{}", visual, w, h);
            let tex = ctx.load_texture(name, img, TextureOptions::LINEAR);
            self.cache.insert(visual, tex);
        }

        self.cache.get(&visual)
    }

    fn render_svg_card(&self, visual: CardVisual, w: u32, h: u32) -> Option<ColorImage> {
        let tree = self.tree.as_ref()?;
        let ids = visual.svg_ids();
        // Ensure the card/slot actually exists in this deck (e.g. anglo.svg has no #slot)
        if !ids.iter().any(|id| tree.node_by_id(id).is_some()) {
            return None;
        }

        let cell_w = tree.size().width() / 13.0;
        let cell_h = tree.size().height() / 5.0;
        if cell_w <= 0.0 || cell_h <= 0.0 {
            return None;
        }

        let (col, row) = visual.grid_cell();
        let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
        let sx = w as f32 / cell_w;
        let sy = h as f32 / cell_h;
        let transform = tiny_skia::Transform::from_scale(sx, sy)
            .pre_translate(-(col as f32 * cell_w), -(row as f32 * cell_h));

        resvg::render(tree, transform, &mut pixmap.as_mut());

        // Convert premultiplied RGBA to unpremultiplied ColorImage
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for chunk in pixmap.data().chunks_exact(4) {
            pixels.push(Color32::from_rgba_premultiplied(
                chunk[0], chunk[1], chunk[2], chunk[3],
            ));
        }
        Some(ColorImage {
            size: [w as usize, h as usize],
            pixels,
        })
    }

    fn render_fallback_card(visual: CardVisual, w: u32, h: u32) -> ColorImage {
        let fill = match visual {
            CardVisual::Slot => Color32::from_rgba_unmultiplied(0, 0, 0, 40),
            CardVisual::Back => Color32::from_rgb(35, 75, 145),
            CardVisual::Face { .. } => Color32::from_rgb(248, 248, 245),
        };
        let border = match visual {
            CardVisual::Slot => Color32::from_rgba_unmultiplied(255, 255, 255, 80),
            _ => Color32::from_rgb(40, 40, 40),
        };
        let mut pixels = vec![fill; (w * h) as usize];
        for x in 0..w {
            pixels[x as usize] = border;
            pixels[((h - 1) * w + x) as usize] = border;
        }
        for y in 0..h {
            pixels[(y * w) as usize] = border;
            pixels[(y * w + (w - 1)) as usize] = border;
        }
        ColorImage {
            size: [w as usize, h as usize],
            pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::EMBEDDED_DECKS;

    #[test]
    fn test_embedded_decks_render_svg() {
        for deck in EMBEDDED_DECKS {
            let r = CardRenderer::new(deck.id);
            assert!(r.tree.is_some(), "Failed to parse SVG deck {}", deck.id);
            for vis in [
                CardVisual::Back,
                CardVisual::Face { suit: 0, rank: 1 },
                CardVisual::Face { suit: 1, rank: 10 },
                CardVisual::Face { suit: 2, rank: 13 },
            ] {
                let img = r.render_svg_card(vis, 80, 112);
                assert!(
                    img.is_some(),
                    "Deck {} failed to render {:?}",
                    deck.id,
                    vis
                );
                let img = img.unwrap();
                let non_empty = img.pixels.iter().any(|p| p.a() > 0);
                assert!(
                    non_empty,
                    "Deck {} rendered blank image for {:?}",
                    deck.id,
                    vis
                );
            }
        }
    }
}
