//! HogDrop: il telefono 3D in mano (hook `render_hand`, solo con la mano destra vuota).
//!
//! Il modello e' una scatoletta 12x18x1,5 pixel con davanti la texture `Phone_Model.png`: la parte
//! non nera e' lo schermo, che nella texture e' grigio chiaro e il gioco moltiplica per il colore del
//! tuo pallino. Sopra lo schermo disegniamo la lista (testo vero di Minecraft, come i cartelli).
//!
//! L'animazione per tirarlo fuori e' ispirata al Flex di Valorant: sale veloce dal basso a destra
//! ruotando, supera di poco il punto d'arrivo e si assesta; in mano oscilla appena.

use std::sync::Mutex;

use mod_api::*;

use crate::hogdrop;
use crate::hogdrop_client::{self as client, Page};

/// La texture (32x32): il telefono in (0,0), un quadratino bianco in (24,0) e uno nero in (24,4).
/// Proviamo prima l'atlante delle entita', poi quello dei blocchi (come la Deepsea Chest).
const SPRITES: [&str; 2] = ["dfh_drooling_feral_addons:entity/phone", "dfh_drooling_feral_addons:block/phone"];
static SPRITE: Mutex<usize> = Mutex::new(0);
/// La riga evidenziata disegnata e l'ultimo fotogramma (per lo scorrimento morbido).
static SMOOTH: Mutex<(f32, u64)> = Mutex::new((0.0, 0));

fn sprite() -> &'static str {
    SPRITES[SPRITE.lock().map(|s| *s).unwrap_or(0) % 2]
}

fn sprite_failed() {
    if let Ok(mut s) = SPRITE.lock() {
        *s = (*s + 1) % 2;
    }
}

/// Coordinate della texture "su 16" (il foglio e' 32 pixel: 1 = 2 pixel).
fn uv(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    let k = 16.0 / 32.0;
    [x * k, y * k, (x + w) * k, (y + h) * k]
}

const WHITE_UV: [f32; 4] = [12.5, 0.5, 13.5, 1.5];
const BLACK_UV: [f32; 4] = [12.5, 2.5, 13.5, 3.5];
/// Luce piena (lo schermo si illumina da solo).
const FULL_LIGHT: u32 = 0xF0F0;

/// Le righe visibili nella lista e quanto e' alta una riga (in pixel del font).
const ROWS: usize = 7;
const ROW_H: f32 = 13.0;
const LIST_TOP: f32 = 16.0;
/// Lo schermo: 8x14 pixel della texture, cioe' 64x112 pixel del font.
const SCREEN_W: f32 = 64.0;

// ============================================================================ l'animazione

/// Da 0 a 1 con un piccolo sorpasso (easeOutBack).
fn out_back(t: f32, s: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * ((s + 1.0) * t + s) + 1.0
}

fn ease_in(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Quanto il telefono e' fuori (0 = in tasca, 1 = in mano, un po' piu' di 1 durante il sorpasso)
/// e la rotazione (che arriva un attimo dopo la posizione). None = non si vede.
fn amount(now: u64) -> Option<(f32, f32)> {
    let (page, out_at, away_at) = client::with(|s| (s.page, s.out_at, s.away_at))?;
    let out = |delay: u64, ms: f32| out_back(now.saturating_sub(out_at + delay) as f32 / ms, 1.6);
    match page {
        Page::List | Page::Sent => Some((out(0, 380.0), out(60, 440.0))),
        Page::Off => {
            let away = away_at?;
            let t = now.saturating_sub(away) as f32 / 230.0;
            if t >= 1.0 {
                return None;
            }
            let keep = 1.0 - ease_in(t);
            Some((keep.min(out(0, 380.0)), keep))
        }
        _ => None,
    }
}

/// Il braccio che torna su dopo aver messo via il telefono: 0 = appena sparito il telefono,
/// 1 = braccio al suo posto. None = niente da fare (telefono in mano o mai tirato fuori).
fn arm_back(now: u64) -> Option<f32> {
    let (page, away_at) = client::with(|s| (s.page, s.away_at))?;
    if page != Page::Off {
        return None;
    }
    // Il telefono sparisce dopo 230 ms, poi il braccio risale in 200 ms.
    let t = now.saturating_sub(away_at? + 230) as f32 / 200.0;
    if t >= 1.0 { None } else { Some(out_back(t, 0.8)) }
}

/// Il disegno della mano destra: col telefono fuori il braccio vanilla NON si disegna
/// (risposta `true` = annulla il disegno normale), si vede solo il telefono.
pub fn render_hand(host: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> bool {
    if event.render.hand != Hand::Main || event.render.stack.is_some() {
        return false;
    }
    let now = host.millis();
    // Telefono al centro dello schermo (menu, oggetti, XP, ricevuto): niente braccio dietro.
    if matches!(client::page(), Page::Menu | Page::Items | Page::Xp | Page::Incoming) {
        return true;
    }
    let Some((a, r)) = amount(now) else {
        // Telefono appena messo via: il braccio rientra dal basso invece di comparire di colpo.
        if let Some(k) = arm_back(now) {
            event.render.translation[1] -= (1.0 - k) * 0.6;
        }
        return false;
    };
    let you = client::with(|s| s.you).unwrap_or(0);
    let you = if you == 0 { event.render.player } else { you };
    client::with(|s| {
        if s.you == 0 {
            s.you = event.render.player;
        }
    });
    // Oscillazione in mano ("respiro"), sempre piccola.
    let secs = now as f32 / 1000.0;
    let sway = [(secs * 1.3).sin() * 0.8, (secs * 0.9).cos() * 0.6, (secs * 1.1).sin() * 0.5];
    // La posizione del telefono: in basso a destra, girato verso il centro.
    let rest = [0.37, -0.19, -0.80];
    let start = [0.62, -1.05, -0.70];
    let pos = [lerp(start[0], rest[0], a), lerp(start[1], rest[1], a), lerp(start[2], rest[2], a)];
    let yaw = lerp(-40.0, -14.0, r) + sway[0];
    let pitch = lerp(35.0, -4.0, r) + sway[1];
    let roll = lerp(-40.0, -7.0, r) + sway[2];
    let draw = &mut *event.draw;
    draw.push();
    draw.translate(pos);
    draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.0; 3]);
    draw.rotate_about([0.0, 0.0, 1.0], roll, [0.0; 3]);
    draw.scale([0.5, 0.5, 0.5]);
    // Da qui: 1 = un blocco del modello, il telefono e' 12x18 pixel (/16) centrato.
    draw.translate([-6.0 / 16.0, 9.0 / 16.0, 0.0]);
    draw.set_light(FULL_LIGHT);
    let color = hogdrop::dot_color(you) & 0xFF_FFFF;
    if !phone_body(draw, color) {
        sprite_failed();
    }
    screen(host, draw, color, now);
    draw.pop();
    true
}

/// La scatoletta: davanti la texture, gli altri lati neri.
fn phone_body(draw: &mut dyn BlockEntityDrawContext, color: u32) -> bool {
    let s = sprite();
    let black = || Some(CubeFace::new(s).with_uv(BLACK_UV));
    let front = Some(CubeFace::new(s).with_uv(uv(3.0, 0.0, 12.0, 18.0)));
    // giu', su, nord (dietro), sud (davanti, verso di te), ovest, est
    let faces = [black(), black(), black(), front, black(), black()];
    draw.cube([0.0, -18.0, -1.5], [12.0, 0.0, 0.0], faces, color)
}

/// Un rettangolo pieno sullo schermo del telefono, in pixel del font (y verso il basso).
/// `z` = strato (in pixel del font verso di te): cosi' niente sfarfallio tra pezzi sovrapposti.
fn rect(draw: &mut dyn BlockEntityDrawContext, x0: f32, y0: f32, x1: f32, y1: f32, z: f32, rgb: u32) {
    let _ = draw.quad(sprite(), [[x0, y0, z], [x0, y1, z], [x1, y1, z], [x1, y0, z]], WHITE_UV, rgb);
}

/// Un "quadrilatero" qualsiasi (per la spunta).
fn shape(draw: &mut dyn BlockEntityDrawContext, p: [[f32; 2]; 4], rgb: u32) {
    let c = p.map(|[x, y]| [x, y, 0.4]);
    let _ = draw.quad(sprite(), c, WHITE_UV, rgb);
}

fn text(draw: &mut dyn BlockEntityDrawContext, line: &str, at: [f32; 2], rgb: u32) -> f32 {
    // Il testo sta sopra a tutto (strato 0.8).
    draw.push();
    draw.translate([0.0, 0.0, 0.8]);
    let w = draw.text(&Text::literal(line), at, rgb, true, None).unwrap_or(0.0);
    draw.pop();
    w
}

fn text_width(draw: &dyn BlockEntityDrawContext, line: &str) -> f32 {
    draw.text_width(&Text::literal(line)).unwrap_or(line.len() as f32 * 6.0)
}

/// Scuro o chiaro: il testo deve leggersi su qualsiasi colore.
pub fn ink_for(rgb: u32) -> u32 {
    let [r, g, b] = [(rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF].map(|v| v as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 150.0 { 0x14_202A } else { 0xFF_FFFF }
}

/// Lo schermo: intestazione "HogDrop" e lista dei giocatori (o la spunta dopo un invio).
fn screen(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, color: u32, now: u64) {
    draw.push();
    // L'angolo in alto a sinistra dello schermo: pixel (2, 2) del telefono, appena davanti.
    draw.translate([2.0 / 16.0, -2.0 / 16.0, 0.04 / 16.0]);
    // 1 unita' = 1 pixel del font = 1/8 di pixel della texture; y verso il basso, come un cartello.
    draw.scale([1.0 / 128.0, -1.0 / 128.0, 1.0 / 128.0]);
    let ink = ink_for(color);
    // Intestazione: una banda piu' scura con il nome dell'app.
    rect(draw, 0.0, 0.0, SCREEN_W, 13.0, 0.0, shade(color, 0.75));
    let title = "HogDrop";
    let w = text_width(draw, title);
    text(draw, title, [(SCREEN_W - w) / 2.0, 3.0], 0xFF_FFFF);
    let page = client::page();
    if page == Page::Sent {
        check(draw, now);
    } else {
        list(host, draw, ink, now);
    }
    draw.pop();
}

/// Il colore piu' scuro (`k` < 1) o piu' chiaro.
fn shade(rgb: u32, k: f32) -> u32 {
    let ch = |v: u32| ((v as f32 * k).clamp(0.0, 255.0)) as u32;
    (ch((rgb >> 16) & 0xFF) << 16) | (ch((rgb >> 8) & 0xFF) << 8) | ch(rgb & 0xFF)
}

/// La spunta bianca dopo l'invio: due tratti che si disegnano in fretta.
fn check(draw: &mut dyn BlockEntityDrawContext, now: u64) {
    let sent = client::with(|s| s.sent_at).unwrap_or(now);
    let t = (now.saturating_sub(sent) as f32 / 260.0).clamp(0.0, 1.0);
    let (cx, cy) = (SCREEN_W / 2.0, 62.0);
    let a = [cx - 16.0, cy];
    let b = [cx - 5.0, cy + 11.0];
    let c = [cx + 18.0, cy - 14.0];
    let th = 3.0;
    let first = (t * 2.0).min(1.0);
    let mid = [lerp(a[0], b[0], first), lerp(a[1], b[1], first)];
    shape(draw, [[a[0], a[1] - th], [a[0], a[1] + th], [mid[0], mid[1] + th], [mid[0], mid[1] - th]], 0xFF_FFFF);
    if t > 0.5 {
        let second = (t - 0.5) * 2.0;
        let end = [lerp(b[0], c[0], second), lerp(b[1], c[1], second)];
        shape(draw, [[b[0] - 2.0, b[1] - th + 2.0], [b[0], b[1] + th], [end[0], end[1] + th], [end[0], end[1] - th]], 0xFF_FFFF);
    }
}

/// La lista dei giocatori, con la riga scelta evidenziata in azzurro chiarissimo.
fn list(_host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, ink: u32, now: u64) {
    let snapshot = client::with(|s| (s.contacts.clone(), s.selected, s.answered, s.contacts_at)).unwrap_or_default();
    let (contacts, selected, answered, _) = snapshot;
    if contacts.is_empty() {
        if answered {
            let line = "No players";
            let w = text_width(draw, line);
            text(draw, line, [(SCREEN_W - w) / 2.0, 50.0], ink);
        } else {
            // In attesa del server: tre puntini che pulsano.
            for i in 0..3 {
                let on = ((now / 250) % 3) as usize == i;
                let x = SCREEN_W / 2.0 - 9.0 + i as f32 * 7.0;
                rect(draw, x, 54.0, x + 4.0, 58.0, 0.2, if on { 0xFF_FFFF } else { shade(ink, 0.7) });
            }
        }
        return;
    }
    // Scorrimento: la prima riga visibile segue la scelta.
    let first = selected.saturating_sub(ROWS - 1);
    // La barra evidenziata scivola verso la riga scelta.
    let target = (selected - first) as f32;
    let shown = if let Ok(mut smooth) = SMOOTH.lock() {
        let dt = now.saturating_sub(smooth.1).min(100) as f32 / 1000.0;
        smooth.0 = target + (smooth.0 - target) * (-dt * 22.0).exp();
        if (smooth.0 - target).abs() > ROWS as f32 {
            smooth.0 = target;
        }
        smooth.1 = now;
        smooth.0
    } else {
        target
    };
    let y = LIST_TOP + shown * ROW_H;
    rect(draw, 0.0, y - 1.0, SCREEN_W, y + ROW_H - 1.0, 0.0, 0xCF_F3FF);
    let state_now = now;
    for (row, contact) in contacts.iter().enumerate().skip(first).take(ROWS) {
        let y = LIST_TOP + (row - first) as f32 * ROW_H;
        // Riga di separazione.
        rect(draw, 0.0, y + ROW_H - 1.5, SCREEN_W, y + ROW_H - 1.0, 0.2, shade(0xFF_FFFF, 0.25));
        let wait = client::with(|s| s.wait_left(contact, state_now)).unwrap_or(0);
        let chosen = row == selected;
        let ink_row = if chosen { 0x14_202A } else { ink };
        let ink_row = if wait > 0 { 0x80_8890 } else { ink_row };
        // A destra il pallino (o il tempo di attesa).
        let right = if wait > 0 {
            let clock = format!("{}:{:02}", wait / 60, wait % 60);
            let w = text_width(draw, &clock);
            draw.push();
            draw.translate([SCREEN_W - 2.0 - w * 0.6, y + 3.0, 0.0]);
            draw.scale([0.6, 0.6, 1.0]);
            text(draw, &clock, [0.0, 0.0], ink_row);
            draw.pop();
            w * 0.6 + 4.0
        } else {
            let dot = hogdrop::dot_color(hogdrop::join(contact.hi, contact.lo)) & 0xFF_FFFF;
            let (x, yy) = (SCREEN_W - 10.0, y + 2.0);
            rect(draw, x - 1.0, yy - 1.0, x + 8.0, yy + 8.0, 0.2, 0x10_1010);
            rect(draw, x, yy, x + 7.0, yy + 7.0, 0.4, dot);
            12.0
        };
        // Il nome, stretto se e' troppo lungo.
        let room = SCREEN_W - 3.0 - right;
        let w = text_width(draw, &contact.name);
        draw.push();
        draw.translate([2.0, y + 2.0, 0.0]);
        if w > room {
            draw.scale([room / w, 1.0, 1.0]);
        }
        text(draw, &contact.name, [0.0, 0.0], ink_row);
        draw.pop();
    }
}
