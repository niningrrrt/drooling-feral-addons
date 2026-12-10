//! L'animazione dei tasti dell'inventario: dopo "ordina" o "deposita" ogni pila VOLA dalla casella
//! dove stava a quella nuova, con un piccolo salto e una dopo l'altra (un'onda), invece di
//! comparire di colpo.
//!
//! Come funziona: prima dei clic fotografiamo il menu (`arm`). Appena il menu cambia (subito, se
//! il gioco prevede i clic, o quando risponde il server) confrontiamo prima e dopo: chi ha perso
//! un oggetto e' la partenza, chi l'ha guadagnato l'arrivo. Durante il volo copriamo la casella
//! d'arrivo col grigio delle caselle vanilla, cosi' la pila "arriva" davvero.

use std::sync::Mutex;

use mod_api::*;

use crate::invmenu::{Open, same};

/// Quanto dura il volo di una pila, in millisecondi.
const FLIGHT_MS: f32 = 220.0;
/// Ritardo fra una pila e la successiva (l'onda), e il massimo totale.
const WAVE_MS: u64 = 12;
const WAVE_MAX_MS: u64 = 240;
/// Quanto aspettiamo che il menu cambi prima di lasciar perdere.
const WAIT_MS: u64 = 1500;
/// Il grigio dell'interno delle caselle vanilla.
const SLOT_GRAY: u32 = 0xFF8B_8B8B;

struct Flight {
    stack: ItemStack,
    from: [f32; 2],
    to: [f32; 2],
    /// Quello che c'era gia' nella casella d'arrivo (stesso oggetto): resta li' sotto.
    under: Option<ItemStack>,
    start: u64,
}

#[derive(Default)]
struct State {
    /// Il menu prima dei clic e quando l'abbiamo fotografato.
    before: Option<(Vec<Option<ItemStack>>, u64)>,
    flights: Vec<Flight>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Prima dei clic: la foto del menu.
pub fn arm(host: &dyn ClientHost, before: Vec<Option<ItemStack>>) {
    if let Ok(mut state) = STATE.lock() {
        let state = state.get_or_insert_with(State::default);
        state.before = Some((before, host.millis()));
    }
}

/// Si chiude la schermata: niente piu' voli.
pub fn clear() {
    if let Ok(mut state) = STATE.lock() {
        *state = None;
    }
}

/// A ogni fotogramma della schermata: fa partire i voli quando il menu e' cambiato, e li disegna.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, open: &Open) {
    let Ok(mut guard) = STATE.lock() else { return };
    let Some(state) = guard.as_mut() else { return };
    let now = host.millis();

    if let Some((before, at)) = state.before.take() {
        let after = open.snapshot(host);
        if after.len() != before.len() || now.saturating_sub(at) > WAIT_MS {
            // Un altro menu, o non e' cambiato niente: lasciamo perdere.
        } else if after == before {
            state.before = Some((before, at));
        } else {
            state.flights = flights(open, &before, &after, now);
        }
    }

    state.flights.retain(|f| (now.saturating_sub(f.start) as f32) < FLIGHT_MS + WAVE_MAX_MS as f32);
    if state.flights.is_empty() {
        return;
    }
    // Prima tutte le coperture (le caselle d'arrivo), poi le pile in volo sopra.
    for f in &state.flights {
        if progress(f, now) < 1.0 {
            draw.fill([f.to[0], f.to[1], 16.0, 16.0], SLOT_GRAY);
            if let Some(under) = &f.under {
                draw.gui_draw_item_with(under, f.to, count_text(under).as_deref());
            }
        }
    }
    for f in &state.flights {
        let t = progress(f, now);
        if t >= 1.0 {
            continue;
        }
        let e = ease_out(t.max(0.0));
        // Un piccolo salto: sale e riscende durante il volo.
        let hop = (t.max(0.0) * std::f32::consts::PI).sin() * 5.0;
        let at = [
            f.from[0] + (f.to[0] - f.from[0]) * e,
            f.from[1] + (f.to[1] - f.from[1]) * e - hop,
        ];
        draw.gui_draw_item_with(&f.stack, at, count_text(&f.stack).as_deref());
    }
}

/// Da 0 (fermo in partenza) a 1 (arrivato).
fn progress(f: &Flight, now: u64) -> f32 {
    (now as f32 - f.start as f32) / FLIGHT_MS
}

/// Parte veloce, arriva piano.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn count_text(stack: &ItemStack) -> Option<String> {
    (stack.count() > 1).then(|| stack.count().to_string())
}

/// Chi ha perso e chi ha guadagnato: un volo per ogni casella che ha guadagnato una pila, dalla
/// casella piu' vicina che ha perso lo stesso oggetto.
fn flights(open: &Open, before: &[Option<ItemStack>], after: &[Option<ItemStack>], now: u64) -> Vec<Flight> {
    let rect_of = |i: usize| open.slots.iter().find(|s| s.index == i).map(|s| [s.rect[0], s.rect[1]]);
    // Le partenze: casella, oggetto, quanti ne ha persi.
    let mut losses: Vec<(usize, ItemStack, u32)> = Vec::new();
    for (i, b) in before.iter().enumerate() {
        let Some(b) = b else { continue };
        let kept = match &after[i] {
            Some(a) if same(a, b) => a.count().min(b.count()),
            _ => 0,
        };
        if kept < b.count() {
            losses.push((i, b.clone(), b.count() - kept));
        }
    }
    let mut out = Vec::new();
    for (j, a) in after.iter().enumerate() {
        let Some(a) = a else { continue };
        let had = match &before[j] {
            Some(b) if same(a, b) => b.count(),
            _ => 0,
        };
        if had >= a.count() {
            continue;
        }
        let Some(to) = rect_of(j) else { continue };
        // La partenza dello stesso oggetto piu' vicina che ha ancora oggetti da dare.
        let best = losses
            .iter_mut()
            .filter(|(i, s, left)| *left > 0 && *i != j && same(s, a))
            .filter_map(|loss| rect_of(loss.0).map(|from| (from, loss)))
            .min_by(|(x, _), (y, _)| distance(*x, to).total_cmp(&distance(*y, to)));
        let Some((from, loss)) = best else { continue };
        loss.2 = loss.2.saturating_sub(a.count() - had);
        let under = before[j].clone().filter(|b| same(a, b));
        let delay = (out.len() as u64 * WAVE_MS).min(WAVE_MAX_MS);
        out.push(Flight { stack: a.clone(), from, to, under, start: now + delay });
    }
    out
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frenata_morbida() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert!(ease_out(0.5) > 0.8);
    }
}
