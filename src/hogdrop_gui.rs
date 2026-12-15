//! HogDrop: il telefono nelle schermate (2D).
//!
//! - Menu (al centro, sfondo scurito): "Wire items", "Back", "Wire Experience".
//! - Esperienza (al centro): il numero verde dei livelli, lo slider e a destra la spunta.
//! - Ricevuto (al centro): gli oggetti in alto, "You received a HogDrop by ..." e Accept / Refuse.
//! - Oggetti: l'inventario vanilla con il telefono a destra ("DROP ITEMS HERE", 2 posti) e la spunta.
//!   Le pile si trascinano col mouse (o clic, Shift+clic; destro = 1 pezzo, rotella = piu'/meno)
//!   e volano al loro posto. Gli oggetti restano nel tuo inventario finche' non premi la spunta: li
//!   toglie il server, cosi' niente si perde e niente si duplica.

use mod_api::client::hud_layout::{Blend, PoseOp};
use mod_api::*;

use crate::hogdrop::{self, MAX_LEVELS, MAX_STACKS};
use crate::hogdrop_client::{self as client, CLICK, DragFrom, Drag, Fly, Page, Pick};
use crate::{invmenu, menu};

const PHONE_SPRITE: &str = "dfh_addons/phone";
const DOT_SPRITE: &str = "hud/locator_bar_dot/default_0";
const WHITE: u32 = 0xFFFF_FFFF;

// ============================================================================ il telefono disegnato

/// Il telefono sullo schermo: il quadrato dello sprite (18x18 pixel della texture, `k` pixel della
/// GUI per pixel). Il telefono vero va da 3 a 15 in larghezza; lo schermo da (5,2) a (13,16).
#[derive(Clone, Copy, Debug)]
pub struct Phone {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

impl Phone {
    /// Il rettangolo `[x, y, w, h]` dello schermo del telefono.
    pub fn display(&self) -> [f32; 4] {
        [self.x + 5.0 * self.k, self.y + 2.0 * self.k, 8.0 * self.k, 14.0 * self.k]
    }

    /// Il bordo destro del telefono.
    pub fn right(&self) -> f32 {
        self.x + 15.0 * self.k
    }

    pub fn center_y(&self) -> f32 {
        self.y + 9.0 * self.k
    }

    /// Il tasto con la spunta, a destra del telefono.
    pub fn confirm(&self) -> [f32; 4] {
        [self.right() + 4.0, (self.center_y() - 10.0).round(), 20.0, 20.0]
    }
}

fn inside(r: [f32; 4], p: [f32; 2]) -> bool {
    menu::contains(r, p)
}

fn your_color() -> u32 {
    hogdrop::dot_color(client::with(|s| s.you).unwrap_or(0))
}

fn draw_phone(draw: &mut dyn DrawContext, phone: Phone, color: u32) {
    let size = (18.0 * phone.k).round() as i32;
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: PHONE_SPRITE.into(),
        x: phone.x.round() as i32,
        y: phone.y.round() as i32,
        w: size,
        h: size,
        region: None,
        color: 0xFF00_0000 | color,
        blend: Blend::Textured,
    }]);
}

/// Testo ingrandito/rimpicciolito di `scale`, con l'angolo in alto a sinistra in `at`.
fn text_scaled(draw: &mut dyn DrawContext, line: &str, at: [f32; 2], color: u32, shadow: bool, scale: f32) {
    let _ = draw.gui_paint(&[
        GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]),
        GuiDraw::Text { text: Text::literal(line), x: 0, y: 0, color, shadow },
        GuiDraw::Pop,
    ]);
}

/// Testo centrato in `[x, w]`, rimpicciolito se non ci sta.
fn text_center(draw: &mut dyn DrawContext, line: &str, x: f32, w: f32, y: f32, color: u32, shadow: bool) {
    let tw = draw.text_width(line);
    let scale = if tw > w { w / tw } else { 1.0 };
    text_scaled(draw, line, [x + (w - tw * scale) / 2.0, y + (1.0 - scale) * 4.0], color, shadow, scale);
}

/// Un tasto stile Minecraft con la scritta centrata (rimpicciolita se serve).
fn button(draw: &mut dyn DrawContext, r: [f32; 4], label: &str, mouse: [f32; 2], active: bool) {
    let _ = draw.widget_button(r, &Text::literal(""), active, active && inside(r, mouse));
    let color = if active { WHITE } else { 0xFFA0_A0A0 };
    text_center(draw, label, r[0] + 3.0, r[2] - 6.0, r[1] + (r[3] - 8.0) / 2.0, color, true);
}

/// Il tasto con la spunta.
fn confirm_button(draw: &mut dyn DrawContext, r: [f32; 4], mouse: [f32; 2], active: bool) {
    let _ = draw.widget_button(r, &Text::literal(""), active, active && inside(r, mouse));
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: "icon/checkmark".into(),
        x: r[0] as i32 + 3,
        y: r[1] as i32 + 3,
        w: 14,
        h: 14,
        region: None,
        color: if active { WHITE } else { 0x80FF_FFFF },
        blend: Blend::Textured,
    }]);
}

/// Il pallino del giocatore (lo stesso della barra) e il suo nome, in cima allo schermo del telefono.
fn header(draw: &mut dyn DrawContext, d: [f32; 4], ink: u32) {
    let Some((uuid, name)) = client::with(|s| s.target.clone()).flatten() else { return };
    let dot = hogdrop::dot_color(uuid);
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: DOT_SPRITE.into(),
        x: (d[0] + 3.0) as i32,
        y: (d[1] + 3.0) as i32,
        w: 9,
        h: 9,
        region: None,
        color: dot,
        blend: Blend::Textured,
    }]);
    let room = d[2] - 16.0;
    let tw = draw.text_width(&name);
    let scale = if tw > room { room / tw } else { 1.0 };
    text_scaled(draw, &name, [d[0] + 14.0, d[1] + 4.0 + (1.0 - scale) * 4.0], ink, false, scale);
}

fn ink(color: u32) -> u32 {
    0xFF00_0000 | crate::hogdrop_phone::ink_for(color & 0xFF_FFFF)
}

/// Da 0 a 1 con un piccolo sorpasso.
fn out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let s = 1.4;
    t * t * ((s + 1.0) * t + s) + 1.0
}

/// Il telefono al centro: entra dal basso con un piccolo rimbalzo.
fn centered(size: [f32; 2], now: u64) -> Phone {
    let k = ((size[1] - 24.0) / 18.0).floor().clamp(5.0, 12.0);
    let gui_at = client::with(|s| s.gui_at).unwrap_or(now);
    let t = out_back(now.saturating_sub(gui_at) as f32 / 320.0);
    let y = (size[1] - 18.0 * k) / 2.0 + (1.0 - t) * size[1] * 0.7;
    Phone { x: ((size[0] - 18.0 * k) / 2.0).round(), y: y.round(), k }
}

// ============================================================================ le pagine al centro

/// Le posizioni dei tre tasti del menu.
fn menu_buttons(d: [f32; 4]) -> [[f32; 4]; 3] {
    let w = d[2] - 6.0;
    [
        [d[0] + 3.0, (d[1] + d[3] * 0.22).round(), w, 20.0],
        [(d[0] + d[2] * 0.18).round(), (d[1] + d[3] * 0.45).round(), (d[2] * 0.64).round(), 16.0],
        [d[0] + 3.0, (d[1] + d[3] * 0.64).round(), w, 20.0],
    ]
}

fn slider_rect(d: [f32; 4]) -> [f32; 4] {
    [d[0] + 4.0, (d[1] + d[3] * 0.62).round(), d[2] - 8.0, 20.0]
}

/// Accept, Refuse e il riquadro del messaggio.
fn incoming_layout(d: [f32; 4]) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let boxr = [d[0] + 2.0, d[1] + 30.0, d[2] - 4.0, d[3] - 33.0];
    let bw = (boxr[2] - 10.0).round();
    let accept = [boxr[0] + 5.0, (boxr[1] + boxr[3] * 0.56).round(), bw, 18.0];
    let refuse = [boxr[0] + 5.0, accept[1] + 23.0, bw, 18.0];
    (boxr, accept, refuse)
}

/// Disegna la nostra schermata (Menu, Esperienza, Ricevuto).
pub fn render_screen(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
    let size = draw.size();
    let now = host.millis();
    let page = client::page();
    if page != Page::Incoming {
        draw.fill([0.0, 0.0, size[0], size[1]], 0x9000_0000);
    }
    let color = your_color();
    let phone = centered(size, now);
    draw_phone(draw, phone, color);
    let d = phone.display();
    let ink = ink(color);
    match page {
        Page::Menu => {
            header(draw, d, ink);
            let [items, back, xp] = menu_buttons(d);
            button(draw, items, "Wire items", mouse, true);
            button(draw, back, "Back", mouse, true);
            button(draw, xp, "Wire Experience", mouse, true);
        }
        Page::Xp => {
            header(draw, d, ink);
            let (levels, max) = client::with(|s| (s.levels, s.level.min(MAX_LEVELS))).unwrap_or((0, 0));
            // La boccetta e il numero verde, come quello sopra la barra dell'esperienza.
            if let Some(key) = bottle(host) {
                draw.item(key, [d[0] + (d[2] - 16.0) / 2.0, d[1] + d[3] * 0.17], 16.0);
            }
            let label = levels.to_string();
            let tw = draw.text_width(&label) * 2.0;
            let at = [d[0] + (d[2] - tw) / 2.0, d[1] + d[3] * 0.36];
            for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                text_scaled(draw, &label, [at[0] + dx, at[1] + dy], 0xFF00_0000, false, 2.0);
            }
            text_scaled(draw, &label, at, 0xFF80_FF20, false, 2.0);
            let r = slider_rect(d);
            draw.gui_nine_slice("gui/sprites/widget/slider", r, WHITE);
            let f = if max > 0 { levels as f32 / max as f32 } else { 0.0 };
            let hx = r[0] + f * (r[2] - 8.0);
            let hovered = inside(r, mouse) || client::with(|s| s.slider_held).unwrap_or(false);
            let handle = if hovered { "gui/sprites/widget/slider_handle_highlighted" } else { "gui/sprites/widget/slider_handle" };
            draw.gui_nine_slice(handle, [hx, r[1], 8.0, 20.0], WHITE);
            confirm_button(draw, phone.confirm(), mouse, levels > 0);
        }
        Page::Incoming => {
            let Some(drop) = client::with(|s| s.incoming.first().cloned()).flatten() else { return };
            // In alto: cosa e' arrivato.
            let top = [d[0] + 3.0, d[1] + 3.0, d[2] - 6.0, 22.0];
            draw.fill(top, 0xFF80_8080);
            draw.fill([top[0], top[1], top[2], 1.0], 0xFFA8_A8A8);
            if drop.items.is_empty() {
                let label = format!("+{}", drop.levels);
                let tw = draw.text_width(&label);
                if let Some(key) = bottle(host) {
                    draw.item(key, [top[0] + (top[2] - tw - 18.0) / 2.0, top[1] + 3.0], 16.0);
                }
                draw.text(&label, [top[0] + (top[2] - tw - 18.0) / 2.0 + 18.0, top[1] + 7.0], 0xFF80_FF20, true);
            } else {
                let n = drop.items.len() as f32;
                let x0 = top[0] + (top[2] - n * 20.0 + 4.0) / 2.0;
                for (i, stack) in drop.items.iter().enumerate() {
                    let at = [x0 + i as f32 * 20.0, top[1] + 3.0];
                    draw.gui_draw_item_with(stack, at, None);
                }
            }
            // Il riquadro con la doppia cornice bianca.
            let (boxr, accept, refuse) = incoming_layout(d);
            frame(draw, boxr);
            let line = format!("You received a HogDrop by {}", drop.from);
            let lines = wrap(draw, &line, boxr[2] - 8.0);
            let mut y = boxr[1] + 7.0;
            for l in lines.iter().take(4) {
                text_center(draw, l, boxr[0] + 3.0, boxr[2] - 6.0, y, WHITE, true);
                y += 10.0;
            }
            button(draw, accept, "Accept", mouse, true);
            button(draw, refuse, "Refuse", mouse, true);
        }
        _ => {}
    }
}

/// Doppia cornice bianca (come nel disegno di riferimento).
fn frame(draw: &mut dyn DrawContext, r: [f32; 4]) {
    for inset in [0.0, 2.0] {
        let [x, y, w, h] = [r[0] + inset, r[1] + inset, r[2] - 2.0 * inset, r[3] - 2.0 * inset];
        draw.fill([x, y, w, 1.0], WHITE);
        draw.fill([x, y + h - 1.0, w, 1.0], WHITE);
        draw.fill([x, y, 1.0, h], WHITE);
        draw.fill([x + w - 1.0, y, 1.0, h], WHITE);
    }
}

/// Divide una frase in righe larghe al massimo `max`.
fn wrap(draw: &dyn DrawContext, line: &str, max: f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if draw.text_width(&candidate) <= max || current.is_empty() {
            current = candidate;
        } else {
            out.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Un clic sulla nostra schermata.
pub fn screen_click(host: &dyn ClientHost, mouse: [f32; 2], button_id: i32) {
    if button_id != 0 {
        return;
    }
    let size = menu::screen_size();
    let now = host.millis();
    let phone = centered(size, now);
    let d = phone.display();
    match client::page() {
        Page::Menu => {
            let [items, back, xp] = menu_buttons(d);
            if inside(items, mouse) {
                client::sound(host, CLICK);
                client::go(Page::Items, now);
            } else if inside(back, mouse) {
                client::sound(host, CLICK);
                client::go(Page::List, now);
            } else if inside(xp, mouse) {
                client::sound(host, CLICK);
                client::go(Page::Xp, now);
            }
        }
        Page::Xp => {
            let r = slider_rect(d);
            if inside(r, mouse) {
                client::with(|s| s.slider_held = true);
                slide(r, mouse[0]);
            } else if inside(phone.confirm(), mouse) && client::with(|s| s.levels > 0).unwrap_or(false) {
                client::sound(host, CLICK);
                client::send_xp();
            }
        }
        Page::Incoming => {
            let Some(id) = client::with(|s| s.incoming.first().map(|r| r.id)).flatten() else { return };
            let (_, accept, refuse) = incoming_layout(d);
            if inside(accept, mouse) {
                client::sound(host, CLICK);
                client::answer(id, true);
            } else if inside(refuse, mouse) {
                client::sound(host, CLICK);
                client::answer(id, false);
            }
        }
        _ => {}
    }
}

/// Lo slider: il valore dove sta il mouse.
fn slide(r: [f32; 4], x: f32) {
    client::with(|s| {
        let max = s.level.min(MAX_LEVELS).max(0);
        let f = ((x - r[0] - 4.0) / (r[2] - 8.0)).clamp(0.0, 1.0);
        s.levels = (f * max as f32).round() as i32;
    });
}

pub fn screen_drag(host: &dyn ClientHost, mouse: [f32; 2]) {
    if client::page() == Page::Xp && client::with(|s| s.slider_held).unwrap_or(false) {
        let phone = centered(menu::screen_size(), host.millis());
        slide(slider_rect(phone.display()), mouse[0]);
    }
}

pub fn screen_release() {
    client::with(|s| s.slider_held = false);
}

/// Rotella e frecce sullo slider.
pub fn screen_scroll(amount: f64) {
    if client::page() != Page::Xp {
        return;
    }
    client::with(|s| {
        let max = s.level.min(MAX_LEVELS).max(0);
        let step = if amount > 0.0 { 1 } else { -1 };
        s.levels = (s.levels + step).clamp(0, max);
    });
}

/// I tasti sulla nostra schermata: frecce/A-D per lo slider, Invio per confermare.
pub fn screen_key(host: &dyn ClientHost, key: &str) -> bool {
    match (client::page(), key) {
        (Page::Xp, "key.keyboard.left" | "key.keyboard.a" | "key.keyboard.down") => {
            screen_scroll(-1.0);
            true
        }
        (Page::Xp, "key.keyboard.right" | "key.keyboard.d" | "key.keyboard.up") => {
            screen_scroll(1.0);
            true
        }
        (Page::Xp, "key.keyboard.enter") => {
            if client::with(|s| s.levels > 0).unwrap_or(false) {
                client::sound(host, CLICK);
                client::send_xp();
            }
            true
        }
        _ => false,
    }
}

// ============================================================================ l'inventario con il telefono

/// Dove stanno il telefono, i suoi due posti e la zona dove lasciare le pile.
struct ItemsLayout {
    phone: Phone,
    zone: [f32; 4],
    slots: [[f32; 4]; MAX_STACKS],
}

fn items_layout(screen: &ScreenView<'_>, size: [f32; 2]) -> ItemsLayout {
    let inv = screen.rect;
    let left = inv[0] + inv[2] + 6.0;
    let room = size[0] - left - 28.0;
    let k = (room / 12.0).floor().min(((size[1] - 20.0) / 18.0).floor()).clamp(4.0, 10.0);
    let phone = Phone { x: left - 3.0 * k, y: (inv[1] + inv[3] / 2.0 - 9.0 * k).round(), k };
    let d = phone.display();
    let zone = [d[0] + 3.0, d[1] + 15.0, d[2] - 6.0, d[3] - 18.0];
    let s = ((zone[2] - 12.0) / 2.0).floor().min(26.0);
    let y = (zone[1] + zone[3] * 0.48 - s / 2.0).round();
    let x0 = (zone[0] + (zone[2] - 2.0 * s - 4.0) / 2.0).round();
    ItemsLayout { phone, zone, slots: [[x0, y, s, s], [x0 + s + 4.0, y, s, s]] }
}

fn slot_center(r: [f32; 4]) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

/// Una pila disegnata grande `size` (16 = normale) centrata in `c`, con il numero se serve.
fn item_at(draw: &mut dyn DrawContext, stack: &ItemStack, count: u32, c: [f32; 2], size: f32) {
    let _ = draw.item_stack(stack, [c[0] - size / 2.0, c[1] - size / 2.0], size);
    if count > 1 {
        let label = count.to_string();
        let tw = draw.text_width(&label);
        let scale = (size / 16.0).clamp(1.0, 1.4);
        text_scaled(draw, &label, [c[0] + size / 2.0 - tw * scale + 1.0, c[1] + size / 2.0 - 7.0 * scale], WHITE, true, scale);
    }
}

/// L'inventario aperto e' quello giusto per la pagina Oggetti?
pub fn items_active(screen: &ScreenView<'_>) -> bool {
    client::page() == Page::Items && screen.id == "inventory"
}

/// Le pile nel telefono valgono ancora? (Se una casella e' cambiata, quella pila esce dal telefono.)
fn check_picks(host: &dyn ClientHost, open: &invmenu::Open) {
    client::with(|s| {
        s.picks.retain(|p| {
            open.item(host, p.menu).is_some_and(|now| invmenu::same(&now, &p.stack) && now.count() >= p.count)
        });
    });
}

/// Disegna il telefono accanto all'inventario, le caselle "svuotate", la pila trascinata e quelle in volo.
pub fn render_items(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Some(open) = invmenu::open(host) else { return };
    check_picks(host, &open);
    let now = host.millis();
    let mouse = screen.mouse;
    client::with(|s| s.mouse = mouse);
    let size = draw.size();
    let lay = items_layout(screen, size);
    let color = your_color();
    // Il telefono entra da destra.
    let gui_at = client::with(|s| s.gui_at).unwrap_or(now);
    let t = out_back(now.saturating_sub(gui_at) as f32 / 300.0);
    let mut phone = lay.phone;
    phone.x += (1.0 - t) * (size[0] - phone.x + 10.0);
    let shift = phone.x - lay.phone.x;
    let mv = |r: [f32; 4]| [r[0] + shift, r[1], r[2], r[3]];
    draw_phone(draw, phone, color);
    let d = phone.display();
    let ink = ink(color);
    header(draw, d, ink);
    let zone = mv(lay.zone);
    let (picks, drag, flies) = client::with(|s| (s.picks.clone(), s.drag.clone(), s.flies.clone())).unwrap_or_default();
    // La zona: si illumina se ci passi sopra con una pila.
    if drag.as_ref().is_some_and(|d| d.moved) && inside(zone, mouse) {
        draw.fill(zone, 0x40FF_FFFF);
    }
    frame(draw, zone);
    text_center(draw, "DROP ITEMS", zone[0] + 3.0, zone[2] - 6.0, zone[1] + 5.0, WHITE, true);
    text_center(draw, "HERE", zone[0] + 3.0, zone[2] - 6.0, zone[1] + 15.0, WHITE, true);
    text_center(draw, "(MAX 2)", zone[0] + 3.0, zone[2] - 6.0, zone[1] + zone[3] - 11.0, WHITE, true);
    let landing: Vec<usize> = flies.iter().filter_map(|f| f.into_phone).collect();
    if picks.is_empty() && drag.as_ref().is_none_or(|d| !matches!(d.from, DragFrom::Phone(_))) && landing.is_empty() {
        arrow(draw, slot_center(mv(lay.slots[0])).map(|v| v) , zone);
    } else {
        for (i, r) in lay.slots.iter().enumerate() {
            let r = mv(*r);
            draw.fill(r, 0x5000_0000);
            draw.fill([r[0], r[1], r[2], 1.0], 0x8000_0000);
            draw.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], 0x60FF_FFFF);
            let dragged = matches!(drag.as_ref().map(|d| &d.from), Some(DragFrom::Phone(j)) if *j == i);
            if let Some(p) = picks.get(i).filter(|_| !dragged && !landing.contains(&i)) {
                let hover = inside(r, mouse) && drag.is_none();
                let size = r[2] - 6.0 + if hover { 2.0 } else { 0.0 };
                item_at(draw, &p.stack, p.count, slot_center(r), size);
            }
        }
    }
    // Il tasto con la spunta.
    let confirm = mv(lay.phone.confirm());
    confirm_button(draw, confirm, mouse, !picks.is_empty());
    // Le caselle dell'inventario da cui hai preso: si "svuotano" (resta il numero rimasto).
    for slot in &open.slots {
        let used: u32 = picks.iter().filter(|p| p.menu == slot.index).map(|p| p.count).sum::<u32>()
            + match drag.as_ref().map(|d| (&d.from, d.count)) {
                Some((DragFrom::Inventory { menu, .. }, n)) if *menu == slot.index => n,
                _ => 0,
            }
            + flies.iter().filter(|f| f.into_menu == Some(slot.index)).map(|f| f.count).sum::<u32>();
        if used == 0 {
            continue;
        }
        let Some(stack) = open.item(host, slot.index) else { continue };
        let [x, y, w, h] = slot.rect;
        draw.fill([x, y, w, h], 0xFF8B_8B8B);
        // L'ombra del numero del gioco sborda di un pixel sul bordo bianco: lo ridisegniamo.
        draw.fill([x + w, y, 1.0, h + 1.0], 0xFFFF_FFFF);
        draw.fill([x, y + h, w + 1.0, 1.0], 0xFFFF_FFFF);
        let left = stack.count().saturating_sub(used);
        if left > 0 {
            let label = if left > 1 { left.to_string() } else { String::new() };
            draw.gui_draw_item_with(&stack, [x, y], Some(&label));
        }
    }
    // Le pile in volo.
    for f in &flies {
        let t = (now.saturating_sub(f.start) as f32 / f.ms).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        let c = [f.from[0] + (f.to[0] - f.from[0]) * e, f.from[1] + (f.to[1] - f.from[1]) * e];
        // Un piccolo "salto" a meta' strada.
        let pop = (t * std::f32::consts::PI).sin() * 3.0;
        let size = f.size[0] + (f.size[1] - f.size[0]) * e + pop;
        item_at(draw, &f.stack, f.count, c, size);
    }
    client::with(|s| s.flies.retain(|f| now.saturating_sub(f.start) < f.ms as u64));
    // La pila trascinata, sotto il mouse.
    if let Some(d) = drag.as_ref().filter(|d| d.moved) {
        item_at(draw, &d.stack, d.count, mouse, 18.0);
    }
}

/// La freccia verso il basso con la "mensola" (come nel disegno di riferimento).
fn arrow(draw: &mut dyn DrawContext, c: [f32; 2], zone: [f32; 4]) {
    let w = (zone[2] * 0.5).min(36.0).round();
    let (cx, top, bottom) = (c[0].round(), (c[1] - 10.0).round(), (c[1] + 8.0).round());
    draw.fill([cx, top, 1.0, bottom - top], WHITE);
    for i in 0..7 {
        let i = i as f32;
        draw.fill([cx - 7.0 + i, bottom - 7.0 + i, 1.0, 1.0], WHITE);
        draw.fill([cx + 7.0 - i, bottom - 7.0 + i, 1.0, 1.0], WHITE);
    }
    draw.fill([cx - w / 2.0, bottom + 1.0, w, 1.0], WHITE);
}

/// Mette `count` pezzi della casella `menu` nel telefono (nel posto `prefer` se libero). Vero se ci sono stati.
fn add_pick(host: &dyn ClientHost, open: &invmenu::Open, menu: usize, slot: u32, count: u32, from: [f32; 2], lay: &ItemsLayout, prefer: Option<usize>) -> bool {
    let Some(stack) = open.item(host, menu) else { return false };
    let now = host.millis();
    client::with(|s| {
        let free = stack.count().saturating_sub(s.picked_from(menu));
        let count = count.min(free);
        if count == 0 {
            return false;
        }
        let index = if let Some(i) = s.picks.iter().position(|p| p.menu == menu) {
            s.picks[i].count += count;
            i
        } else if s.picks.len() < MAX_STACKS {
            let pick = Pick { slot, menu, count, stack: stack.clone() };
            match prefer {
                Some(i) if i < s.picks.len() => {
                    s.picks.insert(i, pick);
                    i
                }
                _ => {
                    s.picks.push(pick);
                    s.picks.len() - 1
                }
            }
        } else {
            return false;
        };
        let to = slot_center(lay.slots[index]);
        let big = lay.slots[index][2] - 6.0;
        s.flies.push(Fly { stack: stack.clone(), count: s.picks[index].count, from, to, size: [18.0, big], start: now, ms: 180.0, into_phone: Some(index), into_menu: None });
        true
    })
    .unwrap_or(false)
}

/// Il posto del telefono sotto il mouse.
fn phone_slot_at(lay: &ItemsLayout, p: [f32; 2]) -> Option<usize> {
    lay.slots.iter().position(|r| inside(*r, p))
}

/// Un tasto del mouse giu' sull'inventario della pagina Oggetti. Sempre nostro: il vanilla non
/// deve spostare niente mentre scegli.
pub fn items_press(host: &dyn ClientHost, screen: &ScreenView<'_>, button_id: i32, modifiers: u32) {
    let Some(open) = invmenu::open(host) else { return };
    let mouse = screen.mouse;
    let lay = items_layout(screen, menu::screen_size());
    // La spunta.
    if button_id == 0 && inside(lay.phone.confirm(), mouse) {
        if client::with(|s| !s.picks.is_empty()).unwrap_or(false) {
            client::sound(host, CLICK);
            client::send_items();
        }
        return;
    }
    // Una pila del telefono: la riprendi in mano.
    if let Some(i) = phone_slot_at(&lay, mouse) {
        if button_id == 0 {
            client::with(|s| {
                if let Some(p) = s.picks.get(i) {
                    s.drag = Some(Drag { stack: p.stack.clone(), count: p.count, from: DragFrom::Phone(i), start: mouse, moved: false });
                }
            });
        }
        return;
    }
    // Una casella dell'inventario (solo le 36 normali).
    let Some(slot) = open.slot_at(mouse) else { return };
    let MenuSlotKind::Player(index) = slot.kind else { return };
    if index >= 36 {
        return;
    }
    let Some(stack) = open.item(host, slot.index) else { return };
    let free = stack.count().saturating_sub(client::with(|s| s.picked_from(slot.index)).unwrap_or(0));
    if free == 0 {
        return;
    }
    let from = slot_center(slot.rect);
    let shift = modifiers & 1 != 0;
    if button_id == 1 {
        add_pick(host, &open, slot.index, index, 1, from, &lay, None);
    } else if button_id == 0 && shift {
        add_pick(host, &open, slot.index, index, free, from, &lay, None);
    } else if button_id == 0 {
        client::with(|s| {
            s.drag = Some(Drag { stack: stack.clone(), count: free, from: DragFrom::Inventory { slot: index, menu: slot.index }, start: mouse, moved: false });
        });
    }
}

pub fn items_drag(mouse: [f32; 2]) {
    client::with(|s| {
        s.mouse = mouse;
        if let Some(d) = s.drag.as_mut() {
            if (mouse[0] - d.start[0]).abs() + (mouse[1] - d.start[1]).abs() > 3.0 {
                d.moved = true;
            }
        }
    });
}

/// Rilasci la pila: nel telefono, oppure torna al suo posto volando.
pub fn items_release(host: &dyn ClientHost, screen: &ScreenView<'_>) {
    let Some(drag) = client::with(|s| s.drag.take()).flatten() else { return };
    let Some(open) = invmenu::open(host) else { return };
    let mouse = screen.mouse;
    let lay = items_layout(screen, menu::screen_size());
    let over_phone = inside(lay.zone, mouse) || phone_slot_at(&lay, mouse).is_some();
    let now = host.millis();
    let moved = drag.moved;
    match drag.from {
        DragFrom::Inventory { slot, menu } => {
            let from = if moved { mouse } else { open.slots.iter().find(|s| s.index == menu).map(|s| slot_center(s.rect)).unwrap_or(mouse) };
            // Trascinata sul telefono, o un semplice clic: va nel telefono.
            if (over_phone || !moved) && add_pick(host, &open, menu, slot, drag.count, from, &lay, phone_slot_at(&lay, mouse)) {
                return;
            }
            if moved {
                let to = open.slots.iter().find(|s| s.index == menu).map(|s| slot_center(s.rect)).unwrap_or(mouse);
                client::with(|s| s.flies.push(Fly { stack: drag.stack, count: drag.count, from: mouse, to, size: [18.0, 16.0], start: now, ms: 160.0, into_phone: None, into_menu: Some(menu) }));
            }
        }
        DragFrom::Phone(i) => {
            if moved && over_phone {
                return; // rimessa nel telefono: non cambia niente
            }
            // Fuori dal telefono (o un clic): torna nell'inventario.
            client::with(|s| {
                if i < s.picks.len() {
                    let p = s.picks.remove(i);
                    let to = open.slots.iter().find(|sl| sl.index == p.menu).map(|sl| slot_center(sl.rect)).unwrap_or(mouse);
                    let from = if moved { mouse } else { slot_center(lay.slots[i]) };
                    s.flies.push(Fly { stack: p.stack, count: p.count, from, to, size: [lay.slots[i][2] - 6.0, 16.0], start: now, ms: 180.0, into_phone: None, into_menu: Some(p.menu) });
                }
            });
        }
    }
}

/// La rotella sopra una pila del telefono: un pezzo in piu' o in meno.
pub fn items_scroll(host: &dyn ClientHost, screen: &ScreenView<'_>, amount: f64) {
    let Some(open) = invmenu::open(host) else { return };
    let lay = items_layout(screen, menu::screen_size());
    let Some(i) = phone_slot_at(&lay, screen.mouse) else { return };
    client::with(|s| {
        let Some(p) = s.picks.get(i) else { return };
        let max = open.item(host, p.menu).map(|st| st.count()).unwrap_or(p.count);
        let next = if amount > 0.0 { p.count + 1 } else { p.count.saturating_sub(1) };
        if next == 0 {
            s.picks.remove(i);
        } else if let Some(p) = s.picks.get_mut(i) {
            p.count = next.min(max);
        }
    });
}

/// I tasti nella pagina Oggetti: passano solo ESC ed E (chiudono, si torna al menu del telefono);
/// Invio conferma. Gli altri (numeri, Q, F...) sposterebbero oggetti: li fermiamo.
pub fn items_key(host: &dyn ClientHost, key: &str) -> bool {
    match key {
        "key.keyboard.escape" | "key.keyboard.e" => false,
        "key.keyboard.enter" => {
            if client::with(|s| !s.picks.is_empty()).unwrap_or(false) {
                client::sound(host, CLICK);
                client::send_items();
            }
            true
        }
        _ => true,
    }
}

// ============================================================================ la notifica nell'HUD

/// Un HogDrop che aspetta (hai chiuso la schermata con ESC): un telefonino in basso a destra con il
/// pallino rosso. H lo riapre.
pub fn render_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let (count, page) = client::with(|s| (s.incoming.len(), s.page)).unwrap_or((0, Page::Off));
    if count == 0 || page == Page::Incoming {
        return;
    }
    let size = draw.size();
    let k = 2.0;
    let now = host.millis();
    let bob = ((now as f32 / 1000.0) * 4.0).sin() * 1.5;
    let phone = Phone { x: size[0] - 18.0 * k - 2.0, y: size[1] - 18.0 * k - 26.0 + bob, k };
    draw_phone(draw, phone, your_color());
    let (bx, by) = (phone.right() - 3.0, phone.y + 1.0);
    draw.fill([bx - 1.0, by - 1.0, 9.0, 9.0], 0xFF40_0000);
    draw.fill([bx, by, 7.0, 7.0], 0xFFE0_2020);
    let label = count.to_string();
    text_scaled(draw, &label, [bx + 2.0, by + 1.0], WHITE, false, 0.75);
}

/// La boccetta dell'esperienza (per disegnarla).
fn bottle(host: &dyn ClientHost) -> Option<ItemKey> {
    host.item_key(&Identifier::parse("minecraft:experience_bottle").ok()?)
}
