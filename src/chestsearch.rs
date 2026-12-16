//! **Ricerca nelle casse** (come la "Chest Searching" di Quark): una barra di ricerca in alto a
//! sinistra, appena sopra la finestra di una cassa (barile, shulker, cassa di fine, tramoggia...).
//!
//! - Scrivi un nome (o un pezzo): le caselle con quell'oggetto si illuminano un po' e il loro
//!   numeretto diventa giallo, tutte le altre (anche quelle vuote) si sbiadiscono. Vale anche per il
//!   tuo inventario sotto la cassa.
//! - Trova anche: l'id dell'oggetto (`diamond` trova "Spada di diamante"), gli incantesimi
//!   (`mending` / "riparazione" trova il libro incantato) e quello che c'e' DENTRO shulker e bundle.
//! - Il testo RESTA: apri un'altra cassa e la ricerca e' ancora li', finche' non la cancelli.
//! - Clic sulla barra = scrivi; clic destro = cancella; Ctrl+F = scrivi senza mouse;
//!   INVIO = smetti di scrivere (il testo resta); ESC chiude la cassa come sempre.
//!   Mentre scrivi, i tasti non fanno altro (E non chiude la cassa, i numeri non spostano oggetti).
//!
//! PRESTAZIONI: le caselle si ricontrollano solo quando cambia il testo o ogni `REFRESH_MS`, non a
//! ogni fotogramma; senza testo non si fa nessun controllo.

use std::sync::Mutex;

use mod_api::client::widgets::{Outcome, TextField, WidgetId, Widgets};
use mod_api::*;

use crate::invmenu::{self, Open};
use crate::ui::tr;

/// Altezza e larghezza della barra, in pixel della GUI.
const HEIGHT: f32 = 12.0;
const WIDTH: f32 = 100.0;
/// Quanti caratteri al massimo.
const MAX_LEN: usize = 40;
/// Ogni quanto si ricontrollano le caselle (gli oggetti si spostano anche da soli: tramogge...).
const REFRESH_MS: u64 = 150;

/// Lo slot che si illumina (bianco leggero, SOTTO l'oggetto).
const LIT: u32 = 0x60FF_FFFF;
/// Lo slot che si sbiadisce (il grigio delle caselle, quasi pieno, SOPRA l'oggetto).
const FADED: u32 = 0xB08B_8B8B;
/// Il numeretto delle pile trovate.
const YELLOW: u32 = 0xFFFF_FF55;

struct Search {
    widgets: Widgets,
    field: WidgetId,
    /// Le caselle gia' controllate: (rettangolo, trovata?, quanti oggetti).
    hits: Vec<([f32; 4], bool, u32)>,
    /// Per quale testo e quando le abbiamo controllate.
    checked_for: String,
    checked_at: u64,
}

/// CONCETTO RUST - una `static` con dentro un `Option`: all'avvio non c'e' niente (`None`), la barra
/// nasce la prima volta che serve. Il `Mutex` la protegge perche' gli hook la toccano uno alla volta.
static SEARCH: Mutex<Option<Search>> = Mutex::new(None);

/// Esegue `f` sulla barra (creandola la prima volta).
fn with<R>(f: impl FnOnce(&mut Search) -> R) -> Option<R> {
    let mut guard = SEARCH.lock().ok()?;
    let search = guard.get_or_insert_with(|| {
        let mut widgets = Widgets::new();
        let field = widgets.add_text_field(TextField::new([0.0, 0.0, WIDTH, HEIGHT], MAX_LEN));
        Search { widgets, field, hits: Vec::new(), checked_for: String::new(), checked_at: 0 }
    });
    Some(f(search))
}

/// Vero se c'e' una cassa aperta dove mettere la barra.
fn active(host: &dyn ClientHost, screen: &ScreenView<'_>) -> Option<Open> {
    if !invmenu::usable_screen(screen) || !crate::enabled(host, "chest_search") {
        return None;
    }
    let open = invmenu::open(host)?;
    open.slots.iter().any(|s| s.kind == MenuSlotKind::Storage).then_some(open)
}

/// Dove sta la barra: sopra la finestra, a sinistra. Se sopra non c'e' posto (finestra del gioco
/// bassa), dentro la riga del titolo.
pub(crate) fn field_rect(panel: [f32; 4]) -> [f32; 4] {
    let [x, y, w, _] = panel;
    let width = WIDTH.min(w - 8.0);
    if y >= HEIGHT + 3.0 {
        [x + 2.0, y - HEIGHT - 1.0, width, HEIGHT]
    } else {
        [x + 7.0, y + 3.0, width, HEIGHT]
    }
}

fn inside(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] < rect[0] + rect[2] && p[1] >= rect[1] && p[1] < rect[1] + rect[3]
}

/// Il testo cercato, pulito (minuscolo, senza spazi ai lati).
fn query(search: &Search) -> String {
    search.widgets.text_field(search.field).map(|f| f.value().trim().to_lowercase()).unwrap_or_default()
}

// ============================================================================ disegno

/// SOTTO gli oggetti: aggiorna le caselle trovate e illumina le loro caselle.
pub fn draw_background(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Some(open) = active(host, screen) else { return };
    let _ = with(|search| {
        refresh(host, &open, search);
        for (rect, found, _) in &search.hits {
            if *found {
                draw.fill([rect[0], rect[1], 16.0, 16.0], LIT);
            }
        }
    });
}

/// SOPRA gli oggetti (ma sotto i tooltip): sbiadisce le altre caselle, numeri gialli, e la barra.
pub fn draw_foreground(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Some(_open) = active(host, screen) else { return };
    let _ = with(|search| {
        for (rect, found, count) in &search.hits {
            if !*found {
                draw.fill([rect[0], rect[1], 16.0, 16.0], FADED);
            } else if *count > 1 {
                // Lo stesso punto del numero vanilla (`renderItemDecorations`): sopra, in giallo.
                let text = count.to_string();
                let w = draw.text_width(&text);
                draw.text(&text, [rect[0] + 17.0 - w, rect[1] + 9.0], YELLOW, true);
            }
        }
        let rect = field_rect(screen.rect);
        let focused = search.widgets.focused() == Some(search.field);
        let placeholder = tr(host, "inv.search", "Search...");
        if let Some(field) = search.widgets.text_field_mut(search.field) {
            field.rect = rect;
            // Vuota e senza cursore: la scritta grigia "Cerca...".
            field.suggestion = (field.value().is_empty() && !focused).then_some(placeholder);
        }
        let _ = search.widgets.draw(draw, host, screen.mouse);
    });
}

/// Sopra tutto: il nome della barra quando ci passi sopra col mouse.
pub fn draw_tooltip(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if active(host, screen).is_none() || !inside(field_rect(screen.rect), screen.mouse) {
        return;
    }
    let focused = with(|s| s.widgets.focused() == Some(s.field)).unwrap_or(false);
    if !focused {
        let line = tr(host, "inv.search_help", "Search (right click: clear, Ctrl+F)");
        let _ = draw.gui_tooltip(&[Text::literal(line)], screen.mouse);
    }
}

/// Ricontrolla le caselle se e' cambiato il testo o e' passato `REFRESH_MS`.
fn refresh(host: &dyn ClientHost, open: &Open, search: &mut Search) {
    let q = query(search);
    if q.is_empty() {
        search.hits.clear();
        search.checked_for.clear();
        return;
    }
    let now = host.millis();
    if q == search.checked_for && now.saturating_sub(search.checked_at) < REFRESH_MS {
        return;
    }
    search.hits = open
        .slots
        .iter()
        // Tutte le caselle della cassa e del giocatore (anche la barra veloce, che il gioco non
        // sempre segna come "del giocatore").
        .filter(|s| !matches!(s.kind, MenuSlotKind::Result | MenuSlotKind::CraftingGrid))
        .map(|s| match open.item(host, s.index) {
            Some(stack) => (s.rect, matches_stack(host, &stack, &q, 0), stack.count()),
            None => (s.rect, false, 0),
        })
        .collect();
    search.checked_for = q;
    search.checked_at = now;
}

/// Vero se la pila (o quello che contiene) corrisponde al testo `q` (gia' minuscolo).
fn matches_stack(host: &dyn ClientHost, stack: &ItemStack, q: &str, depth: u8) -> bool {
    if host.hover_name(stack).to_lowercase().contains(q) {
        return true;
    }
    let id = stack.item().id(host);
    if text_matches(&id, q) {
        return true;
    }
    // Incantesimi e contenuto: servono i componenti (un po' piu' cari: solo se il nome non basta).
    let Some(nbt) = stack.to_nbt(host) else { return false };
    let nbt = Tag::Compound(nbt);
    let Some(components) = nbt.get("components") else { return false };
    for key in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        if let Some(Tag::Compound(map)) = components.get(key).map(levels) {
            for enchantment in map.keys() {
                // Le chiavi NBT sono testo "alla Java" (UTF-16): lo convertiamo.
                let enchantment = enchantment.to_string_lossy();
                if text_matches(&enchantment, q) {
                    return true;
                }
                let lang = format!("enchantment.{}", enchantment.replace(':', "."));
                if host.translate(&lang).is_some_and(|name| name.to_lowercase().contains(q)) {
                    return true;
                }
            }
        }
    }
    // Dentro shulker e bundle (un livello solo: una shulker dentro un bundle non si apre).
    if depth == 0 {
        for key in ["minecraft:container", "minecraft:bundle_contents"] {
            if let Some(Tag::List(entries)) = components.get(key) {
                for entry in entries.iter() {
                    // Shulker: `{slot, item: {...}}`; bundle: direttamente `{id, count}`.
                    let item = match entry.get("item") {
                        Some(Tag::Compound(item)) => item,
                        _ => match entry {
                            Tag::Compound(item) => item,
                            _ => continue,
                        },
                    };
                    if let Some(inner) = ItemStack::from_nbt(host, item) {
                        if matches_stack(host, &inner, q, depth + 1) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Gli incantesimi: `{"minecraft:mending": 1}` (o il vecchio `{levels: {...}}`).
fn levels(tag: &Tag) -> &Tag {
    tag.get("levels").unwrap_or(tag)
}

/// `minecraft:diamond_sword` corrisponde a "diamond", "diamond sword", "sword"...
pub(crate) fn text_matches(id: &str, q: &str) -> bool {
    let path = id.split_once(':').map_or(id, |(_, p)| p);
    path.contains(q) || path.replace('_', " ").contains(q)
}

// ============================================================================ input

/// Un tasto del mouse giu'. Vero = il clic e' nostro (sulla barra).
pub fn press(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32, modifiers: u32) -> bool {
    if active(host, screen).is_none() {
        return false;
    }
    let rect = field_rect(screen.rect);
    with(|search| {
        if !inside(rect, screen.mouse) {
            // Clic altrove: si smette di scrivere (il clic va avanti normalmente).
            search.widgets.set_focus(host, None);
            return false;
        }
        if button == 1 {
            // Destro: cancella e scrivi da capo.
            if let Some(field) = search.widgets.text_field_mut(search.field) {
                field.set_value("");
            }
            search.widgets.set_focus(host, Some(search.field));
            return true;
        }
        if let Some(field) = search.widgets.text_field_mut(search.field) {
            field.rect = rect;
        }
        search.widgets.mouse_pressed(host, screen.mouse, button, modifiers);
        true
    })
    .unwrap_or(false)
}

/// Un tasto giu'. Vero = e' nostro (la cassa non lo vede).
pub fn key(host: &dyn ClientHost, screen: &ScreenView<'_>, key: &str, modifiers: u32) -> bool {
    if active(host, screen).is_none() {
        return false;
    }
    with(|search| {
        let focused = search.widgets.focused() == Some(search.field);
        if !focused {
            // Ctrl+F: scrivi senza toccare il mouse.
            if key == "key.keyboard.f" && modifiers & 2 != 0 {
                search.widgets.set_focus(host, Some(search.field));
                return true;
            }
            return false;
        }
        if key == "key.keyboard.escape" {
            // ESC chiude la cassa come sempre (il testo resta).
            search.widgets.set_focus(host, None);
            return false;
        }
        match search.widgets.key_pressed(host, key, modifiers) {
            Outcome::Submitted(_) => search.widgets.set_focus(host, None),
            Outcome::Changed(_) => search.checked_at = 0,
            _ => {}
        }
        // Mentre scrivi nessun tasto fa altro: E non chiude, i numeri non spostano oggetti...
        true
    })
    .unwrap_or(false)
}

/// Un carattere scritto. Vero = e' nostro.
pub fn typed(host: &dyn ClientHost, screen: &ScreenView<'_>, c: char) -> bool {
    if active(host, screen).is_none() {
        return false;
    }
    with(|search| {
        if search.widgets.focused() != Some(search.field) {
            return false;
        }
        search.widgets.char_typed(host, c);
        true
    })
    .unwrap_or(false)
}

/// La cassa si chiude: si smette di scrivere, ma il testo resta per la prossima.
pub fn closed(host: &dyn ClientHost) {
    if let Ok(mut guard) = SEARCH.lock() {
        if let Some(search) = guard.as_mut() {
            search.widgets.set_focus(host, None);
            search.hits.clear();
            search.checked_at = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_e_parole() {
        assert!(text_matches("minecraft:diamond_sword", "diamond"));
        assert!(text_matches("minecraft:diamond_sword", "diamond sword"));
        assert!(text_matches("minecraft:diamond_sword", "sword"));
        assert!(!text_matches("minecraft:diamond_sword", "minecraft"));
        assert!(!text_matches("minecraft:stone", "dirt"));
    }

    #[test]
    fn barra_sopra_la_finestra() {
        // Cassa grande al centro: la barra sta sopra, a sinistra.
        assert_eq!(field_rect([100.0, 50.0, 176.0, 222.0]), [102.0, 37.0, 100.0, 12.0]);
        // Finestra attaccata al bordo in alto: dentro la riga del titolo.
        assert_eq!(field_rect([100.0, 2.0, 176.0, 222.0]), [107.0, 5.0, 100.0, 12.0]);
    }
}
