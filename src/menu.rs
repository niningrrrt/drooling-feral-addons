//! I due tasti quadrati accanto a "Opzioni..." nel menu di pausa (logo DFH = editor dell'HUD,
//! mirino = editor del mirino) e il "regista" che apre e chiude gli editor.
//!
//! Un editor e' una schermata della mod (`mod_screen_open`): la disegniamo noi in
//! `screen_render_post` e prendiamo noi clic, rotella e tasti. Gli hook delle schermate pero'
//! possono solo GUARDARE il gioco (`&dyn ClientHost`): aprire e chiudere si fa al tick dopo, in
//! `client_tick_pre`, che puo' cambiarlo (`&mut dyn ClientHost`).
//! Per tornare al menu di pausa non c'e' un'API: lo fa il mixin `return_to_pause`
//! (vedi `horizon-mod.toml`), che chiede a `take_return_to_pause()` se deve farlo.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::client::hud_layout::Blend;
use mod_api::*;

use crate::ui::{WHITE, tr};
use crate::{MOD_ID, crosshair, elytra_editor, hudeditor, texscreen};

/// Quale editor.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which {
    Hud,
    Crosshair,
    Textures,
    Elytra,
}

/// Cosa fare al prossimo tick.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    Open(Which),
    BackToPause,
}

static WANT: Mutex<Option<Want>> = Mutex::new(None);
static OPEN: Mutex<Option<Which>> = Mutex::new(None);
/// Il mixin lo legge (e lo spegne) a ogni tick: vero = "rimetti il menu di pausa".
static RETURN_TO_PAUSE: AtomicBool = AtomicBool::new(false);
/// La grandezza dello schermo (in pixel della GUI) nell'ultimo fotogramma: gli hook del mouse
/// non la ricevono.
static SCREEN: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

pub fn note_screen(size: [f32; 2]) {
    if let Ok(mut screen) = SCREEN.lock() {
        *screen = size;
    }
}

pub fn screen_size() -> [f32; 2] {
    SCREEN.lock().map(|s| *s).unwrap_or([0.0; 2])
}

pub fn request(want: Want) {
    if let Ok(mut slot) = WANT.lock() {
        *slot = Some(want);
    }
}

/// L'editor aperto adesso, se c'e'.
pub fn open_editor(host: &dyn ClientHost) -> Option<Which> {
    if host.mod_screen() != Some(MOD_ID) {
        return None;
    }
    OPEN.lock().ok().and_then(|open| *open)
}

/// Per il mixin: deve tornare il menu di pausa? (Risponde si' una volta sola.)
pub fn take_return_to_pause() -> bool {
    RETURN_TO_PAUSE.swap(false, Ordering::Relaxed)
}

fn play_click(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// Inizio di ogni tick: apre o chiude quello che i clic hanno chiesto.
pub fn tick(host: &mut dyn ClientHost) {
    let want = WANT.lock().ok().and_then(|mut slot| slot.take());
    match want {
        Some(Want::Open(which)) => {
            // Dal menu di pausa non si puo' aprire un'altra schermata: prima lo chiudiamo.
            host.close_screen();
            if host.mod_screen_open(MOD_ID) {
                if let Ok(mut open) = OPEN.lock() {
                    *open = Some(which);
                }
                let now = host.millis();
                match which {
                    Which::Hud => hudeditor::start(host, now),
                    Which::Crosshair => crosshair::start_editor(host, now),
                    Which::Textures => texscreen::start(host, now),
                    Which::Elytra => elytra_editor::start(host, now),
                }
            } else {
                RETURN_TO_PAUSE.store(true, Ordering::Relaxed);
            }
        }
        Some(Want::BackToPause) => {
            host.mod_screen_close(MOD_ID);
            if let Ok(mut open) = OPEN.lock() {
                *open = None;
            }
            RETURN_TO_PAUSE.store(true, Ordering::Relaxed);
        }
        None => {
            // Chiuso in un altro modo (es. il tasto B del controller): niente piu' editor.
            if host.mod_screen() != Some(MOD_ID) {
                if let Ok(mut open) = OPEN.lock() {
                    *open = None;
                }
            }
        }
    }
}

// ============================================================================ tasti nel menu di pausa

/// Le tre caselle: `[x, y, w, h]` dei tasti HUD, mirino e texture (cuore), a sinistra di "Opzioni...".
/// Stessi conti del gioco (`pause_grid` di `screens.rs`): la griglia e' larga 212 e alta 166,
/// "Opzioni..." sta in (x0 + 4, y0 + 122). Se a sinistra non c'e' posto (schermo strettissimo) il
/// cuore va a destra di "Apri in LAN".
pub(crate) fn pause_buttons(screen: [f32; 2]) -> [[f32; 4]; 4] {
    let x0 = ((screen[0] - 212.0) * 0.5).floor();
    let y0 = ((screen[1] - 166.0) * 0.25).floor();
    let (x, y) = (x0 + 4.0, y0 + 122.0);
    let heart_x = if x - 72.0 >= 2.0 { x - 72.0 } else { x0 + 212.0 };
    // Le elytra: a sinistra del cuore se c'e' posto, se no a destra della riga.
    let elytra_x = if x - 96.0 >= 2.0 {
        x - 96.0
    } else if heart_x < x0 {
        x0 + 212.0
    } else {
        x0 + 236.0
    };
    [[x - 24.0, y, 20.0, 20.0], [x - 48.0, y, 20.0, 20.0], [heart_x, y, 20.0, 20.0], [elytra_x, y, 20.0, 20.0]]
}

fn inside(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] < rect[0] + rect[2] && p[1] >= rect[1] && p[1] < rect[1] + rect[3]
}

/// Disegna i tre tasti sopra il menu di pausa.
pub fn draw_pause(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if screen.id != "paused" {
        return;
    }
    let [hud, cross, tex, wings] = pause_buttons(draw.size());
    let mouse = screen.mouse;
    let empty = Text::literal("");
    for (rect, icon, size) in [(hud, "dfh_addons/logo", 16), (cross, "dfh_addons/crosshair_icon", 15)] {
        let _ = draw.widget_button(rect, &empty, true, inside(rect, mouse));
        // L'icona al centro del tasto (lo sprite sta nel resource pack interno della mod).
        let at = ((20 - size) / 2) as f32;
        let _ = draw.gui_paint(&[GuiDraw::Sprite {
            sprite: icon.into(),
            x: (rect[0] + at.ceil()) as i32,
            y: (rect[1] + at.ceil()) as i32,
            w: size,
            h: size,
            region: None,
            color: WHITE,
            blend: Blend::Textured,
        }]);
    }
    // Il cuore: proprio quello dell'HUD (vuoto sotto, pieno sopra), cosi' si vede anche quello scelto da te.
    let _ = draw.widget_button(tex, &empty, true, inside(tex, mouse));
    let heart = |sprite: &'static str| GuiDraw::Sprite {
        sprite: sprite.into(),
        x: tex[0] as i32 + 1,
        y: tex[1] as i32 + 2,
        w: 18,
        h: 18,
        region: None,
        color: WHITE,
        blend: Blend::Textured,
    };
    let _ = draw.gui_paint(&[heart("hud/heart/container"), heart("hud/heart/full")]);
    // Le elytra: l'oggetto vero del gioco come icona.
    let _ = draw.widget_button(wings, &empty, true, inside(wings, mouse));
    let elytra = Identifier::parse("minecraft:elytra").ok().and_then(|id| host.item_key(&id)).and_then(|key| ItemStack::new(key, 1));
    if let Some(stack) = elytra {
        draw.item_stack(&stack, [wings[0] + 2.0, wings[1] + 2.0], 16.0);
    }
    // Il suggerimento, come i tasti a icona del gioco.
    if inside(hud, mouse) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "editor.hud", "Edit HUD"))], mouse);
    } else if inside(cross, mouse) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "editor.crosshair", "Edit crosshair"))], mouse);
    } else if inside(tex, mouse) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "editor.textures", "Hotbar Editor (HUD textures)"))], mouse);
    } else if inside(wings, mouse) {
        let _ = draw.gui_tooltip(&[Text::literal(tr(host, "editor.elytra", "Elytra Editor"))], mouse);
    }
}

/// Un clic nel menu di pausa: se e' su uno dei nostri tasti, apriamo l'editor (al prossimo tick).
pub fn click_pause(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32, size: [f32; 2]) -> Flow {
    if screen.id != "paused" || button != 0 {
        return Flow::Continue;
    }
    let [hud, cross, tex, wings] = pause_buttons(size);
    let which = if inside(hud, screen.mouse) {
        Which::Hud
    } else if inside(cross, screen.mouse) {
        Which::Crosshair
    } else if inside(tex, screen.mouse) {
        Which::Textures
    } else if inside(wings, screen.mouse) {
        Which::Elytra
    } else {
        return Flow::Continue;
    };
    play_click(host);
    request(Want::Open(which));
    Flow::Cancel
}

/// Per gli editor: il suono del clic dei tasti.
pub fn click_sound(host: &dyn ClientHost) {
    play_click(host);
}

/// Un rettangolo contiene il punto? (Per gli editor.)
pub fn contains(rect: [f32; 4], p: [f32; 2]) -> bool {
    inside(rect, p)
}

/// Un'animazione che parte piano e finisce piano: da 0 a 1 in `ms` millisecondi da `start`.
pub fn ease(now: u64, start: u64, ms: f32) -> f32 {
    let t = (now.saturating_sub(start) as f32 / ms).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// `color` con l'opacita' moltiplicata per `alpha` (da 0 a 1).
pub fn fade(color: u32, alpha: f32) -> u32 {
    let a = ((color >> 24) as f32 * alpha.clamp(0.0, 1.0)).round() as u32;
    (a << 24) | (color & 0x00FF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasti_a_sinistra_di_opzioni() {
        // 427x240 (GUI 4 a 1708x960): x0 = 107, y0 = 18, "Opzioni..." in (111, 140).
        let [hud, cross, tex, wings] = pause_buttons([427.0, 240.0]);
        assert_eq!(wings, [15.0, 140.0, 20.0, 20.0]);
        assert_eq!(hud, [87.0, 140.0, 20.0, 20.0]);
        assert_eq!(cross, [63.0, 140.0, 20.0, 20.0]);
        assert_eq!(tex, [39.0, 140.0, 20.0, 20.0]);
        // Schermo stretto (320): il cuore va a destra della riga.
        assert_eq!(pause_buttons([320.0, 240.0])[2][0], 266.0);
    }

    #[test]
    fn dissolvenze() {
        assert_eq!(fade(0xFF12_3456, 0.5), 0x8012_3456);
        assert_eq!(ease(1000, 1000, 200.0), 0.0);
        assert_eq!(ease(1500, 1000, 200.0), 1.0);
    }
}
