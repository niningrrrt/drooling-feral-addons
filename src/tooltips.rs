//! Tooltip migliori:
//! - **Durabilita'**: "Durabilita': 200 / 250" sugli oggetti che si consumano (F3+H la mostra gia',
//!   quindi con F3+H non la ripetiamo).
//! - **Cibo**: quanta fame toglie e quanta saturazione da'.
//! - **Shulker box**: dentro il tooltip, la griglia 9x3 con il contenuto, come in una cassa.

use mod_api::text::{TextContent, TextStyle};
use mod_api::*;

use crate::enabled;
use crate::ui::tr;

// ============================================================================ righe

pub fn add_lines(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    if !enabled(host, "tooltips") {
        return;
    }
    let item = event.stack.item();

    if !event.advanced {
        if let Some(max) = host.max_damage(item).filter(|&max| max > 0) {
            let left = max.saturating_sub(event.stack.damage());
            let label = tr(host, "tooltip.durability", "Durability");
            let color = durability_color(left as f32 / max as f32);
            event.lines.push((styled(format!("{label}: {left} / {max}"), color), u32::MAX));
        }
    }

    if let Some((nutrition, saturation)) = food(host, item) {
        let hunger = tr(host, "tooltip.food", "Food");
        let sat = tr(host, "tooltip.saturation", "Saturation");
        let text = format!("{hunger}: {nutrition}  {sat}: {saturation:.1}");
        event.lines.push((styled(text, "gold"), u32::MAX));
    }
}

/// Un testo con un colore per nome ("gold", "red"...), come la Drooling Feral in chat.
fn styled(text: String, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    Text::literal(text).with_style(style)
}

fn durability_color(fraction: f32) -> &'static str {
    if fraction > 0.5 {
        "green"
    } else if fraction > 0.2 {
        "yellow"
    } else {
        "red"
    }
}

/// Fame e saturazione dal componente `minecraft:food` dell'oggetto, se si mangia.
fn food(host: &dyn ClientHost, item: ItemKey) -> Option<(i32, f32)> {
    let food = host.item_default_component(item, "minecraft:food")?;
    let nutrition = match food.get("nutrition")? {
        Tag::Int(value) => *value,
        _ => return None,
    };
    let saturation = match food.get("saturation") {
        // CONCETTO RUST - `from_bits`: il Float dell'NBT arriva come i suoi 32 bit grezzi.
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    };
    Some((nutrition, saturation))
}

// ============================================================================ shulker box

/// Lato di una casella, come nei menu.
const SLOT: f32 = 18.0;
const COLUMNS: usize = 9;
const ROWS: usize = 3;
/// Spazio sopra la griglia, tra le righe di testo e le caselle.
const GAP: f32 = 2.0;

/// Il "pezzo" attaccato a tutte le shulker box (tag `minecraft:shulker_boxes`): mette la griglia
/// 9x3 *dentro* il tooltip vanilla, come fa il gioco con i bundle. Sfondo, cornice e posto sullo
/// schermo li gestisce il gioco, quindi niente si accavalla.
pub struct ShulkerPreview;

#[mod_api::horizon_part]
impl ItemPart for ShulkerPreview {
    /// Quanto spazio chiede la griglia nel tooltip; `None` (niente griglia) se e' vuota o spenta.
    fn tooltip_component(&self, host: &dyn ClientHost, event: &mut TooltipComponentEvent<'_>) -> Option<[f32; 2]> {
        if !enabled(host, "shulker_preview") || shulker_contents(host, event.stack).is_empty() {
            return None;
        }
        Some([COLUMNS as f32 * SLOT, GAP + ROWS as f32 * SLOT])
    }

    /// La griglia, a partire da `origin` (il bordo sinistro del tooltip, sotto il testo).
    fn tooltip_component_draw(&self, host: &dyn ClientHost, event: &mut TooltipComponentDrawEvent<'_>) {
        let contents = shulker_contents(host, event.stack);
        let [left, top] = event.origin;
        let top = top + GAP;
        let draw = &mut *event.draw;
        for i in 0..COLUMNS * ROWS {
            let x = left + (i % COLUMNS) as f32 * SLOT;
            let y = top + (i / COLUMNS) as f32 * SLOT;
            slot(draw, x, y);
        }
        for (i, item) in &contents {
            if *i >= COLUMNS * ROWS {
                continue;
            }
            let x = left + (i % COLUMNS) as f32 * SLOT + 1.0;
            let y = top + (i / COLUMNS) as f32 * SLOT + 1.0;
            let count = (item.count() > 1).then(|| item.count().to_string());
            draw.gui_draw_item_with(item, [x, y], count.as_deref());
        }
    }
}

/// Una casella come quelle dei menu vanilla: bordo scuro in alto e a sinistra, chiaro in basso e
/// a destra, grigia dentro. Solo rettangoli pieni: niente sprite che un pacchetto puo' non avere.
fn slot(draw: &mut dyn DrawContext, x: f32, y: f32) {
    draw.fill([x, y, SLOT, SLOT], 0xFF37_3737);
    draw.fill([x + 1.0, y + 1.0, SLOT - 1.0, SLOT - 1.0], 0xFFFF_FFFF);
    draw.fill([x + 1.0, y + 1.0, SLOT - 2.0, SLOT - 2.0], 0xFF8B_8B8B);
}

/// Con la griglia accesa, le righe vanilla "64 x Shulker Shell" e "and 11 more..." ripetono la
/// stessa cosa: le togliamo, in ogni lingua.
pub fn hide_container_lines(host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
    if !enabled(host, "shulker_preview") || !event.stack.item().id(host).ends_with("shulker_box") {
        return;
    }
    let mut contents = shulker_contents(host, event.stack);
    if contents.is_empty() {
        return;
    }
    // Il gioco le scrive gia' tradotte ("64 x Diamond"): le riconosciamo dalla posizione e dai
    // numeri. Vanilla mostra le prime 5 pile in ordine di casella, poi "e altre N...".
    contents.sort_by_key(|(slot, _)| *slot);
    let counts: Vec<String> =
        contents.iter().take(LISTED).map(|(_, item)| item.count().to_string()).collect();
    let more = contents.len().saturating_sub(LISTED);
    let texts: Vec<String> = event.lines.iter().map(|(text, _)| plain(text)).collect();
    if let Some(range) = container_lines(&texts, &counts, more) {
        event.lines.drain(range);
    }
}

/// Quante pile elenca vanilla nel tooltip di un contenitore.
const LISTED: usize = 5;

/// Dove sono le righe del contenuto: dopo il nome (riga 0), una riga per pila con il suo numero,
/// piu' l'ultima con il numero di pile in piu' se ce ne sono.
pub(crate) fn container_lines(texts: &[String], counts: &[String], more: usize) -> Option<std::ops::Range<usize>> {
    let start = (1..texts.len()).find(|&start| {
        counts.iter().enumerate().all(|(i, count)| texts.get(start + i).is_some_and(|text| has_number(text, count)))
    })?;
    let mut end = start + counts.len();
    if more > 0 && texts.get(end).is_some_and(|text| has_number(text, &more.to_string())) {
        end += 1;
    }
    Some(start..end)
}

/// Vero se `number` compare nel testo come numero intero a se' ("64 x Diamond" ha 64, non 6).
fn has_number(text: &str, number: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit()).any(|word| word == number)
}

/// Il testo semplice di una riga, con i pezzi figli.
fn plain(text: &Text) -> String {
    let own = match &text.content {
        TextContent::Literal(s) => s.clone(),
        TextContent::Translatable { key, fallback, .. } => fallback.clone().unwrap_or_else(|| key.clone()),
        _ => String::new(),
    };
    text.children.iter().fold(own, |acc, child| acc + &plain(child))
}

/// Il contenuto di una shulker box: (casella, oggetto), dal componente `minecraft:container`
/// (`{components: {"minecraft:container": [{slot: 0, item: {id, count, ...}}, ...]}}`).
fn shulker_contents(host: &dyn ClientHost, stack: &ItemStack) -> Vec<(usize, ItemStack)> {
    let Some(nbt) = stack.to_nbt(host) else { return Vec::new() };
    let nbt = Tag::Compound(nbt);
    let Some(Tag::List(entries)) = nbt.get("components").and_then(|c| c.get("minecraft:container")) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let slot = match entry.get("slot")? {
                Tag::Int(slot) => usize::try_from(*slot).ok()?,
                Tag::Byte(slot) => usize::try_from(*slot).ok()?,
                _ => return None,
            };
            let Tag::Compound(item) = entry.get("item")? else { return None };
            Some((slot, ItemStack::from_nbt(host, item)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn righe_del_contenuto() {
        let counts: Vec<String> = ["64", "40", "12", "1", "16"].iter().map(|c| c.to_string()).collect();
        let lines = texts(&["Purple Shulker Box", "64 x Diamond", "40 x Shulker Shell", "12 x Oak Log", "1 x Golden Apple", "16 x Ender Pearl"]);
        assert_eq!(container_lines(&lines, &counts, 0), Some(1..6));
        // Con piu' di 5 pile c'e' anche "and 11 more...".
        let mut more = lines.clone();
        more.push("and 11 more...".into());
        more.push("Lore 3".into());
        assert_eq!(container_lines(&more, &counts, 11), Some(1..7));
        // 6 non e' 64: niente righe sbagliate.
        assert_eq!(container_lines(&texts(&["Box", "6 x Diamond"]), &counts[..1], 0), None);
    }
}
