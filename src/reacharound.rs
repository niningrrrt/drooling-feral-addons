//! **Piazzamento avvolgente** (Reacharound, come Quark): con un blocco in mano puoi piazzarlo
//! DAVANTI al blocco su cui stai (fare un ponte senza abbassarti a guardare la faccia laterale) o
//! SOTTO a un blocco, anche se il mirino non punta niente.
//!
//! Come funziona (lo stesso calcolo di Quark):
//! - Solo quando il mirino colpisce il vuoto e hai un blocco in mano.
//! - **Davanti**: rifaccio il raggio della vista spostato di mezzo blocco ALL'INDIETRO. Se cosi'
//!   tocca un blocco, il posto vuoto subito DAVANTI a quel blocco (nella direzione in cui guardi) e'
//!   il bersaglio.
//! - **Sotto** (solo guardando in basso): rifaccio il raggio spostato di mezzo blocco IN ALTO. Se
//!   tocca un blocco, il posto vuoto SOTTO quel blocco e' il bersaglio.
//! - Il clic destro lo fa il gioco: il mixin `reacharound` (vedi `horizon-mod.toml`), all'inizio di
//!   `use_hand`, quando il gioco non ha un blocco da cliccare usa il nostro bersaglio. Da li' in poi
//!   e' un piazzamento normale (suono, oggetto consumato, pacchetto `UseItemOn` al server), quindi
//!   funziona su qualsiasi server, anche senza la mod.
//! - Accanto al mirino un segno dice dove andra' il blocco: `[ ]` davanti, `- -` sotto.

use std::sync::Mutex;

use mod_api::*;

use crate::enabled;

/// Quanto spostiamo il raggio (mezzo blocco, come Quark).
const LENIENCY: f64 = 0.5;

/// Il bersaglio di questo momento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Il posto vuoto dove va il blocco.
    pub pos: [i32; 3],
    /// La faccia "cliccata" (come numeri: [0,-1,0] = sotto): decide come si gira il blocco
    /// (scale, tronchi...).
    pub face: [i32; 3],
    /// Il punto cliccato: il centro del posto, un po' piu' su per continuare una fila di lastre alte.
    pub point: [f64; 3],
    /// Vero = sotto un blocco, falso = davanti.
    pub vertical: bool,
    /// Quali mani hanno un blocco: (principale, secondaria).
    pub main: bool,
    pub off: bool,
}

static TARGET: Mutex<Option<Target>> = Mutex::new(None);
/// Quanto si vede il segno accanto al mirino (0..1, sfuma), e l'ultimo segno mostrato.
static SIGN: Mutex<(f32, bool, u64)> = Mutex::new((0.0, false, 0));

/// Per il mixin: il bersaglio, se la mano che sta per essere usata (`off` = la secondaria) tiene
/// un blocco. Il mixin non ha `host`: legge quello che abbiamo calcolato qui.
pub fn hit_for(off: bool) -> Option<([i32; 3], [i32; 3], [f64; 3])> {
    let target = (*TARGET.lock().ok()?)?;
    let ok = if off { target.off } else { target.main };
    ok.then_some((target.pos, target.face, target.point))
}

/// Ricalcola il bersaglio (a ogni tick e a ogni fotogramma: la vista si muove).
pub fn update(host: &dyn ClientHost) {
    let target = if enabled(host, "reacharound") { compute(host) } else { None };
    if let Ok(mut t) = TARGET.lock() {
        *t = target;
    }
}

/// Uscendo dal mondo.
pub fn reset() {
    if let Ok(mut t) = TARGET.lock() {
        *t = None;
    }
}

fn compute(host: &dyn ClientHost) -> Option<Target> {
    // Il mirino punta gia' qualcosa: ci pensa il gioco (Quark fa lo stesso).
    if host.observed_screen_id().is_some() || host.crosshair_target().is_some() {
        return None;
    }
    let player = host.local_player()?;
    if player.is_spectator(host).unwrap_or(false) {
        return None;
    }
    let entity = player.entity();
    let living = host.living(entity)?;
    let holds_block = |slot| {
        living
            .equipment(host, slot)
            .is_some_and(|stack| host.item_block(stack.item()).is_some())
    };
    let main = holds_block(EquipmentSlot::MainHand);
    // Come vanilla: la mano secondaria piazza solo se la principale non ha fatto niente; con un
    // oggetto qualsiasi nella principale (una spada) il clic e' suo.
    let off = !main && living.equipment(host, EquipmentSlot::MainHand).is_none() && holds_block(EquipmentSlot::OffHand);
    if !main && !off {
        return None;
    }
    let feet = entity.position(host)?;
    let eye = [feet[0], feet[1] + entity.eye_height(host)?, feet[2]];
    let [yaw, pitch] = entity.rotation(host)?;
    let level = player.level(host)?;
    let creative = player.is_creative(host).unwrap_or(false);
    let reach = if creative { 5.0 } else { 4.5 };
    let look = look_vector(yaw, pitch);
    let ray = look.map(|v| v * reach);

    let found = vertical(host, &level, eye, ray, pitch).or_else(|| horizontal(host, &level, eye, ray, yaw))?;
    let (pos, face, vertical, slab_top) = found;
    let mut point = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
    if slab_top {
        // Continui una fila di lastre ALTE: il clic nella meta' di sopra fa una lastra alta.
        point[1] = pos[1] as f64 + 0.75;
    }
    Some(Target { pos, face, point, vertical, main, off })
}

/// CONCETTO RUST - una funzione che restituisce una TUPLA `(a, b, c, d)`: piu' valori insieme
/// senza dover creare una struct apposta. Chi la chiama la "smonta" con `let (a, b, c, d) = ...`.
type Found = ([i32; 3], [i32; 3], bool, bool);

/// Sotto: solo guardando in basso. Raggio alzato di mezzo blocco; il posto e' sotto il blocco toccato.
fn vertical(host: &dyn ClientHost, level: &LevelRef, eye: [f64; 3], ray: [f64; 3], pitch: f32) -> Option<Found> {
    if pitch < 0.0 {
        return None;
    }
    let from = [eye[0], eye[1] + LENIENCY, eye[2]];
    let hit = clip(host, level, from, ray)?;
    let pos = [hit[0], hit[1] - 1, hit[2]];
    replaceable(host, level, pos).then_some((pos, [0, -1, 0], true, false))
}

/// Davanti: raggio spostato di mezzo blocco indietro; il posto e' davanti al blocco toccato.
fn horizontal(host: &dyn ClientHost, level: &LevelRef, eye: [f64; 3], ray: [f64; 3], yaw: f32) -> Option<Found> {
    let dir = facing(yaw);
    let from = [eye[0] - LENIENCY * dir[0] as f64, eye[1], eye[2] - LENIENCY * dir[2] as f64];
    let hit = clip(host, level, from, ray)?;
    let pos = [hit[0] + dir[0], hit[1], hit[2] + dir[2]];
    if !replaceable(host, level, pos) {
        return None;
    }
    let slab_top = level.block_property(host, hit, "type").is_some_and(|t| t == "top");
    // La faccia "cliccata" e' quella del blocco toccato che guarda verso di te.
    Some((pos, [-dir[0], 0, -dir[2]], false, slab_top))
}

/// Il blocco toccato dal raggio `from` -> `from + ray`, se ce n'e' uno.
fn clip(host: &dyn ClientHost, level: &LevelRef, from: [f64; 3], ray: [f64; 3]) -> Option<[i32; 3]> {
    let to = [from[0] + ray[0], from[1] + ray[1], from[2] + ray[2]];
    let hit = level.clip(host, from, to, ClipBlock::Outline, ClipFluid::None)?;
    (!hit.miss && !hit.world_border).then_some(hit.block)
}

/// Un posto dove un blocco si puo' mettere: aria, acqua, erba alta... (tag vanilla `replaceable`).
fn replaceable(host: &dyn ClientHost, level: &LevelRef, pos: [i32; 3]) -> bool {
    let Some(block) = level.block(host, pos) else { return false };
    host.block_in_tag(block, "minecraft:replaceable").unwrap_or(false)
}

/// La direzione dello sguardo (come `Entity.getViewVector` di Minecraft, angoli in gradi).
fn look_vector(yaw: f32, pitch: f32) -> [f64; 3] {
    let (yaw, pitch) = ((yaw as f64).to_radians(), (pitch as f64).to_radians());
    [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]
}

/// Il punto cardinale piu' vicino allo sguardo (`Direction.fromYRot`): [x, 0, z].
fn facing(yaw: f32) -> [i32; 3] {
    // 0 = sud (+z), 90 = ovest (-x), 180 = nord (-z), 270 = est (+x).
    let quarter = ((yaw as f64 / 90.0).round() as i64).rem_euclid(4);
    match quarter {
        0 => [0, 0, 1],
        1 => [-1, 0, 0],
        2 => [0, 0, -1],
        _ => [1, 0, 0],
    }
}

// ============================================================================ il segno

/// Il segno accanto al mirino: `[   ]` davanti, `-   -` sotto. Compare e sparisce sfumando.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let target = TARGET.lock().ok().and_then(|t| *t);
    let now = host.millis();
    let Ok(mut sign) = SIGN.lock() else { return };
    let (alpha, vertical, last) = *sign;
    let dt = (now.saturating_sub(last).min(100)) as f32 / 1000.0;
    // 0 -> 1 in un decimo di secondo, e indietro.
    let goal = if target.is_some() { 1.0 } else { 0.0 };
    let step = dt * 10.0;
    let alpha = if goal > alpha { (alpha + step).min(goal) } else { (alpha - step).max(goal) };
    let vertical = target.map_or(vertical, |t| t.vertical);
    *sign = (alpha, vertical, now);
    if alpha <= 0.01 {
        return;
    }
    let text = if vertical { "-   -" } else { "[   ]" };
    let [w, h] = draw.size();
    let tw = draw.text_width(text);
    let a = ((alpha * 0.8 * 255.0) as u32) << 24;
    draw.text(text, [(w / 2.0 - tw / 2.0).round(), (h / 2.0 - 4.0).round()], a | 0x00FF_FFFF, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facing_follows_minecraft() {
        assert_eq!(facing(0.0), [0, 0, 1]);
        assert_eq!(facing(90.0), [-1, 0, 0]);
        assert_eq!(facing(-90.0), [1, 0, 0]);
        assert_eq!(facing(180.0), [0, 0, -1]);
        assert_eq!(facing(-170.0), [0, 0, -1]);
        assert_eq!(facing(44.0), [0, 0, 1]);
    }

    #[test]
    fn look_down_is_down() {
        let v = look_vector(0.0, 90.0);
        assert!(v[1] < -0.99);
        let v = look_vector(0.0, 0.0);
        assert!((v[2] - 1.0).abs() < 1e-9);
    }
}
