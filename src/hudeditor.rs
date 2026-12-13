//! L'editor dell'HUD (tasto col logo DFH nel menu di pausa): la visuale si scurisce e restano
//! chiari solo i riquadri delle mod DFH. Si trascinano per spostarli; si ingrandiscono tirando
//! l'angolino in basso a destra o con la rotella. INVIO salva e torna al menu di pausa, ESC
//! torna indietro senza salvare. La casella "Sfondo" accende o spegne lo sfondo dei riquadri.
//! La X rossa toglie un riquadro, "Reset UI" li rimette tutti al loro posto.

use std::sync::Mutex;

use mod_api::client::hud_layout::Blend;
use mod_api::prelude::*;
use mod_api::*;

use crate::layout::{self, ELEMENTS, Layout, MAX_SCALE, MIN_SCALE, Place};
use crate::menu::{self, Want, contains, ease, fade};
use crate::ui::{self, Panel, Piece, WHITE, tr};
use crate::{deathpoint, durability, infohud, lookat};

/// Quanto e' grande il quadratino per ridimensionare.
const HANDLE: f32 = 5.0;
/// Entro quanti pixel dal centro dello schermo un riquadro si "aggancia" al centro.
const SNAP: f32 = 4.0;
/// La casella "Sfondo" (come le checkbox del gioco: 17x17).
const BOX: f32 = 17.0;

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    /// Sposta: dove abbiamo preso il riquadro, rispetto al suo angolo in alto a sinistra.
    Move([f32; 2]),
    Resize,
}

struct Editor {
    opened: u64,
    /// La disposizione che stiamo cambiando (si salva solo con INVIO).
    layout: Layout,
    /// I riquadri che il giocatore ha toccato: solo questi si salvano con un posto fisso.
    touched: Vec<&'static str>,
    /// Il posto in cui l'editor mostra ogni riquadro (anche quelli non toccati).
    shown: Vec<(&'static str, Place)>,
    /// Dove abbiamo disegnato ogni riquadro nell'ultimo fotogramma (`[x, y, w, h]`).
    rects: Vec<(&'static str, [f32; 4])>,
    grab: Option<(&'static str, Grab)>,
    checkbox: [f32; 4],
    reset: [f32; 4],
    snapped: bool,
}

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);

pub fn start(host: &dyn ClientHost, now: u64) {
    let editor = Editor {
        opened: now,
        layout: layout::current(host),
        touched: Vec::new(),
        shown: Vec::new(),
        rects: Vec::new(),
        grab: None,
        checkbox: [0.0; 4],
        reset: [0.0; 4],
        snapped: false,
    };
    if let Ok(mut slot) = EDITOR.lock() {
        *slot = Some(editor);
    }
}

// ============================================================================ i riquadri

/// Il riquadro `id` come lo mostra l'editor: quello vero o un esempio.
fn panel(host: &dyn ClientHost, draw: &dyn DrawContext, id: &str) -> Option<Panel> {
    match id {
        layout::INFO => infohud::editor_panel(host, draw),
        layout::DEATH => deathpoint::editor_panel(host, draw),
        layout::DURABILITY => durability::editor_panel(host, draw),
        layout::BLOCKVIEWER => blockviewer_panel(host, draw),
        layout::LOOKAT => lookat::editor_panel(host, draw),
        _ => None,
    }
}

/// Il BlockViewer della Drooling Feral (lo disegna lei, ma nell'editor lo mostriamo noi uguale):
/// il blocco che guardi, oppure un blocco d'erba.
fn blockviewer_panel(host: &dyn ClientHost, draw: &dyn DrawContext) -> Option<Panel> {
    if !host.is_loaded("dfh_drooling_feral") {
        return None;
    }
    let looked = match host.crosshair_target() {
        Some(CrosshairTarget::Block { state, .. }) => host.block_item(state.block()),
        _ => None,
    };
    let grass = || Identifier::parse("minecraft:grass_block").ok().and_then(|id| host.item_key(&id));
    let item = looked.filter(|item| item.id(host) != "minecraft:air").or_else(grass)?;
    let stack = ItemStack::new(item, 1)?;
    let name = host.hover_name(&stack);
    let id = item.id(host);
    let namespace = id.split_once(':').map_or("minecraft", |(ns, _)| ns);
    let mod_name = if namespace == "minecraft" { "Minecraft".to_string() } else { ui::title_case(namespace) };
    let text_w = draw.text_width(&name).max(draw.text_width(&mod_name));
    let pieces = vec![
        Piece::Stack { at: [4.0, 6.0], stack, size: 16.0 },
        Piece::Text { at: [24.0, 5.0], text: name, color: WHITE, italic: false },
        Piece::Text { at: [24.0, 15.0], text: mod_name, color: 0xFF55_55FF, italic: true },
    ];
    Some(Panel { size: [24.0 + text_w + 4.0, lookat::BLOCKVIEWER_HEIGHT], pieces })
}

/// Dove sta un riquadro che il giocatore non ha mai spostato: dove l'HUD l'ha disegnato
/// l'ultima volta, oppure (se non l'ha mai disegnato) al suo posto di sempre, piu' o meno.
fn starting_place(id: &str, size: [f32; 2], screen: [f32; 2]) -> Place {
    if let Some(rect) = ui::remembered(id) {
        return layout::place_of(rect, rect[2] / size[0].max(1.0), screen);
    }
    let [w, h] = screen;
    let (x, y) = match id {
        layout::INFO => (2.0 + size[0] / 2.0, 2.0 + size[1] / 2.0),
        layout::DEATH => (2.0 + size[0] / 2.0, 50.0 + size[1] / 2.0),
        layout::DURABILITY => (w - 2.0 - size[0] / 2.0, h - 2.0 - size[1] / 2.0),
        layout::BLOCKVIEWER => (w / 2.0, 4.0 + size[1] / 2.0),
        _ => (w / 2.0, 36.0 + size[1] / 2.0),
    };
    Place { cx: x / w.max(1.0), cy: y / h.max(1.0), scale: 1.0 }
}

impl Editor {
    fn shown(&mut self, id: &'static str, size: [f32; 2], screen: [f32; 2]) -> Place {
        if let Some((_, place)) = self.shown.iter().find(|(key, _)| *key == id) {
            return *place;
        }
        let place = self.layout.get(id).unwrap_or_else(|| starting_place(id, size, screen));
        self.shown.push((id, place));
        place
    }

    fn set_shown(&mut self, id: &'static str, place: Place) {
        match self.shown.iter_mut().find(|(key, _)| *key == id) {
            Some((_, old)) => *old = place,
            None => self.shown.push((id, place)),
        }
        if !self.touched.contains(&id) {
            self.touched.push(id);
        }
    }

    fn rect(&self, id: &str) -> Option<[f32; 4]> {
        self.rects.iter().find(|(key, _)| *key == id).map(|(_, rect)| *rect)
    }

    /// Il riquadro (piu' in alto) sotto il mouse.
    fn under(&self, mouse: [f32; 2]) -> Option<&'static str> {
        self.rects.iter().rev().find(|(_, rect)| contains(grow(*rect, HANDLE), mouse)).map(|(id, _)| *id)
    }

    /// Il riquadro preso segue il mouse: si sposta, o si ridimensiona tenendo fermo l'angolo in alto
    /// a sinistra. Lo chiamano il disegno (a ogni fotogramma) e gli eventi del mouse (anche piu'
    /// volte fra un fotogramma e l'altro, se il mouse va veloce).
    fn drag_to(&mut self, mouse: [f32; 2], screen: [f32; 2]) {
        let Some((id, grab)) = self.grab else { return };
        let Some(rect) = self.rect(id) else { return };
        let Some((_, place)) = self.shown.iter().find(|(key, _)| *key == id).copied() else { return };
        let base = [rect[2] / place.scale, rect[3] / place.scale];
        let next = match grab {
            Grab::Move(offset) => {
                let mut x = mouse[0] - offset[0];
                // Vicino al centro dello schermo si aggancia (con la riga guida).
                if ((x + rect[2] / 2.0) - screen[0] / 2.0).abs() <= SNAP {
                    x = (screen[0] - rect[2]) / 2.0;
                    self.snapped = true;
                }
                let y = mouse[1] - offset[1];
                layout::place_of([x, y, rect[2], rect[3]], place.scale, screen)
            }
            Grab::Resize => {
                let sx = (mouse[0] - rect[0]) / base[0].max(1.0);
                let sy = (mouse[1] - rect[1]) / base[1].max(1.0);
                let scale = ((sx + sy) / 2.0 * 20.0).round() / 20.0;
                let scale = scale.clamp(MIN_SCALE, MAX_SCALE);
                let grown = [rect[0], rect[1], base[0] * scale, base[1] * scale];
                layout::place_of(grown, scale, screen)
            }
        };
        self.set_shown(id, next);
        // Il rettangolo nuovo subito, per il prossimo evento prima del disegno.
        let at = layout::top_left(next, base, screen);
        let moved = [at[0], at[1], base[0] * next.scale, base[1] * next.scale];
        if let Some((_, old)) = self.rects.iter_mut().find(|(key, _)| *key == id) {
            *old = moved;
        }
    }

    /// La disposizione da salvare: quella di prima piu' i riquadri toccati.
    fn result(&self) -> Layout {
        let mut layout = self.layout.clone();
        for id in &self.touched {
            if let Some((_, place)) = self.shown.iter().find(|(key, _)| key == id) {
                layout.set(id, *place);
            }
        }
        layout
    }
}

fn grow(rect: [f32; 4], by: f32) -> [f32; 4] {
    [rect[0] - by, rect[1] - by, rect[2] + 2.0 * by, rect[3] + 2.0 * by]
}

fn handle_rect(rect: [f32; 4]) -> [f32; 4] {
    [rect[0] + rect[2] - HANDLE + 2.0, rect[1] + rect[3] - HANDLE + 2.0, HANDLE, HANDLE]
}

/// La X: un pallino rosso 7x7 sull'angolo in alto a destra.
fn close_rect(rect: [f32; 4]) -> [f32; 4] {
    [(rect[0] + rect[2] - 4.0).floor(), (rect[1] - 3.0).floor(), 7.0, 7.0]
}

fn paint_close(draw: &mut dyn DrawContext, r: [f32; 4]) {
    let [x, y, ..] = r;
    draw.fill([x + 2.0, y, 3.0, 7.0], 0xFFDD_2222);
    draw.fill([x, y + 2.0, 7.0, 3.0], 0xFFDD_2222);
    draw.fill([x + 1.0, y + 1.0, 5.0, 5.0], 0xFFDD_2222);
    for (dx, dy) in [(2.0, 2.0), (4.0, 2.0), (3.0, 3.0), (2.0, 4.0), (4.0, 4.0)] {
        draw.fill([x + dx, y + dy, 1.0, 1.0], WHITE);
    }
}

fn outline(draw: &mut dyn DrawContext, r: [f32; 4], color: u32) {
    draw.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1] + r[3], r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1], 1.0, r[3]], color);
    draw.fill([r[0] + r[2], r[1], 1.0, r[3]], color);
}

// ============================================================================ disegno

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Ok(mut slot) = EDITOR.lock() else { return };
    let Some(editor) = slot.as_mut() else { return };
    let now = host.millis();
    let size = draw.size();
    let [w, h] = size;
    let mouse = screen.mouse;
    let shown = ease(now, editor.opened, 250.0);

    // --- la visuale si scurisce (in 1/4 di secondo).
    draw.fill([0.0, 0.0, w, h], fade(0xB000_0000, shown));

    // --- un riquadro preso: lo spostiamo o ridimensioniamo dove sta il mouse.
    editor.snapped = false;
    editor.drag_to(mouse, size);

    // --- la riga guida al centro, mentre e' agganciato.
    if editor.snapped {
        draw.fill([(w / 2.0).floor(), 0.0, 1.0, h], 0x80FF_FF55);
    }

    // --- il suggerimento al centro, semitrasparente e che "respira" piano.
    let pulse = 0.5 + 0.5 * ((now as f32) / 700.0).sin();
    let hint = tr(host, "editor.hint", "Drag or resize");
    let hint_w = draw.text_width(&hint);
    let hint_y = (h / 2.0 - 14.0).floor();
    draw.text(&hint, [((w - hint_w) / 2.0).floor(), hint_y], fade(0xFFFF_FFFF, shown * (0.45 + 0.15 * pulse)), true);

    // --- la casella "Sfondo", sotto il suggerimento.
    let label = tr(host, "editor.background", "Background");
    let total = BOX + 4.0 + draw.text_width(&label);
    let checkbox = [((w - total) / 2.0).floor(), hint_y + 14.0, BOX, BOX];
    editor.checkbox = [checkbox[0], checkbox[1], total, BOX];
    let hover_box = contains(editor.checkbox, mouse);
    let sprite = match (editor.layout.background, hover_box) {
        (true, true) => "widget/checkbox_selected_highlighted",
        (true, false) => "widget/checkbox_selected",
        (false, true) => "widget/checkbox_highlighted",
        (false, false) => "widget/checkbox",
    };
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: sprite.into(),
        x: checkbox[0] as i32,
        y: checkbox[1] as i32,
        w: BOX as i32,
        h: BOX as i32,
        region: None,
        color: fade(WHITE, shown),
        blend: Blend::Textured,
    }]);
    draw.text(&label, [checkbox[0] + BOX + 4.0, checkbox[1] + 5.0], fade(0xFFE0_E0E0, shown), true);

    // --- "Reset UI", sotto la casella.
    editor.reset = [((w - 80.0) / 2.0).floor(), checkbox[1] + BOX + 4.0, 80.0, 20.0];
    let [bx, by, bw, bh] = editor.reset;
    let button = if contains(editor.reset, mouse) { "widget/button_highlighted" } else { "widget/button" };
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: button.into(),
        x: bx as i32,
        y: by as i32,
        w: bw as i32,
        h: bh as i32,
        region: None,
        color: fade(WHITE, shown),
        blend: Blend::Textured,
    }]);
    let reset = "Reset UI";
    draw.text(reset, [(bx + (bw - draw.text_width(reset)) / 2.0).floor(), by + 6.0], fade(WHITE, shown), true);

    // --- i riquadri, chiari sopra lo scuro, con un piccolo "pop" all'apertura.
    let mut rects = Vec::new();
    let hovered = editor.grab.map(|(id, _)| id).or_else(|| editor.under(mouse));
    for id in ELEMENTS {
        if editor.layout.is_hidden(id) {
            continue;
        }
        let Some(panel) = panel(host, draw, id) else { continue };
        let place = editor.shown(id, panel.size, size);
        let at = layout::top_left(place, panel.size, size);
        let rect = [at[0], at[1], panel.size[0] * place.scale, panel.size[1] * place.scale];
        let pop = 0.9 + 0.1 * shown;
        let scale = place.scale * pop;
        let center = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
        let drawn_at = [center[0] - panel.size[0] * scale / 2.0, center[1] - panel.size[1] * scale / 2.0];
        panel.paint(draw, drawn_at, scale, editor.layout.background);

        // Il contorno: tenue, che pulsa quando il mouse e' sopra, giallo mentre lo tieni.
        let active = hovered == Some(id);
        let color = match editor.grab {
            Some((held, _)) if held == id => 0xFFFF_FF55,
            _ if active => fade(WHITE, 0.55 + 0.4 * pulse),
            _ => fade(WHITE, 0.25 * shown),
        };
        outline(draw, rect, color);
        let handle = handle_rect(rect);
        let handle_color = if contains(grow(handle, 1.0), mouse) || active { WHITE } else { fade(WHITE, 0.5 * shown) };
        draw.fill(handle, handle_color);
        paint_close(draw, close_rect(rect));
        rects.push((id, rect));
    }
    editor.rects = rects;
}

// ============================================================================ mouse e tasti

pub fn mouse_pressed(host: &dyn ClientHost, mouse: [f32; 2], button: i32) {
    let Ok(mut slot) = EDITOR.lock() else { return };
    let Some(editor) = slot.as_mut() else { return };
    if button != 0 {
        return;
    }
    if contains(editor.checkbox, mouse) {
        editor.layout.background = !editor.layout.background;
        menu::click_sound(host);
        return;
    }
    if contains(editor.reset, mouse) {
        editor.layout = Layout::default();
        editor.shown.clear();
        editor.touched.clear();
        editor.rects.clear();
        menu::click_sound(host);
        return;
    }
    // La X ha la precedenza sul trascinamento (il pallino sporge un po' dal riquadro).
    if let Some(&(id, _)) = editor.rects.iter().rev().find(|(_, r)| contains(close_rect(*r), mouse)) {
        editor.layout.hidden.push(id.to_string());
        editor.rects.retain(|(key, _)| *key != id);
        menu::click_sound(host);
        return;
    }
    let Some(id) = editor.under(mouse) else { return };
    let Some(rect) = editor.rect(id) else { return };
    let grab = if contains(grow(handle_rect(rect), 2.0), mouse) {
        Grab::Resize
    } else {
        Grab::Move([mouse[0] - rect[0], mouse[1] - rect[1]])
    };
    editor.grab = Some((id, grab));
}

/// Il mouse si muove con un tasto premuto.
pub fn mouse_dragged(mouse: [f32; 2], screen: [f32; 2]) {
    if let Ok(mut slot) = EDITOR.lock() {
        if let Some(editor) = slot.as_mut() {
            editor.drag_to(mouse, screen);
        }
    }
}

pub fn mouse_released(mouse: [f32; 2], screen: [f32; 2]) {
    if let Ok(mut slot) = EDITOR.lock() {
        if let Some(editor) = slot.as_mut() {
            editor.drag_to(mouse, screen);
            editor.grab = None;
        }
    }
}

/// La rotella sopra un riquadro lo ingrandisce o rimpicciolisce.
pub fn scrolled(mouse: [f32; 2], scroll: f64, screen: [f32; 2]) {
    let Ok(mut slot) = EDITOR.lock() else { return };
    let Some(editor) = slot.as_mut() else { return };
    let Some(id) = editor.under(mouse) else { return };
    let Some(rect) = editor.rect(id) else { return };
    let Some((_, place)) = editor.shown.iter().find(|(key, _)| *key == id).copied() else { return };
    let step = if scroll > 0.0 { 0.1 } else { -0.1 };
    let scale = ((place.scale + step) * 20.0).round() / 20.0;
    let scale = scale.clamp(MIN_SCALE, MAX_SCALE);
    // Cresce attorno al suo centro.
    let base = [rect[2] / place.scale, rect[3] / place.scale];
    let center = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
    let grown = [center[0] - base[0] * scale / 2.0, center[1] - base[1] * scale / 2.0, base[0] * scale, base[1] * scale];
    editor.set_shown(id, layout::place_of(grown, scale, screen));
}

/// INVIO salva e torna alla pausa; ESC torna alla pausa senza salvare. Vero = tasto nostro.
pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    let save = match key {
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => true,
        "key.keyboard.escape" => false,
        _ => return false,
    };
    let Ok(mut slot) = EDITOR.lock() else { return true };
    if let Some(editor) = slot.take() {
        if save {
            layout::save(host, &editor.result());
        }
    }
    menu::click_sound(host);
    menu::request(Want::BackToPause);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salva_solo_i_riquadri_toccati() {
        let mut layout = Layout::default();
        layout.set(layout::DEATH, Place { cx: 0.2, cy: 0.2, scale: 1.0 });
        let mut editor = Editor {
            opened: 0,
            layout: layout.clone(),
            touched: Vec::new(),
            shown: vec![(layout::INFO, Place { cx: 0.1, cy: 0.1, scale: 1.0 })],
            rects: Vec::new(),
            grab: None,
            checkbox: [0.0; 4],
            reset: [0.0; 4],
            snapped: false,
        };
        // Solo guardato: niente cambia.
        assert_eq!(editor.result(), layout);
        // Spostato: si salva, e quello di prima resta.
        editor.set_shown(layout::INFO, Place { cx: 0.5, cy: 0.5, scale: 2.0 });
        let saved = editor.result();
        assert_eq!(saved.get(layout::INFO), Some(Place { cx: 0.5, cy: 0.5, scale: 2.0 }));
        assert_eq!(saved.get(layout::DEATH), layout.get(layout::DEATH));
    }
}
