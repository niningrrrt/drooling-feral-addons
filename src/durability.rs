//! Durabilita': in basso a destra l'armatura e gli oggetti in mano che si consumano, con l'icona e
//! quanto resta (verde, giallo, rosso). Quando qualcosa sta per rompersi, sopra la hotbar lampeggia
//! un avviso col suo nome.

use mod_api::prelude::*;
use mod_api::*;

use crate::enabled;
use crate::layout::{self, Layout};
use crate::ui::{self, Panel, Piece, RED, tr};

/// Sotto questa frazione (10%) l'oggetto "sta per rompersi".
const WARN_FRACTION: f32 = 0.10;
/// ...ma solo se restano al massimo tanti usi: un elmo di cuoio al 10% ha 5 usi, un piccone di
/// netherite 203, e quello non e' un'emergenza.
const WARN_USES: u32 = 30;
/// Lato dell'icona, e altezza di una riga.
const ICON: f32 = 16.0;
const ROW: f32 = 17.0;

/// Gli slot da guardare, dall'alto: armatura, poi le due mani.
const SLOTS: [EquipmentSlot; 6] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
    EquipmentSlot::MainHand,
    EquipmentSlot::OffHand,
];

/// Un oggetto che si consuma e quanto gli resta.
struct Worn {
    stack: ItemStack,
    left: u32,
    max: u32,
}

impl Worn {
    fn fraction(&self) -> f32 {
        self.left as f32 / self.max as f32
    }

    fn about_to_break(&self) -> bool {
        self.fraction() <= WARN_FRACTION && self.left <= WARN_USES
    }
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, corners: &mut Corners, layout: &Layout) {
    if !enabled(host, "durability") {
        return;
    }
    let worn = worn_items(host);
    if worn.is_empty() {
        return;
    }

    // --- il riquadro (di solito in basso a destra): icona e numero per ogni oggetto.
    let panel = panel(draw, &worn);
    ui::show(draw, layout, layout::DURABILITY, &panel, |[w, h]| {
        // `native_corner_shown` = vero se F3 lascia LIBERO l'angolo (non "se F3 lo mostra").
        if !host.native_corner_shown(Corner::BottomRight) {
            return None;
        }
        let (x, y) = corners.place(Corner::BottomRight, w, h);
        Some([x, y])
    });

    // --- l'avviso: acceso mezzo secondo si', mezzo no.
    if let Some(item) = worn.iter().find(|item| item.about_to_break()) {
        if host.millis() / 500 % 2 == 0 {
            let name = host.hover_name(&item.stack);
            let text = format!("! {name} {} !", tr(host, "durability.breaking", "is about to break"));
            let [screen_w, screen_h] = draw.size();
            let x = ((screen_w - draw.text_width(&text)) / 2.0).floor();
            draw.text(&text, [x, screen_h - 72.0], RED, true);
        }
    }
}

/// Il riquadro: una riga per oggetto, icona e usi rimasti (verde, giallo, rosso).
fn panel(draw: &dyn DrawContext, worn: &[Worn]) -> Panel {
    let numbers: Vec<String> = worn.iter().map(|item| item.left.to_string()).collect();
    let widest = numbers.iter().map(|n| draw.text_width(n)).fold(0.0, f32::max);
    let w = ICON + 3.0 + widest + 2.0 * ui::PADDING;
    let h = worn.len() as f32 * ROW - 1.0 + 2.0 * ui::PADDING;
    let mut pieces = Vec::new();
    for (i, (item, number)) in worn.iter().zip(numbers).enumerate() {
        let row_y = ui::PADDING + i as f32 * ROW;
        pieces.push(Piece::Stack { at: [ui::PADDING, row_y], stack: item.stack.clone(), size: ICON });
        let color = ui::health_color(item.fraction());
        pieces.push(Piece::Text { at: [ui::PADDING + ICON + 3.0, row_y + 4.0], text: number, color, italic: false });
    }
    Panel { size: [w, h], pieces }
}

/// Il riquadro per l'editor: quello vero, o un esempio (elmo e spada) se non hai niente addosso.
pub fn editor_panel(host: &dyn ClientHost, draw: &dyn DrawContext) -> Option<Panel> {
    if !enabled(host, "durability") {
        return None;
    }
    let mut worn = worn_items(host);
    if worn.is_empty() {
        for (id, left, max) in [("minecraft:iron_helmet", 150, 165), ("minecraft:diamond_sword", 1400, 1561)] {
            let key = Identifier::parse(id).ok().and_then(|id| host.item_key(&id));
            if let Some(stack) = key.and_then(|key| ItemStack::new(key, 1)) {
                worn.push(Worn { stack, left, max });
            }
        }
    }
    (!worn.is_empty()).then(|| panel(draw, &worn))
}

/// L'armatura e gli oggetti in mano del giocatore locale che hanno una durabilita'.
fn worn_items(host: &dyn ClientHost) -> Vec<Worn> {
    let Some(entity) = host.camera_entity() else { return Vec::new() };
    // Con la telecamera su un'altra creatura (spettatore) `living` non risponde: niente riquadro.
    let Some(living) = host.living(entity) else { return Vec::new() };
    SLOTS
        .iter()
        .filter_map(|&slot| {
            let stack = living.equipment(host, slot)?;
            let max = host.max_damage(stack.item()).filter(|&max| max > 0)?;
            let left = max.saturating_sub(stack.damage());
            Some(Worn { stack, left, max })
        })
        .collect()
}
