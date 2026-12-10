//! Mouse Tweaks: l'inventario si usa trascinando il mouse, invece di cliccare ogni casella.
//! - **Tasto destro trascinato** con una pila in mano: un oggetto in ogni casella che tocchi,
//!   subito (anche nelle caselle che hanno gia' lo stesso oggetto).
//! - **Tasto sinistro trascinato** con una pila in mano: passando sulle caselle con lo STESSO
//!   oggetto le raccogli in mano; sulle caselle vuote invece divide la pila come il vanilla.
//! - **Shift + tasto sinistro trascinato**: ogni casella che tocchi va dall'altra parte
//!   (inventario <-> cassa), come se facessi shift+clic su ognuna.
//! - **Rotellina** sopra una casella: giu' = un oggetto va dall'altra parte, su = ne arriva uno.
//!
//! Gli hook del mouse decidono (e "rubano" il clic al gioco quando serve), i clic veri si fanno
//! al fotogramma dopo in `run` (vedi `invmenu`). Sono clic normali: vanno su qualsiasi server.

use std::sync::Mutex;

use mod_api::*;

use crate::invmenu::{self, Intent, Open, Slot, max_stack, same};

/// Un passo del mouse, gia' deciso, da fare con clic veri.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Tasto destro premuto su una casella con una pila in mano: il normale clic destro.
    RightClick(usize),
    /// Trascinando col destro: un oggetto in questa casella, se lo prende.
    PlaceOne(usize),
    /// Trascinando col sinistro: raccogli questa pila dello stesso oggetto, se ci sta in mano.
    Gather(usize),
    /// Shift + trascinare: shift+clic su questa casella.
    QuickMove(usize),
    /// Un clic sinistro semplice (premuto e lasciato senza trascinare).
    LeftClick(usize),
    /// Doppio clic: raccogli tutte le pile uguali (come il vanilla).
    PickupAll(usize),
    /// Trascinando col sinistro sulle caselle vuote: dividi la pila fra queste caselle.
    Split(Vec<usize>),
    /// La rotellina sopra una casella.
    Wheel { slot: usize, up: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Right,
    /// Sinistro con una pila in mano: non sappiamo ancora se raccogli o dividi.
    LeftPending { double: bool },
    LeftGather,
    LeftSplit,
    Shift,
}

#[derive(Clone, Debug)]
struct Gesture {
    button: i32,
    mode: Mode,
    press: usize,
    visited: Vec<usize>,
}

static GESTURE: Mutex<Option<Gesture>> = Mutex::new(None);
/// L'ultimo clic sinistro (casella e quando): per riconoscere il doppio clic.
static LAST_LEFT: Mutex<Option<(usize, u64)>> = Mutex::new(None);
/// I pezzi di scatto della rotellina non ancora usati (i touchpad scorrono a frazioni).
static WHEEL: Mutex<f32> = Mutex::new(0.0);

/// Come il vanilla: due clic sulla stessa casella entro 250 ms.
const DOUBLE_CLICK_MS: u64 = 250;
const SHIFT: u32 = 1;

fn take_gesture() -> Option<Gesture> {
    GESTURE.lock().ok().and_then(|mut g| g.take())
}

fn set_gesture(gesture: Option<Gesture>) {
    if let Ok(mut g) = GESTURE.lock() {
        *g = gesture;
    }
}

fn push(step: Step) {
    invmenu::push(Intent::Tweak(step));
}

/// Un tasto del mouse giu' sopra il menu. Vero = il clic e' nostro (il gioco non lo vede).
pub fn press(host: &dyn ClientHost, open: &Open, mouse: [f32; 2], button: i32, modifiers: u32) -> bool {
    set_gesture(None);
    let Some(slot) = open.slot_at(mouse) else { return false };
    let shift = modifiers & SHIFT != 0;
    let now = host.millis();
    let mut double = false;
    if button == 0 {
        if let Ok(mut last) = LAST_LEFT.lock() {
            double = last.is_some_and(|(s, at)| s == slot.index && now.saturating_sub(at) < DOUBLE_CLICK_MS);
            *last = Some((slot.index, now));
        }
    }
    // Le caselle dei risultati (banco da lavoro, forno) restano del vanilla.
    if slot.kind == MenuSlotKind::Result {
        return false;
    }
    let holding = open.carried(host).is_some();
    let start = |mode| Some(Gesture { button, mode, press: slot.index, visited: vec![slot.index] });
    match (button, holding, shift) {
        (1, true, false) => {
            push(Step::RightClick(slot.index));
            set_gesture(start(Mode::Right));
            true
        }
        (0, true, false) => {
            set_gesture(start(Mode::LeftPending { double }));
            true
        }
        // Shift+clic col sinistro a mano vuota: il primo lo fa il gioco, gli altri noi.
        (0, false, true) => {
            set_gesture(start(Mode::Shift));
            false
        }
        _ => false,
    }
}

/// Il mouse si muove con un tasto premuto. Vero = il trascinamento e' nostro.
pub fn drag(host: &dyn ClientHost, open: &Open, mouse: [f32; 2]) -> bool {
    let Ok(mut guard) = GESTURE.lock() else { return false };
    let Some(gesture) = guard.as_mut() else { return false };
    let ours = gesture.mode != Mode::Shift;
    let Some(slot) = open.slot_at(mouse) else { return ours };
    if gesture.visited.contains(&slot.index) {
        return ours;
    }
    gesture.visited.push(slot.index);
    let here = open.item(host, slot.index);
    let result = slot.kind == MenuSlotKind::Result;
    match gesture.mode {
        Mode::Right if !result => push(Step::PlaceOne(slot.index)),
        Mode::LeftPending { .. } => {
            let held = open.carried(host);
            let gather = matches!((&here, &held), (Some(h), Some(c)) if same(h, c));
            if gather {
                gesture.mode = Mode::LeftGather;
                // Anche la casella da cui e' partito il trascinamento, se ha lo stesso oggetto.
                let first = open.item(host, gesture.press);
                if matches!((&first, &held), (Some(f), Some(c)) if same(f, c)) {
                    push(Step::Gather(gesture.press));
                }
                push(Step::Gather(slot.index));
            } else {
                gesture.mode = Mode::LeftSplit;
            }
        }
        Mode::LeftGather => {
            let held = open.carried(host);
            if matches!((&here, &held), (Some(h), Some(c)) if same(h, c)) && !result {
                push(Step::Gather(slot.index));
            }
        }
        Mode::Shift if here.is_some() && !result => push(Step::QuickMove(slot.index)),
        _ => {}
    }
    ours
}

/// Il tasto torna su. Vero = il rilascio e' nostro (lo era anche la pressione).
pub fn release(button: i32) -> bool {
    let Some(gesture) = take_gesture() else { return false };
    if gesture.button != button {
        return false;
    }
    match gesture.mode {
        Mode::Right | Mode::LeftGather => true,
        Mode::LeftPending { double } => {
            push(if double { Step::PickupAll(gesture.press) } else { Step::LeftClick(gesture.press) });
            true
        }
        Mode::LeftSplit => {
            push(Step::Split(gesture.visited));
            true
        }
        Mode::Shift => false,
    }
}

/// La rotellina sopra il menu. Vero = l'abbiamo usata noi.
pub fn wheel(host: &dyn ClientHost, open: &Open, mouse: [f32; 2], amount: f32) -> bool {
    let Some(slot) = open.slot_at(mouse) else { return false };
    if open.carried(host).is_some() || slot.kind == MenuSlotKind::Result {
        return false;
    }
    // Sopra un sacchetto (bundle) la rotellina sceglie l'oggetto dentro: resta del vanilla.
    let Some(stack) = open.item(host, slot.index) else { return false };
    if stack.item().id(host).ends_with("bundle") {
        return false;
    }
    let Ok(mut acc) = WHEEL.lock() else { return false };
    *acc += amount;
    let steps = acc.trunc();
    *acc -= steps;
    for _ in 0..steps.abs() as u32 {
        push(Step::Wheel { slot: slot.index, up: steps > 0.0 });
    }
    true
}

/// Si chiude la schermata: dimentichiamo il gesto a meta'.
pub fn clear() {
    set_gesture(None);
}

// ============================================================================ i clic veri

/// Fa un passo con clic veri (dentro `invmenu::flush`).
pub fn run(host: &mut dyn ClientHost, open: &Open, step: Step) {
    let left = |slot| MenuClick::Pickup { slot: Some(slot), button: MouseButton::Left };
    let right = |slot| MenuClick::Pickup { slot: Some(slot), button: MouseButton::Right };
    let held = open.carried(host);
    let clicks: Vec<MenuClick> = match step {
        Step::RightClick(s) => vec![right(s)],
        Step::LeftClick(s) => vec![left(s)],
        Step::PickupAll(s) => vec![MenuClick::PickupAll { slot: s }],
        Step::QuickMove(s) => match open.item(host, s) {
            Some(_) => vec![MenuClick::QuickMove { slot: s }],
            None => vec![],
        },
        Step::PlaceOne(s) => match held {
            Some(c) if takes_one(host, open, s, &c) => vec![right(s)],
            _ => vec![],
        },
        Step::Gather(s) => match (held, open.item(host, s)) {
            // Appoggia la mano sulla pila (si uniscono) e riprendi tutto: solo se ci sta.
            (Some(c), Some(h)) if same(&c, &h) && c.count() + h.count() <= max_stack(host, &c) => vec![left(s), left(s)],
            _ => vec![],
        },
        Step::Split(slots) => match held {
            Some(c) => {
                let mut ok: Vec<usize> = Vec::new();
                for s in slots {
                    if !ok.contains(&s) && ok.len() < c.count() as usize && takes_one(host, open, s, &c) {
                        ok.push(s);
                    }
                }
                match ok.len() {
                    0 => vec![],
                    1 => vec![left(ok[0])],
                    _ => vec![MenuClick::Drag { kind: DragKind::Split, slots: ok }],
                }
            }
            None => vec![],
        },
        Step::Wheel { slot, up } => wheel_clicks(host, open, slot, up),
    };
    let _ = invmenu::click(host, open, &clicks);
}

/// La casella `s` prende ancora un oggetto come `stack`? (Vuota, o stesso oggetto non pieno.)
fn takes_one(host: &dyn ClientHost, open: &Open, s: usize, stack: &ItemStack) -> bool {
    if open.slots.iter().any(|x| x.index == s && x.kind == MenuSlotKind::Result) {
        return false;
    }
    match open.item(host, s) {
        None => true,
        Some(here) => same(&here, stack) && here.count() < max_stack(host, &here),
    }
}

/// Le caselle "dall'altra parte" di `slot`, nell'ordine in cui le riempirebbe uno shift+clic.
fn other_side(open: &Open, slot: &Slot) -> Vec<Slot> {
    let storage = open.storage();
    match slot.kind {
        // Dalla cassa all'inventario: come il vanilla, dalla fine (barra veloce da destra).
        MenuSlotKind::Storage => {
            let mut player = open.player(9..36);
            player.extend(open.player(0..9));
            player.reverse();
            player
        }
        MenuSlotKind::Player(_) if !storage.is_empty() => storage,
        // Solo l'inventario: barra veloce <-> resto.
        MenuSlotKind::Player(i) if i < 9 => open.player(9..36),
        MenuSlotKind::Player(i) if i < 36 => open.player(0..9),
        MenuSlotKind::CraftingGrid => {
            let mut player = open.player(9..36);
            player.extend(open.player(0..9));
            player
        }
        _ => Vec::new(),
    }
}

/// La rotellina: giu' = un oggetto di `slot` va dall'altra parte; su = ne arriva uno uguale.
fn wheel_clicks(host: &dyn ClientHost, open: &Open, slot: usize, up: bool) -> Vec<MenuClick> {
    let left = |slot| MenuClick::Pickup { slot: Some(slot), button: MouseButton::Left };
    let right = |slot| MenuClick::Pickup { slot: Some(slot), button: MouseButton::Right };
    let Some(here) = open.slots.iter().copied().find(|s| s.index == slot) else { return vec![] };
    let Some(stack) = open.item(host, slot) else { return vec![] };
    let others = other_side(open, &here);
    if up {
        // Su: da una pila uguale dall'altra parte, un oggetto qui.
        if stack.count() >= max_stack(host, &stack) {
            return vec![];
        }
        let source = others.iter().find(|s| open.item(host, s.index).is_some_and(|x| same(&x, &stack)));
        let Some(source) = source else { return vec![] };
        let count = open.item(host, source.index).map_or(0, |x| x.count());
        let mut clicks = vec![left(source.index), right(slot)];
        if count > 1 {
            clicks.push(left(source.index));
        }
        clicks
    } else {
        // Giu': prima una pila uguale non piena, se no la prima casella vuota.
        let dest = others
            .iter()
            .find(|s| open.item(host, s.index).is_some_and(|x| same(&x, &stack) && x.count() < max_stack(host, &x)))
            .or_else(|| others.iter().find(|s| open.item(host, s.index).is_none()));
        let Some(dest) = dest else { return vec![] };
        let mut clicks = vec![left(slot), right(dest.index)];
        if stack.count() > 1 {
            clicks.push(left(slot));
        }
        clicks
    }
}

/// L'anteprima della divisione (come il vanilla mentre trascini col sinistro): quanti ne
/// finirebbero in ogni casella.
pub fn draw_preview(host: &dyn ClientHost, draw: &mut dyn DrawContext, open: &Open) {
    let Some(gesture) = GESTURE.lock().ok().and_then(|g| g.clone()) else { return };
    if gesture.mode != Mode::LeftSplit {
        return;
    }
    let Some(held) = open.carried(host) else { return };
    let mut slots: Vec<usize> = Vec::new();
    for s in &gesture.visited {
        if slots.len() < held.count() as usize && takes_one(host, open, *s, &held) {
            slots.push(*s);
        }
    }
    if slots.len() < 2 {
        return;
    }
    let each = held.count() / slots.len() as u32;
    for s in slots {
        let Some(rect) = open.slots.iter().find(|x| x.index == s).map(|x| x.rect) else { continue };
        let had = open.item(host, s).map_or(0, |x| x.count());
        let max = max_stack(host, &held);
        let mut ghost = held.clone();
        if ghost.set_count((had + each).min(max)).is_err() {
            continue;
        }
        draw.fill([rect[0], rect[1], 16.0, 16.0], 0xFF8B_8B8B);
        let text = (ghost.count() > 1).then(|| ghost.count().to_string());
        draw.gui_draw_item_with(&ghost, [rect[0], rect[1]], text.as_deref());
        draw.fill([rect[0], rect[1], 16.0, 16.0], 0x80FF_FFFF);
    }
}
