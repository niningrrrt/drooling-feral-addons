//! BlockViewer esteso: un secondo riquadro, subito sotto quello della Drooling Feral, con quello
//! che il BlockViewer non dice.
//! - Blocchi: quanto e' cresciuta una pianta, e l'attrezzo giusto per romperlo (verde se ce l'hai
//!   in mano, rosso se quello in mano non basta).
//! - Creature: nome e distanza. La vita no: il gioco non la manda al client per le creature
//!   (solo la tua), quindi una mod solo client non puo' leggerla.

use mod_api::prelude::*;
use mod_api::*;

use crate::enabled;
use crate::layout::{self, Layout};
use crate::ui::{self, GOLD, GRAY, GREEN, Panel, RED, WHITE, tr};

/// Dove finisce in basso il riquadro della Drooling Feral (in alto a 4 pixel, alto 28).
const BELOW_BLOCKVIEWER: f32 = 36.0;
/// Senza la Drooling Feral (o per le creature, che lei non mostra) partiamo dall'alto.
const TOP: f32 = 4.0;
/// Quanto e' alto il BlockViewer della Drooling Feral (alla grandezza 1).
pub const BLOCKVIEWER_HEIGHT: f32 = 28.0;

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, layout: &Layout) {
    if !enabled(host, "block_info") || !host.playing() {
        return;
    }
    let (lines, under_blockviewer) = match host.crosshair_target() {
        Some(CrosshairTarget::Block { state, .. }) => {
            (block_lines(host, state), host.is_loaded("dfh_drooling_feral"))
        }
        Some(CrosshairTarget::Entity { entity, .. }) => (entity_lines(host, entity), false),
        _ => return,
    };
    if lines.is_empty() {
        return;
    }
    let panel = Panel::lines(draw, &lines);
    let screen = draw.size();
    ui::show(draw, layout, layout::LOOKAT, &panel, |[w, _]| {
        // Sotto il BlockViewer, anche se il giocatore l'ha spostato (alto 28 alla grandezza 1).
        let (center_x, y) = match layout.get(layout::BLOCKVIEWER) {
            Some(place) if under_blockviewer => {
                let top = layout::top_left(place, [0.0, BLOCKVIEWER_HEIGHT], screen)[1];
                (place.cx * screen[0], top + BLOCKVIEWER_HEIGHT * place.scale + 4.0)
            }
            _ => (screen[0] / 2.0, if under_blockviewer { BELOW_BLOCKVIEWER } else { TOP }),
        };
        Some([(center_x - w / 2.0).clamp(0.0, (screen[0] - w).max(0.0)).floor(), y])
    });
}

/// Il riquadro per l'editor: quello vero se guardi qualcosa, altrimenti un esempio.
pub fn editor_panel(host: &dyn ClientHost, draw: &dyn DrawContext) -> Option<Panel> {
    if !enabled(host, "block_info") {
        return None;
    }
    let lines = match host.crosshair_target() {
        Some(CrosshairTarget::Block { state, .. }) => block_lines(host, state),
        Some(CrosshairTarget::Entity { entity, .. }) => entity_lines(host, entity),
        _ => Vec::new(),
    };
    let lines = if lines.is_empty() {
        let label = tr(host, "look.tool", "Tool");
        let tool = tr(host, "look.tool.pickaxe", "Pickaxe");
        vec![(format!("{label}: {tool}"), GRAY)]
    } else {
        lines
    };
    Some(Panel::lines(draw, &lines))
}

// ============================================================================ blocchi

fn block_lines(host: &dyn ClientHost, state: BlockState) -> Vec<(String, u32)> {
    let mut lines = Vec::new();
    let block = state.block();
    let id = block.id(host);
    if matches!(id.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:barrier") {
        return lines;
    }
    // --- crescita: "Crescita: 57%" o "Matura".
    if let Some(max) = max_age(&id) {
        let age = host.block_state_string(state).as_deref().and_then(|text| property(text, "age"));
        if let Some(age) = age {
            if age >= max {
                lines.push((tr(host, "look.mature", "Fully grown"), GREEN));
            } else {
                let label = tr(host, "look.growth", "Growth");
                lines.push((format!("{label}: {}%", age * 100 / max), GOLD));
            }
        }
    }
    // --- attrezzo: "Attrezzo: Piccone (Ferro+)".
    if let Some((tool_key, tool_name)) = best_tool(host, block) {
        let tier = needed_tier(host, block);
        let tool = tr(host, &format!("look.tool.{tool_key}"), tool_name);
        let label = tr(host, "look.tool", "Tool");
        let text = match tier {
            Some((tier_key, tier_name)) => {
                format!("{label}: {tool} ({}+)", tr(host, &format!("look.tier.{tier_key}"), tier_name))
            }
            None => format!("{label}: {tool}"),
        };
        let color = match held_tool_fits(host, block, tool_key) {
            Some(true) => GREEN,
            Some(false) if tier.is_some() => RED,
            _ => GRAY,
        };
        lines.push((text, color));
    }
    lines
}

/// L'eta' massima delle piante che crescono per eta' (`age`), `None` per gli altri blocchi.
pub(crate) fn max_age(id: &str) -> Option<u32> {
    Some(match id {
        "minecraft:wheat" | "minecraft:carrots" | "minecraft:potatoes" => 7,
        "minecraft:melon_stem" | "minecraft:pumpkin_stem" => 7,
        "minecraft:beetroots" | "minecraft:nether_wart" | "minecraft:sweet_berry_bush" => 3,
        "minecraft:pitcher_crop" => 4,
        "minecraft:cocoa" => 2,
        "minecraft:torchflower_crop" => 1,
        _ => return None,
    })
}

/// Il valore numerico di una proprieta' in "minecraft:wheat[age=3,...]".
pub(crate) fn property(state: &str, name: &str) -> Option<u32> {
    let inside = state.split_once('[')?.1.strip_suffix(']')?;
    inside
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .and_then(|(_, value)| value.parse().ok())
}

/// I quattro attrezzi: (chiave di traduzione, nome inglese, parte finale dell'id dell'oggetto).
const TOOLS: [(&str, &str, &str); 4] = [
    ("pickaxe", "Pickaxe", "_pickaxe"),
    ("axe", "Axe", "_axe"),
    ("shovel", "Shovel", "_shovel"),
    ("hoe", "Hoe", "_hoe"),
];

/// L'attrezzo che rompe il blocco piu' in fretta, dai tag `minecraft:mineable/...`.
fn best_tool(host: &dyn ClientHost, block: BlockKey) -> Option<(&'static str, &'static str)> {
    TOOLS
        .iter()
        .find(|(key, ..)| host.block_in_tag(block, &format!("minecraft:mineable/{key}")) == Some(true))
        .map(|&(key, name, _)| (key, name))
}

/// Il materiale minimo per avere il drop, dai tag `minecraft:needs_..._tool`.
fn needed_tier(host: &dyn ClientHost, block: BlockKey) -> Option<(&'static str, &'static str)> {
    [("diamond", "Diamond"), ("iron", "Iron"), ("stone", "Stone")]
        .into_iter()
        .find(|(tier, _)| host.block_in_tag(block, &format!("minecraft:needs_{tier}_tool")) == Some(true))
}

/// `Some(true)` se l'oggetto in mano e' l'attrezzo giusto e di un materiale che basta,
/// `Some(false)` se no, `None` se non si sa (nessun giocatore).
fn held_tool_fits(host: &dyn ClientHost, block: BlockKey, tool_key: &str) -> Option<bool> {
    let living = host.living(host.camera_entity()?)?;
    let Some(held) = living.equipment(host, EquipmentSlot::MainHand) else { return Some(false) };
    let held_id = held.item().id(host);
    let suffix = TOOLS.iter().find(|(key, ..)| *key == tool_key)?.2;
    // "minecraft:iron_pickaxe" -> materiale "iron".
    let Some(material) = held_id.split_once(':').and_then(|(_, path)| path.strip_suffix(suffix)) else {
        return Some(false);
    };
    // Il gioco ha un tag per i blocchi che ogni materiale NON puo' rompere bene.
    let incorrect = host.block_in_tag(block, &format!("minecraft:incorrect_for_{material}_tool"));
    Some(incorrect != Some(true))
}

// ============================================================================ creature

fn entity_lines(host: &dyn ClientHost, entity: EntityRef) -> Vec<(String, u32)> {
    let Some(name) = entity.name(host) else { return Vec::new() };
    let mut lines = vec![(name, WHITE)];
    if let (Some(me), Some(it)) = (ui::player_position(host), entity.position(host)) {
        let d = ((me[0] - it[0]).powi(2) + (me[1] - it[1]).powi(2) + (me[2] - it[2]).powi(2)).sqrt();
        lines.push((format!("{d:.1} m"), GRAY));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_delle_piante() {
        assert_eq!(property("minecraft:wheat[age=3]", "age"), Some(3));
        assert_eq!(property("minecraft:cocoa[age=2,facing=north]", "age"), Some(2));
        assert_eq!(property("minecraft:stone", "age"), None);
        assert_eq!(max_age("minecraft:wheat"), Some(7));
        assert_eq!(max_age("minecraft:stone"), None);
    }
}
