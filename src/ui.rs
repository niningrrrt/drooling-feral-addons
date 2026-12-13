//! Pezzi in comune per disegnare: il riquadro stile tooltip (come il BlockViewer della
//! Drooling Feral), i colori e i nomi leggibili.

use std::sync::Mutex;

use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::text::TextStyle;
use mod_api::*;

use crate::layout::{self, Layout};

/// Colori in formato 0xAARRGGBB (AA = opacita').
pub const WHITE: u32 = 0xFFFF_FFFF;
pub const GRAY: u32 = 0xFFAA_AAAA;
pub const RED: u32 = 0xFFFF_5555;
pub const YELLOW: u32 = 0xFFFF_FF55;
pub const GREEN: u32 = 0xFF55_FF55;
pub const GOLD: u32 = 0xFFFF_AA00;

/// Spazio tra il bordo del riquadro e il testo, in pixel della GUI.
pub const PADDING: f32 = 4.0;
/// Altezza di una riga di testo.
pub const LINE: f32 = 10.0;

/// Gli sprite dei tooltip vanilla hanno 9 pixel trasparenti attorno al bordo visibile.
const SPRITE_MARGIN: f32 = 9.0;

/// Sfondo e cornice dei tooltip vanilla attorno al rettangolo `[x, y, w, h]` (gia' con il
/// PADDING dentro). Se gli sprite non ci sono, un semplice rettangolo scuro.
pub fn tooltip_box(draw: &mut dyn DrawContext, rect: [f32; 4]) {
    let [x, y, w, h] = rect;
    let sprite = |name: &'static str| GuiDraw::Sprite {
        sprite: name.into(),
        x: (x - SPRITE_MARGIN) as i32,
        y: (y - SPRITE_MARGIN) as i32,
        w: (w + 2.0 * SPRITE_MARGIN) as i32,
        h: (h + 2.0 * SPRITE_MARGIN) as i32,
        region: None,
        color: WHITE,
        blend: Blend::Textured,
    };
    if draw.gui_paint(&[sprite("tooltip/background"), sprite("tooltip/frame")]).is_err() {
        draw.fill(rect, 0xE010_0010);
    }
}

/// Un riquadro con delle righe di testo colorate: sfondo e testo. `at` e' l'angolo in alto a
/// sinistra del riquadro (misuralo prima con `text_box_size`).
pub fn text_box(draw: &mut dyn DrawContext, at: [f32; 2], lines: &[(String, u32)]) {
    let [w, h] = text_box_size(draw, lines);
    tooltip_box(draw, [at[0], at[1], w, h]);
    for (i, (text, color)) in lines.iter().enumerate() {
        draw.text(text, [at[0] + PADDING, at[1] + PADDING + i as f32 * LINE], *color, true);
    }
}

/// Quanto e' grande il riquadro di `text_box` per queste righe.
pub fn text_box_size(draw: &dyn DrawContext, lines: &[(String, u32)]) -> [f32; 2] {
    let widest = lines.iter().map(|(text, _)| draw.text_width(text)).fold(0.0, f32::max);
    [widest + 2.0 * PADDING, lines.len() as f32 * LINE - 2.0 + 2.0 * PADDING]
}

// ============================================================================ pannelli

/// Un pezzo di un riquadro, con le coordinate DENTRO il riquadro (0,0 = angolo in alto a sinistra).
pub enum Piece {
    Text { at: [f32; 2], text: String, color: u32, italic: bool },
    Stack { at: [f32; 2], stack: ItemStack, size: f32 },
    /// Uno sprite dell'HUD (i cuori), 9x9.
    Sprite { at: [f32; 2], sprite: &'static str },
    /// La freccia del punto di morte: 0 gradi = dritta in su.
    Arrow { center: [f32; 2], degrees: f32, color: u32 },
}

/// Un riquadro dell'HUD gia' "impaginato": grandezza (alla scala 1) e pezzi. Lo stesso pannello si
/// disegna nell'HUD e nell'editor, in qualsiasi punto e grandezza.
///
/// CONCETTO RUST - separare "cosa disegnare" (dati: `Panel`) da "come/dove disegnarlo" (`paint`):
/// cosi' l'editor riusa gli stessi riquadri senza copiare il codice di ognuno.
pub struct Panel {
    pub size: [f32; 2],
    pub pieces: Vec<Piece>,
}

impl Panel {
    /// Un pannello di righe di testo colorate, come `text_box`.
    pub fn lines(draw: &dyn DrawContext, lines: &[(String, u32)]) -> Panel {
        let size = text_box_size(draw, lines);
        let pieces = lines
            .iter()
            .enumerate()
            .map(|(i, (text, color))| Piece::Text {
                at: [PADDING, PADDING + i as f32 * LINE],
                text: text.clone(),
                color: *color,
                italic: false,
            })
            .collect();
        Panel { size, pieces }
    }

    /// Disegna il pannello con l'angolo in alto a sinistra in `at`, grande `scale` volte,
    /// con o senza lo sfondo dei tooltip.
    pub fn paint(&self, draw: &mut dyn DrawContext, at: [f32; 2], scale: f32, background: bool) {
        // Sfondo e testi in UN solo pacchetto di disegni: il gioco applica "sposta e ingrandisci"
        // (Push) a tutto quello che sta fra Push e Pop.
        let mut ops = vec![GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)])];
        if background {
            let [w, h] = self.size;
            for sprite in ["tooltip/background", "tooltip/frame"] {
                ops.push(GuiDraw::Sprite {
                    sprite: sprite.into(),
                    x: -SPRITE_MARGIN as i32,
                    y: -SPRITE_MARGIN as i32,
                    w: (w + 2.0 * SPRITE_MARGIN).round() as i32,
                    h: (h + 2.0 * SPRITE_MARGIN).round() as i32,
                    region: None,
                    color: WHITE,
                    blend: Blend::Textured,
                });
            }
        }
        for piece in &self.pieces {
            if let Piece::Sprite { at: [x, y], sprite } = piece {
                ops.push(GuiDraw::Sprite {
                    sprite: (*sprite).into(),
                    x: x.round() as i32,
                    y: y.round() as i32,
                    w: 9,
                    h: 9,
                    region: None,
                    color: WHITE,
                    blend: Blend::Textured,
                });
            }
            if let Piece::Text { at: [x, y], text, color, italic } = piece {
                let mut line = Text::literal(text.clone());
                if *italic {
                    let mut style = TextStyle::default();
                    style.italic = Some(true);
                    line = line.with_style(style);
                }
                ops.push(GuiDraw::Text { text: line, x: x.round() as i32, y: y.round() as i32, color: *color, shadow: true });
            }
        }
        ops.push(GuiDraw::Pop);
        let _ = draw.gui_paint(&ops);
        // Oggetti e freccia non stanno nel pacchetto: li mettiamo noi al posto giusto.
        let to_screen = |[x, y]: [f32; 2]| [at[0] + x * scale, at[1] + y * scale];
        for piece in &self.pieces {
            match piece {
                Piece::Stack { at: local, stack, size } => {
                    draw.item_stack(stack, to_screen(*local), size * scale);
                }
                Piece::Arrow { center, degrees, color } => {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let c = to_screen(*center);
                    // Punta, angolo destro, tacca, angolo sinistro (disegnata puntando in su).
                    let points = [[0.0, -6.0], [5.0, 5.0], [0.0, 2.0], [-5.0, 5.0]].map(|[x, y]: [f32; 2]| {
                        [c[0] + (x * cos - y * sin) * scale, c[1] + (x * sin + y * cos) * scale]
                    });
                    draw.quad(points, *color);
                }
                Piece::Text { .. } | Piece::Sprite { .. } => {}
            }
        }
    }
}

/// L'ultimo punto dove abbiamo disegnato ogni riquadro (`[x, y, w, h]` gia' scalato): l'editor
/// parte da li' per quelli che il giocatore non ha ancora spostato.
static LAST: Mutex<Vec<(&'static str, [f32; 4])>> = Mutex::new(Vec::new());

pub fn remembered(id: &str) -> Option<[f32; 4]> {
    LAST.lock().ok()?.iter().find(|(key, _)| *key == id).map(|(_, rect)| *rect)
}

fn remember(id: &'static str, rect: [f32; 4]) {
    if let Ok(mut last) = LAST.lock() {
        match last.iter_mut().find(|(key, _)| *key == id) {
            Some((_, old)) => *old = rect,
            None => last.push((id, rect)),
        }
    }
}

/// Disegna nell'HUD il riquadro `id`: al posto scelto nell'editor, se c'e', altrimenti dove dice
/// `default` (che riceve la grandezza e puo' rispondere "non adesso" con `None`).
pub fn show(
    draw: &mut dyn DrawContext,
    layout: &Layout,
    id: &'static str,
    panel: &Panel,
    default: impl FnOnce([f32; 2]) -> Option<[f32; 2]>,
) {
    if layout.is_hidden(id) {
        return;
    }
    let (at, scale) = match layout.get(id) {
        Some(place) => (layout::top_left(place, panel.size, draw.size()), place.scale),
        None => match default(panel.size) {
            Some(at) => (at, 1.0),
            None => return,
        },
    };
    panel.paint(draw, at, scale, layout.background);
    remember(id, [at[0], at[1], panel.size[0] * scale, panel.size[1] * scale]);
}

/// Verde, giallo o rosso a seconda di quanto resta (da 0 a 1).
pub fn health_color(fraction: f32) -> u32 {
    if fraction > 0.5 {
        GREEN
    } else if fraction > 0.2 {
        YELLOW
    } else {
        RED
    }
}

/// "minecraft:the_nether" -> "Nether". Le dimensioni delle mod: nome leggibile.
pub fn dimension_name(id: &str) -> String {
    match id {
        "minecraft:overworld" => "Overworld".into(),
        "minecraft:the_nether" => "Nether".into(),
        "minecraft:the_end" => "End".into(),
        other => title_case(other.split_once(':').map_or(other, |(_, path)| path)),
    }
}

/// "the_nether" -> "The Nether": parole separate da `_`, iniziali maiuscole.
pub fn title_case(text: &str) -> String {
    text.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Il testo della chiave `<mod>.<key>` nella lingua del gioco (assets/.../lang), oppure `fallback`.
pub fn tr(host: &dyn ClientHost, key: &str, fallback: &str) -> String {
    host.translate(&format!("{}.{key}", crate::MOD_ID)).unwrap_or_else(|| fallback.to_string())
}

/// La posizione dei piedi del giocatore locale, se c'e' un mondo aperto.
pub fn player_position(host: &dyn ClientHost) -> Option<[f64; 3]> {
    host.local_player()?.entity().position(host)
}

/// La dimensione del giocatore locale (`minecraft:overworld`).
pub fn player_dimension(host: &dyn ClientHost) -> Option<String> {
    host.local_player()?.dimension(host).map(|id| id.to_string())
}

/// Il blocco che contiene la posizione `pos`.
pub fn block_of(pos: [f64; 3]) -> [i32; 3] {
    [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomi_delle_dimensioni() {
        assert_eq!(dimension_name("minecraft:the_nether"), "Nether");
        assert_eq!(dimension_name("altra_mod:cielo_viola"), "Cielo Viola");
    }

    #[test]
    fn colori_della_durabilita() {
        assert_eq!(health_color(0.9), GREEN);
        assert_eq!(health_color(0.3), YELLOW);
        assert_eq!(health_color(0.1), RED);
    }
}
