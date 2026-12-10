//! Punto di morte: una freccia verso il punto dove sei morto l'ultima volta, con la distanza.
//! E' fatto per la cassa del Corpse della Drooling Feral, che nasce li' (o a 2 blocchi al massimo).
//!
//! La posizione e' quella che il gioco stesso ricorda (`last_death_location`, la stessa della
//! bussola del recupero): il server la manda al client quando rinasci.
//!
//! La freccia sparisce:
//! - quando **rompi la cassa**: l'avevamo vista e ora non c'e' piu';
//! - quando **apri la cassa e la richiudi**. Il client non sa cosa c'e' dentro una cassa (il
//!   server glielo dice solo mentre e' aperta, e l'API non lo passa alle mod client), quindi
//!   "l'hai aperta e richiusa" vale come "l'hai svuotata";
//! - se la cassa non c'e' mai stata (keepInventory, o nessun posto per metterla), quando arrivi
//!   sul punto.

use std::sync::Mutex;

use mod_api::prelude::*;
use mod_api::*;

use crate::enabled;
use crate::layout::{self, Layout};
use crate::ui::{self, GRAY, Panel, Piece, RED, WHITE, tr};

/// Un punto nel mondo: dimensione e blocco.
#[derive(Clone, PartialEq)]
struct Spot {
    dimension: String,
    pos: [i32; 3],
}

struct State {
    /// La morte che stiamo indicando, se ce n'e' una.
    spot: Option<Spot>,
    /// L'ultima morte gia' "chiusa" (cassa svuotata o rotta): non la indichiamo piu'.
    done: Option<Spot>,
    /// Abbiamo visto la cassa vicino al punto almeno una volta.
    chest_seen: bool,
    /// La schermata aperta in questo momento e' quella della cassa della morte.
    opened: bool,
    ticks: u32,
}

static STATE: Mutex<State> =
    Mutex::new(State { spot: None, done: None, chest_seen: false, opened: false, ticks: 0 });

/// Dove la Drooling Feral puo' aver messo la cassa: fino a 2 blocchi di lato, da 1 sotto a 2
/// sopra (piu' la compagna di una cassa doppia, a +1 in x o z).
const AREA_SIDE: std::ops::RangeInclusive<i32> = -2..=3;
const AREA_UP: std::ops::RangeInclusive<i32> = -1..=2;

/// Piu' vicino di cosi' (in blocchi) sei "arrivato" sul punto.
const ARRIVED: f64 = 2.5;

/// 20 volte al secondo: legge l'ultima morte; ogni mezzo secondo controlla la cassa.
pub fn tick(host: &mut dyn ClientHost) {
    let Ok(mut state) = STATE.lock() else { return };
    let latest = last_death(host);
    if latest != state.spot {
        // Una morte nuova (o nessuna): si riparte da capo.
        state.spot = latest;
        state.chest_seen = false;
        state.opened = false;
    }
    if state.spot.is_some() && state.spot == state.done {
        state.spot = None;
    }
    state.ticks = state.ticks.wrapping_add(1);
    if state.ticks % 10 != 0 {
        return;
    }
    let Some(spot) = state.spot.clone() else { return };
    match chest_near(host, &spot) {
        Some(true) => state.chest_seen = true,
        // La cassa c'era e ora no: rotta (o raccolta in altro modo).
        Some(false) if state.chest_seen => close(&mut state),
        // Nessuna cassa mai vista: finito quando arrivi sul punto (gli oggetti erano per terra).
        Some(false) if distance(host, &spot).is_some_and(|(flat, dy)| flat < ARRIVED && dy.abs() < 3) => {
            close(&mut state)
        }
        _ => {}
    }
}

/// Si apre una schermata con un menu mentre guardi una cassa vicino al punto: e' la nostra.
pub fn screen_opening(host: &dyn ClientHost, event: &mut ScreenOpeningEvent<'_>) {
    if event.new.menu.is_none() {
        return;
    }
    let Ok(mut state) = STATE.lock() else { return };
    let Some(spot) = state.spot.clone() else { return };
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return };
    let pos = [pos.x, pos.y, pos.z];
    if in_area(&spot, pos) && is_chest(host, &spot.dimension, pos) {
        state.opened = true;
    }
}

/// La schermata si chiude: se era la cassa della morte, la freccia ha finito.
pub fn screen_closing(_host: &dyn ClientHost) {
    let Ok(mut state) = STATE.lock() else { return };
    if state.opened {
        close(&mut state);
    }
}

fn close(state: &mut State) {
    state.done = state.spot.take();
    state.opened = false;
    state.chest_seen = false;
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, corners: &mut Corners, layout: &Layout) {
    if !enabled(host, "death_waypoint") {
        return;
    }
    let Some(spot) = STATE.lock().ok().and_then(|state| state.spot.clone()) else { return };
    let Some(panel) = panel(host, draw, &spot) else { return };
    ui::show(draw, layout, layout::DEATH, &panel, |[w, h]| {
        let corner = free_corner(host)?;
        let (x, y) = corners.place(corner, w, h);
        Some([x, y])
    });
}

/// Il riquadro per l'editor: quello vero se c'e' una morte da indicare, altrimenti un esempio.
pub fn editor_panel(host: &dyn ClientHost, draw: &dyn DrawContext) -> Option<Panel> {
    if !enabled(host, "death_waypoint") {
        return None;
    }
    let spot = STATE.lock().ok().and_then(|state| state.spot.clone());
    if let Some(panel) = spot.and_then(|spot| panel(host, draw, &spot)) {
        return Some(panel);
    }
    let title = (tr(host, "death.title", "Death chest"), RED);
    Some(arrow_panel(draw, [title, ("42 m".to_string(), WHITE)], 0.0))
}

/// Il riquadro: titolo rosso e distanza con la freccia, o la dimensione se e' un'altra.
fn panel(host: &dyn ClientHost, draw: &dyn DrawContext, spot: &Spot) -> Option<Panel> {
    let here = ui::player_dimension(host)?;
    let title = (tr(host, "death.title", "Death chest"), RED);
    let [x, y, z] = spot.pos;

    // Un'altra dimensione: niente freccia, solo dove.
    if here != spot.dimension {
        let lines = [title, (format!("{}: {x} {y} {z}", ui::dimension_name(&spot.dimension)), GRAY)];
        return Some(Panel::lines(draw, &lines));
    }

    let (flat, dy) = distance(host, spot)?;
    let height = match dy {
        d if d > 0 => format!(", Y +{d}"),
        d if d < 0 => format!(", Y {d}"),
        _ => String::new(),
    };
    let turn = turn_to(host, spot).unwrap_or(0.0);
    Some(arrow_panel(draw, [title, (format!("{:.0} m{height}", flat), WHITE)], turn))
}

/// Due righe con lo spazio a sinistra per la freccia girata di `turn` gradi.
fn arrow_panel(draw: &dyn DrawContext, lines: [(String, u32); 2], turn: f32) -> Panel {
    let arrow_room = 14.0;
    let mut panel = Panel::lines(draw, &lines);
    for piece in &mut panel.pieces {
        if let Piece::Text { at, .. } = piece {
            at[0] += arrow_room;
        }
    }
    panel.size[0] += arrow_room;
    let center = [ui::PADDING + 5.0, panel.size[1] / 2.0];
    panel.pieces.push(Piece::Arrow { center, degrees: turn, color: RED });
    panel
}

/// Il primo angolo libero (non preso da F3): di solito in alto a sinistra, sotto l'HUD info.
fn free_corner(host: &dyn ClientHost) -> Option<Corner> {
    [Corner::TopLeft, Corner::BottomLeft].into_iter().find(|&corner| host.native_corner_shown(corner))
}

/// Di quanti gradi girarsi (in senso orario, da -180 a 180) per guardare verso il punto.
fn turn_to(host: &dyn ClientHost, spot: &Spot) -> Option<f32> {
    let player = host.local_player()?;
    let pos = player.entity().position(host)?;
    let [yaw, _] = player.entity().rotation(host)?;
    let dx = f64::from(spot.pos[0]) + 0.5 - pos[0];
    let dz = f64::from(spot.pos[2]) + 0.5 - pos[2];
    Some(relative_turn(yaw, dx, dz))
}

/// Il calcolo di `turn_to`, separato per poterlo provare. In Minecraft lo sguardo con yaw `a`
/// va verso (-sin a, cos a): quindi lo yaw che guarda verso (dx, dz) e' atan2(-dx, dz).
pub(crate) fn relative_turn(yaw: f32, dx: f64, dz: f64) -> f32 {
    let target = (-dx).atan2(dz).to_degrees() as f32;
    (target - yaw + 180.0).rem_euclid(360.0) - 180.0
}

/// Distanza in orizzontale (blocchi) e differenza di altezza dal giocatore al punto.
fn distance(host: &dyn ClientHost, spot: &Spot) -> Option<(f64, i32)> {
    let pos = ui::player_position(host)?;
    let dx = f64::from(spot.pos[0]) + 0.5 - pos[0];
    let dz = f64::from(spot.pos[2]) + 0.5 - pos[2];
    Some(((dx * dx + dz * dz).sqrt(), spot.pos[1] - pos[1].floor() as i32))
}

/// L'ultima morte del giocatore locale, se il gioco ne ricorda una.
fn last_death(host: &dyn ClientHost) -> Option<Spot> {
    let death = host.local_player()?.last_death_location(host)?;
    let pos = death.pos();
    Some(Spot { dimension: death.dimension().to_string(), pos: [pos.x, pos.y, pos.z] })
}

/// `Some(true)` se c'e' una cassa vicino al punto, `Some(false)` se non c'e', `None` se non si
/// puo' sapere (un'altra dimensione, o la zona non e' caricata).
fn chest_near(host: &dyn ClientHost, spot: &Spot) -> Option<bool> {
    let level = host.level(&spot.dimension)?;
    if !level.is_loaded(host, spot.pos) {
        return None;
    }
    for dy in AREA_UP {
        for dx in AREA_SIDE {
            for dz in AREA_SIDE {
                let pos = [spot.pos[0] + dx, spot.pos[1] + dy, spot.pos[2] + dz];
                if is_chest_in(host, level, pos) {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

fn in_area(spot: &Spot, pos: [i32; 3]) -> bool {
    AREA_SIDE.contains(&(pos[0] - spot.pos[0]))
        && AREA_SIDE.contains(&(pos[2] - spot.pos[2]))
        && AREA_UP.contains(&(pos[1] - spot.pos[1]))
}

fn is_chest(host: &dyn ClientHost, dimension: &str, pos: [i32; 3]) -> bool {
    host.level(dimension).is_some_and(|level| is_chest_in(host, level, pos))
}

fn is_chest_in(host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
    level.block(host, pos).is_some_and(|block| block.id(host) == "minecraft:chest")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freccia_dritta_davanti() {
        // Guardando a sud (yaw 0) un punto a sud (+Z) e' dritto davanti.
        assert!(relative_turn(0.0, 0.0, 10.0).abs() < 0.01);
        // Guardando a sud, l'ovest (-X) e' a destra: +90.
        assert!((relative_turn(0.0, -10.0, 0.0) - 90.0).abs() < 0.01);
        // Guardando a nord (yaw 180), il sud e' dietro: +-180.
        assert!((relative_turn(180.0, 0.0, 10.0).abs() - 180.0).abs() < 0.01);
    }

    #[test]
    fn zona_della_cassa() {
        let spot = Spot { dimension: "minecraft:overworld".into(), pos: [10, 64, 10] };
        assert!(in_area(&spot, [10, 64, 10]));
        assert!(in_area(&spot, [13, 66, 8]));
        assert!(!in_area(&spot, [14, 64, 10]));
        assert!(!in_area(&spot, [10, 67, 10]));
    }
}
