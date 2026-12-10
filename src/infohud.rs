//! HUD info: in alto a sinistra coordinate, direzione, dimensione, giorno e ora.
//! F6 lo mostra e lo nasconde. Quando c'e' la schermata F3 (che usa lo stesso angolo) si toglie.

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::prelude::*;
use mod_api::*;

use crate::layout::{self, Layout};
use crate::ui::{self, GRAY, Panel, WHITE, tr};
use crate::{MOD_ID, enabled};

/// Se il riquadro e' visibile (F6 lo cambia). Parte acceso.
///
/// CONCETTO RUST - `AtomicBool`: un vero/falso globale che si puo' leggere e scrivere da piu'
/// parti senza `Mutex`, perche' l'operazione e' una sola e indivisibile.
static VISIBLE: AtomicBool = AtomicBool::new(true);

/// A ogni tick: ogni pressione di F6 inverte la visibilita'.
pub fn tick(host: &mut dyn ClientHost) {
    while host.consume_click(MOD_ID, "info_hud") {
        VISIBLE.fetch_xor(true, Ordering::Relaxed);
    }
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, corners: &mut Corners, layout: &Layout) {
    if !enabled(host, "info_hud") || !VISIBLE.load(Ordering::Relaxed) {
        return;
    }
    // F3 aperto: le stesse informazioni le mostra gia' lui (e l'angolo in alto a sinistra e' suo).
    if !host.native_corner_shown(Corner::TopLeft) {
        return;
    }
    let Some(lines) = lines(host) else { return };
    let panel = Panel::lines(draw, &lines);
    ui::show(draw, layout, layout::INFO, &panel, |[w, h]| {
        let (x, y) = corners.place(Corner::TopLeft, w, h);
        Some([x, y])
    });
}

/// Il riquadro per l'editor: quello vero (se c'e' un mondo), altrimenti `None`.
pub fn editor_panel(host: &dyn ClientHost, draw: &dyn DrawContext) -> Option<Panel> {
    if !enabled(host, "info_hud") {
        return None;
    }
    lines(host).map(|lines| Panel::lines(draw, &lines))
}

/// Le righe del riquadro, oppure `None` se non c'e' un mondo aperto.
fn lines(host: &dyn ClientHost) -> Option<Vec<(String, u32)>> {
    let player = host.local_player()?;
    let pos = player.entity().position(host)?;
    let [x, y, z] = ui::block_of(pos);
    let mut lines = vec![(format!("XYZ: {x} {y} {z}"), WHITE)];
    if let Some([yaw, _pitch]) = player.entity().rotation(host) {
        let (key, fallback, axis) = facing(yaw);
        let label = tr(host, "hud.facing", "Facing");
        let direction = tr(host, &format!("hud.{key}"), fallback);
        lines.push((format!("{label}: {direction} ({axis})"), WHITE));
    }
    if let Some(dimension) = ui::player_dimension(host) {
        lines.push((ui::dimension_name(&dimension), GRAY));
    }
    if let Some(clock) = host.clock() {
        let (day, hours, minutes) = day_and_time(clock.day_time as i64);
        let label = tr(host, "hud.day", "Day");
        lines.push((format!("{label} {day}, {hours:02}:{minutes:02}"), GRAY));
    }
    Some(lines)
}

/// La direzione dello sguardo come la scrive F3: (chiave di traduzione, inglese, asse).
///
/// In Minecraft lo yaw 0 guarda a sud (+Z) e cresce girando a destra: 90 ovest, 180 nord, 270 est.
pub(crate) fn facing(yaw: f32) -> (&'static str, &'static str, &'static str) {
    // `rem_euclid` tiene il resto sempre positivo, anche per yaw negativi.
    match ((yaw / 90.0).round() as i32).rem_euclid(4) {
        0 => ("south", "South", "+Z"),
        1 => ("west", "West", "-X"),
        2 => ("north", "North", "-Z"),
        _ => ("east", "East", "+X"),
    }
}

/// (giorno, ore, minuti) dai tick del giorno: 24000 tick per giorno, e il tick 0 sono le 6:00.
pub(crate) fn day_and_time(day_time: i64) -> (i64, i64, i64) {
    let day = day_time.div_euclid(24000) + 1;
    let tick = day_time.rem_euclid(24000);
    let hours = (tick / 1000 + 6) % 24;
    let minutes = tick % 1000 * 60 / 1000;
    (day, hours, minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direzioni() {
        assert_eq!(facing(0.0).0, "south");
        assert_eq!(facing(90.0).0, "west");
        assert_eq!(facing(-90.0).0, "east");
        assert_eq!(facing(179.0).0, "north");
        assert_eq!(facing(-181.0).0, "north");
    }

    #[test]
    fn ora_del_giorno() {
        assert_eq!(day_and_time(0), (1, 6, 0));
        assert_eq!(day_and_time(18000), (1, 0, 0));
        assert_eq!(day_and_time(24000 * 11 + 8500), (12, 14, 30));
    }
}
