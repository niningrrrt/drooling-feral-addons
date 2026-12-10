//! I tasti dell'inventario, come nella mod Quark: piccoli quadrati con un'icona sulla riga del
//! titolo, a destra (niente scritte: il nome compare solo passandoci sopra).
//! - Riga della CASSA: **ordina** la cassa.
//! - Riga dell'INVENTARIO: **deposita tutto** (l'inventario, non la barra veloce, va nella cassa),
//!   **deposito intelligente** (solo gli oggetti che la cassa ha gia'), **rifornisci** (dalla cassa
//!   prendi gli oggetti che hai gia'), **prendi tutto**, e **ordina** l'inventario.
//!   Fuori da una cassa (inventario, banco da lavoro, forno...) resta solo "ordina".
//!
//! Tutto e' fatto di clic normali (vedi `invmenu`), quindi funziona su qualsiasi server.

use std::sync::Mutex;

use mod_api::client::hud_layout::Blend;
use mod_api::*;

use crate::invmenu::{self, Intent, Open, Slot, max_stack, same};
use crate::sorting::{self, Cell};
use crate::ui::{WHITE, tr};

/// Cosa fa un tasto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SortStorage,
    SortInventory,
    Deposit,
    SmartDeposit,
    Restock,
    Extract,
}

impl Action {
    fn icon(self) -> &'static str {
        match self {
            Action::SortStorage | Action::SortInventory => "dfh_addons/sort",
            Action::Deposit => "dfh_addons/deposit",
            Action::SmartDeposit => "dfh_addons/smart_deposit",
            Action::Restock => "dfh_addons/restock",
            Action::Extract => "dfh_addons/extract",
        }
    }

    fn label(self, host: &dyn ClientHost) -> String {
        let (key, fallback) = match self {
            Action::SortStorage | Action::SortInventory => ("inv.sort", "Sort"),
            Action::Deposit => ("inv.deposit", "Deposit all"),
            Action::SmartDeposit => ("inv.smart_deposit", "Smart deposit"),
            Action::Restock => ("inv.restock", "Restock"),
            Action::Extract => ("inv.extract", "Take all"),
        };
        tr(host, key, fallback)
    }
}

/// Lato di un tasto in pixel della GUI: sta nella riga del titolo (gli 11 pixel sopra le caselle).
const SIZE: f32 = 11.0;
/// Distanza fra due tasti vicini.
const STEP: f32 = 12.0;

/// I tasti della schermata aperta: dove stanno e cosa fanno.
pub fn layout(open: &Open) -> Vec<([f32; 4], Action)> {
    let mut out = Vec::new();
    let storage = open.storage();
    if storage.len() >= 2 {
        if let Some(right) = row_corner(&storage) {
            out.push((button_at(right, 0), Action::SortStorage));
        }
    }
    let main = open.player(9..36);
    if let Some(right) = row_corner(&main) {
        out.push((button_at(right, 0), Action::SortInventory));
        if !storage.is_empty() {
            // Da destra a sinistra, dopo "ordina" e un pixel di spazio in piu'.
            for (i, action) in [Action::Extract, Action::Restock, Action::SmartDeposit, Action::Deposit].into_iter().enumerate() {
                let mut rect = button_at(right, i + 1);
                rect[0] -= 2.0;
                out.push((rect, action));
            }
        }
    }
    out
}

/// L'angolo in alto a destra della prima riga di caselle (lato destro del bordo dell'ultima).
fn row_corner(slots: &[Slot]) -> Option<[f32; 2]> {
    let top = slots.iter().map(|s| s.rect[1]).fold(f32::INFINITY, f32::min);
    if !top.is_finite() {
        return None;
    }
    let right = slots
        .iter()
        .filter(|s| (s.rect[1] - top).abs() < 0.5)
        .map(|s| s.rect[0] + s.rect[2])
        .fold(f32::NEG_INFINITY, f32::max);
    Some([right + 1.0, top])
}

/// Il tasto numero `n` (0 = il piu' a destra) sopra la riga che finisce in `corner`.
fn button_at(corner: [f32; 2], n: usize) -> [f32; 4] {
    [corner[0] - SIZE - n as f32 * STEP, corner[1] - SIZE - 2.0, SIZE, SIZE]
}

fn inside(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] < rect[0] + rect[2] && p[1] >= rect[1] && p[1] < rect[1] + rect[3]
}

/// L'ultimo tasto premuto e quando (per la piccola animazione del clic).
static PRESSED: Mutex<Option<(Action, u64)>> = Mutex::new(None);
/// Quanto dura l'animazione del clic, in millisecondi.
const PRESS_MS: u64 = 160;

/// Disegna i tasti (sopra la schermata) e il nome di quello sotto il puntatore.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, open: &Open, mouse: [f32; 2]) {
    let now = host.millis();
    let pressed = PRESSED.lock().ok().and_then(|p| *p).filter(|(_, at)| now.saturating_sub(*at) < PRESS_MS);
    let empty = Text::literal("");
    let mut hovered = None;
    for (rect, action) in layout(open) {
        let over = inside(rect, mouse);
        let down = pressed.is_some_and(|(a, _)| a == action);
        if over {
            hovered = Some(action);
        }
        let _ = draw.widget_button(rect, &empty, true, over || down);
        // L'icona (7x7 con l'ombra = 8x8) al centro; premuto, scende di un pixel.
        let dip = if down { 1 } else { 0 };
        let _ = draw.gui_paint(&[GuiDraw::Sprite {
            sprite: action.icon().into(),
            x: rect[0] as i32 + 2,
            y: rect[1] as i32 + 2 + dip,
            w: 8,
            h: 8,
            region: None,
            color: WHITE,
            blend: Blend::Textured,
        }]);
    }
    if let Some(action) = hovered {
        let _ = draw.gui_tooltip(&[Text::literal(action.label(host))], mouse);
    }
}

/// Un clic sinistro sulla schermata: se e' su un tasto, l'azione va in coda (e il clic e' nostro).
pub fn press(host: &dyn ClientHost, open: &Open, mouse: [f32; 2]) -> bool {
    let Some((_, action)) = layout(open).into_iter().find(|(rect, _)| inside(*rect, mouse)) else {
        return false;
    };
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
    if let Ok(mut p) = PRESSED.lock() {
        *p = Some((action, host.millis()));
    }
    invmenu::push(Intent::Button(action));
    true
}

// ============================================================================ le azioni

/// Fa l'azione con clic veri. Vero se ha cliccato qualcosa (allora parte l'animazione).
pub fn run(host: &mut dyn ClientHost, open: &Open, action: Action) -> bool {
    // Come tutti i tasti di Quark: con qualcosa attaccato al cursore non si fa niente.
    if open.carried(host).is_some() {
        return false;
    }
    let storage = open.storage();
    let main = open.player(9..36);
    let everyone = open.player(0..36);
    let clicks: Vec<MenuClick> = match action {
        Action::SortStorage => sort_clicks(host, open, &storage),
        Action::SortInventory => sort_clicks(host, open, &main),
        // Shift+clic su ogni casella dell'inventario (non la barra veloce): va nella cassa.
        Action::Deposit => quick_moves(host, open, &main, |_| true),
        Action::SmartDeposit => {
            let known = stacks(host, open, &storage);
            quick_moves(host, open, &main, |s| known.iter().any(|k| same(k, s)))
        }
        Action::Restock => {
            let mine = stacks(host, open, &everyone);
            quick_moves(host, open, &storage, |s| mine.iter().any(|k| same(k, s)))
        }
        Action::Extract => quick_moves(host, open, &storage, |_| true),
    };
    invmenu::click(host, open, &clicks)
}

/// Le pile (non vuote) di queste caselle.
fn stacks(host: &dyn ClientHost, open: &Open, slots: &[Slot]) -> Vec<ItemStack> {
    slots.iter().filter_map(|s| open.item(host, s.index)).collect()
}

/// Uno shift+clic su ogni casella piena che `keep` approva.
fn quick_moves(host: &dyn ClientHost, open: &Open, slots: &[Slot], keep: impl Fn(&ItemStack) -> bool) -> Vec<MenuClick> {
    slots
        .iter()
        .filter(|s| open.item(host, s.index).is_some_and(|stack| keep(&stack)))
        .map(|s| MenuClick::QuickMove { slot: s.index })
        .collect()
}

/// I clic sinistri che ordinano `slots` (il piano di `sorting::plan`, tradotto in caselle del menu).
fn sort_clicks(host: &dyn ClientHost, open: &Open, slots: &[Slot]) -> Vec<MenuClick> {
    // Ogni oggetto diverso diventa un numero (`key`), con quello che serve per ordinarlo.
    let mut kinds: Vec<(ItemStack, Rank)> = Vec::new();
    let mut cells = Vec::with_capacity(slots.len());
    for slot in slots {
        let cell = open.item(host, slot.index).map(|stack| {
            let key = match kinds.iter().position(|(k, _)| same(k, &stack)) {
                Some(key) => key,
                None => {
                    kinds.push((stack.clone(), rank(host, &stack)));
                    kinds.len() - 1
                }
            };
            Cell { key, count: stack.count(), max: max_stack(host, &stack) }
        });
        cells.push(cell);
    }
    let order = |a: &Cell, b: &Cell| kinds[a.key].1.cmp(&kinds[b.key].1);
    sorting::plan(&cells, order)
        .into_iter()
        .map(|i| MenuClick::Pickup { slot: Some(slots[i].index), button: MouseButton::Left })
        .collect()
}

/// Dove va un oggetto nell'ordine (come Quark: cibo, torce, attrezzi, armature, armi, frecce,
/// pozioni, carrelli e binari, coloranti, poi tutto il resto nell'ordine del gioco).
///
/// CONCETTO RUST - `#[derive(PartialOrd, Ord)]` su una struct: Rust confronta i campi uno dopo
/// l'altro, nell'ordine in cui sono scritti (prima `group`, a parita' `sub`, poi `order`...).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    group: u8,
    sub: u8,
    order: u32,
    id: String,
    name: String,
}

fn rank(host: &dyn ClientHost, stack: &ItemStack) -> Rank {
    let item = stack.item();
    let id = item.id(host);
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p).to_string();
    let has = |component: &str| host.item_default_component(item, component).is_some();
    let ends = |s: &str| path.ends_with(s);
    let (group, sub) = if has("minecraft:food") && !path.contains("potion") {
        (0, 0)
    } else if ends("torch") {
        (1, 0)
    } else if ends("_pickaxe") {
        (2, 0)
    } else if ends("_shovel") {
        (2, 1)
    } else if ends("_axe") {
        (2, 2)
    } else if ends("_sword") || ends("_spear") {
        (2, 3)
    } else if ends("_hoe")
        || ["shears", "flint_and_steel", "fishing_rod", "brush", "spyglass", "compass", "recovery_compass", "clock", "lead", "name_tag"]
            .contains(&path.as_str())
        || ends("_on_a_stick")
    {
        (2, 4)
    } else if let Some(sub) = armor_slot(&path) {
        (3, sub)
    } else if ["bow", "crossbow", "trident", "mace", "shield"].contains(&path.as_str()) {
        (4, 0)
    } else if ends("arrow") {
        (5, 0)
    } else if path.contains("potion") {
        (6, 0)
    } else if ends("minecart") {
        (7, 0)
    } else if ends("rail") {
        (7, 1)
    } else if ends("_dye") {
        (8, 0)
    } else {
        (9, 0)
    };
    Rank { group, sub, order: registry_order(item), id, name: host.hover_name(stack) }
}

/// Elmo, corazza, gambali, stivali (in quest'ordine), per gli oggetti da indossare.
fn armor_slot(path: &str) -> Option<u8> {
    if path.ends_with("_helmet") {
        Some(0)
    } else if path.ends_with("_chestplate") || path == "elytra" {
        Some(1)
    } else if path.ends_with("_leggings") {
        Some(2)
    } else if path.ends_with("_boots") {
        Some(3)
    } else {
        None
    }
}

/// Il posto dell'oggetto nel registro del gioco (lo stesso ordine con cui Minecraft li elenca:
/// pietra, granito, diorite... cosi' le cose simili finiscono vicine). L'API non lo dice in
/// chiaro, ma la "chiave" dell'oggetto e' proprio quel numero: lo leggiamo dalla sua scritta
/// di debug (`ItemKey(123)`).
fn registry_order(item: ItemKey) -> u32 {
    let text = format!("{item:?}");
    text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasti_sopra_la_riga() {
        // La prima riga di una cassa: caselle in x = 8 + 18*i (16 di lato), y = 18.
        let corner = [8.0 + 18.0 * 8.0 + 16.0 + 1.0, 18.0];
        assert_eq!(button_at(corner, 0), [158.0, 5.0, 11.0, 11.0]);
        assert_eq!(button_at(corner, 1), [146.0, 5.0, 11.0, 11.0]);
    }

    #[test]
    fn ordine_delle_armature() {
        assert_eq!(armor_slot("diamond_helmet"), Some(0));
        assert_eq!(armor_slot("elytra"), Some(1));
        assert_eq!(armor_slot("iron_boots"), Some(3));
        assert_eq!(armor_slot("stone"), None);
    }
}
