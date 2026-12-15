//! Il mirino disegnato dal giocatore (tasto col mirino nel menu di pausa).
//!
//! La texture vanilla del mirino e' sostituita da una TRASPARENTE (resource pack interno
//! `dfh_addons_ui`), e al suo posto disegniamo una griglia 15x15 di pixel: colorati, vuoti, o
//! "invertiti" come il mirino vanilla (bianco con la miscela che inverte i colori dietro).
//! Se il giocatore non l'ha mai cambiato, il mirino e' proprio quello vanilla.
//! Si salva in `config/dfh_drooling_feral_addons/crosshair.txt` (resta l'ultimo, niente preset).

use std::path::PathBuf;
use std::sync::Mutex;

use mod_api::client::hud_layout::Blend;
use mod_api::*;

use crate::MOD_ID;
use crate::menu::{self, Want, contains, ease, fade};
use crate::ui::{WHITE, tr};

pub const SIZE: usize = 15;
/// Un pixel "invertito" (come il mirino vanilla). Alfa 0, quindi nessun colore vero lo usa.
pub const INVERT: u32 = 0x00FF_FFFF;
/// Un pixel vuoto.
pub const EMPTY: u32 = 0;

pub type Pixels = [u32; SIZE * SIZE];

/// Il mirino vanilla: una croce di 9 pixel per lato, centrata, invertita.
pub fn vanilla() -> Pixels {
    let mut pixels = [EMPTY; SIZE * SIZE];
    for i in 3..=11 {
        pixels[i * SIZE + 7] = INVERT;
        pixels[7 * SIZE + i] = INVERT;
    }
    pixels
}

/// Il testo del file: 15 righe di 15 parole, `.` vuoto, `x` invertito, `RRGGBB` un colore.
pub fn to_text(pixels: &Pixels) -> String {
    let mut text = String::from("# Drooling Feral Addons - mirino 15x15 (. vuoto, x invertito, RRGGBB colore)\n");
    for row in pixels.chunks(SIZE) {
        let words: Vec<String> = row
            .iter()
            .map(|&p| match p {
                EMPTY => ".".to_string(),
                INVERT => "x".to_string(),
                color => format!("{:06X}", color & 0x00FF_FFFF),
            })
            .collect();
        text.push_str(&words.join(" "));
        text.push('\n');
    }
    text
}

/// Legge il file; se e' rovinato (righe o parole sbagliate) torna `None`.
pub fn parse(text: &str) -> Option<Pixels> {
    let mut pixels = [EMPTY; SIZE * SIZE];
    let rows: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    if rows.len() != SIZE {
        return None;
    }
    for (y, row) in rows.iter().enumerate() {
        let words: Vec<&str> = row.split_whitespace().collect();
        if words.len() != SIZE {
            return None;
        }
        for (x, word) in words.iter().enumerate() {
            pixels[y * SIZE + x] = match *word {
                "." => EMPTY,
                "x" => INVERT,
                hex => 0xFF00_0000 | u32::from_str_radix(hex, 16).ok().filter(|v| *v <= 0xFF_FFFF)?,
            };
        }
    }
    Some(pixels)
}

static CURRENT: Mutex<Option<Pixels>> = Mutex::new(None);

fn path(host: &dyn ClientHost) -> PathBuf {
    host.instance_dir().join("config").join(MOD_ID).join("crosshair.txt")
}

/// Il mirino in uso (la prima volta lo legge dal file; senza file e' quello vanilla).
pub fn current(host: &dyn ClientHost) -> Pixels {
    let Ok(mut current) = CURRENT.lock() else { return vanilla() };
    *current.get_or_insert_with(|| {
        std::fs::read_to_string(path(host)).ok().and_then(|text| parse(&text)).unwrap_or_else(vanilla)
    })
}

fn save(host: &dyn ClientHost, pixels: &Pixels) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(*pixels);
    }
    let file = path(host);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, to_text(pixels));
}

/// Disegna il mirino con l'angolo in alto a sinistra in `origin`, ogni pixel grande `cell`.
pub fn paint(draw: &mut dyn DrawContext, pixels: &Pixels, origin: [i32; 2], cell: i32) {
    let mut ops = Vec::new();
    // Un rettangolo per ogni striscia di pixel uguali in una riga, non uno per pixel: si disegna a ogni
    // fotogramma, e il mirino vanilla passa da 9 pezzi a 3.
    for (row, col, len, p) in runs(pixels) {
        let x = origin[0] + col as i32 * cell;
        let y = origin[1] + row as i32 * cell;
        let w = len as i32 * cell;
        match p {
            EMPTY => {}
            // CONCETTO RUST - stesso `match`, tre casi: vuoto, invertito, colore. Il compilatore
            // controlla che non ne manchi nessuno (qui `color` prende "tutto il resto").
            INVERT => ops.push(GuiDraw::Sprite {
                sprite: "dfh_addons/white".into(),
                x,
                y,
                w,
                h: cell,
                region: None,
                color: WHITE,
                blend: Blend::Crosshair,
            }),
            color => ops.push(GuiDraw::Fill { x0: x, y0: y, x1: x + w, y1: y + cell, color }),
        }
    }
    if !ops.is_empty() {
        let _ = draw.gui_paint(&ops);
    }
}

/// Le strisce di pixel uguali (e non vuoti) riga per riga: (riga, colonna d'inizio, lunghezza, pixel).
fn runs(pixels: &Pixels) -> Vec<(usize, usize, usize, u32)> {
    let mut out = Vec::new();
    for row in 0..SIZE {
        let line = &pixels[row * SIZE..(row + 1) * SIZE];
        let mut col = 0;
        while col < SIZE {
            let p = line[col];
            let start = col;
            while col < SIZE && line[col] == p {
                col += 1;
            }
            if p != EMPTY {
                out.push((row, start, col - start, p));
            }
        }
    }
    out
}

/// Dove il gioco mette il mirino vanilla (15x15 al centro, come `Gui.renderCrosshair`).
fn game_origin(screen: [f32; 2]) -> [i32; 2] {
    [(screen[0] as i32 - SIZE as i32) / 2, (screen[1] as i32 - SIZE as i32) / 2]
}

/// Dopo il livello "mirino" dell'HUD (che il gioco disegna solo quando il mirino si vede: prima
/// persona, niente F1...): il nostro, sopra quello vanilla trasparente.
pub fn gui_layer_post(host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
    if event.layer != "minecraft:crosshair" {
        return;
    }
    // Nell'editor del mirino si vede gia' quello che stai disegnando.
    if menu::open_editor(host) == Some(menu::Which::Crosshair) {
        return;
    }
    let pixels = current(host);
    let origin = game_origin(event.draw.size());
    paint(event.draw, &pixels, origin, 1);
}

// ============================================================================ l'editor

/// I 16 colori di Minecraft (quelli della chat, da §0 a §f).
pub(crate) const PALETTE: [u32; 16] = [
    0xFF00_0000, 0xFF00_00AA, 0xFF00_AA00, 0xFF00_AAAA, 0xFFAA_0000, 0xFFAA_00AA, 0xFFFF_AA00, 0xFFAA_AAAA,
    0xFF55_5555, 0xFF55_55FF, 0xFF55_FF55, 0xFF55_FFFF, 0xFFFF_5555, 0xFFFF_55FF, 0xFFFF_FF55, 0xFFFF_FFFF,
];
const CELL: f32 = 8.0;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Eraser,
}

#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// Dipinge (vero) o cancella (falso) passando sulla griglia.
    Grid(bool),
    Square,
    Hue,
    Preview,
}

struct Editor {
    opened: u64,
    pixels: Pixels,
    tool: Tool,
    color: u32,
    hue: f32,
    sat: f32,
    val: f32,
    held: Option<Held>,
    /// Dove era il mouse all'ultimo pixel dipinto: fra li' e qui dipingiamo la linea intera.
    last: Option<[f32; 2]>,
}

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);

pub fn start_editor(host: &dyn ClientHost, now: u64) {
    let editor = Editor {
        opened: now,
        pixels: current(host),
        tool: Tool::Brush,
        color: INVERT,
        hue: 0.0,
        sat: 1.0,
        val: 1.0,
        held: None,
        last: None,
    };
    if let Ok(mut slot) = EDITOR.lock() {
        *slot = Some(editor);
    }
}

/// Le posizioni di tutto, dalla grandezza dello schermo (le usano disegno e clic).
struct Layout {
    grid: [f32; 4],
    square: [f32; 4],
    hue: [f32; 4],
    swatches: [[f32; 4]; 16],
    brush: [f32; 4],
    eraser: [f32; 4],
    invert: [f32; 4],
    chosen: [f32; 4],
    reset: [f32; 4],
    preview: [f32; 4],
    done: [f32; 4],
    title_y: f32,
}

fn layout(screen: [f32; 2]) -> Layout {
    let cx = (screen[0] / 2.0).floor();
    let top = ((screen[1] - 154.0) / 2.0).floor().max(26.0);
    let grid_side = CELL * SIZE as f32;
    let left = cx - 130.0;
    let right = cx + 8.0;
    let mut swatches = [[0.0; 4]; 16];
    for (i, swatch) in swatches.iter_mut().enumerate() {
        let (col, row) = ((i % 8) as f32, (i / 8) as f32);
        *swatch = [right + col * 14.0, top + 70.0 + row * 14.0, 12.0, 12.0];
    }
    let tools_y = top + 100.0;
    let buttons_y = top + grid_side + 14.0;
    Layout {
        grid: [left, top, grid_side, grid_side],
        square: [right, top, 96.0, 64.0],
        hue: [right + 102.0, top, 10.0, 64.0],
        swatches,
        brush: [right, tools_y, 20.0, 20.0],
        eraser: [right + 24.0, tools_y, 20.0, 20.0],
        invert: [right + 48.0, tools_y, 20.0, 20.0],
        chosen: [right + 76.0, tools_y, 36.0, 20.0],
        reset: [left, buttons_y, 80.0, 20.0],
        preview: [left + 86.0, buttons_y, 88.0, 20.0],
        done: [left + 180.0, buttons_y, 80.0, 20.0],
        title_y: top - 18.0,
    }
}

/// Da tonalita' (0-360), saturazione e luminosita' (0-1) a colore 0xFFRRGGBB.
pub fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// Il contrario di `hsv`.
pub fn to_hsv(color: u32) -> (f32, f32, f32) {
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

fn button(draw: &mut dyn DrawContext, rect: [f32; 4], label: &str, mouse: [f32; 2], highlighted: bool) {
    let _ = draw.widget_button(rect, &Text::literal(label), true, highlighted || contains(rect, mouse));
}

fn icon(draw: &mut dyn DrawContext, rect: [f32; 4], sprite: &'static str, size: i32) {
    let off = ((20 - size) as f32 / 2.0).ceil();
    let _ = draw.gui_paint(&[GuiDraw::Sprite {
        sprite: sprite.into(),
        x: (rect[0] + off) as i32,
        y: (rect[1] + off) as i32,
        w: size,
        h: size,
        region: None,
        color: WHITE,
        blend: Blend::Textured,
    }]);
}

fn frame(draw: &mut dyn DrawContext, r: [f32; 4], color: u32) {
    draw.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1] + r[3], r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1], 1.0, r[3]], color);
    draw.fill([r[0] + r[2], r[1], 1.0, r[3]], color);
}

/// Un pixel "invertito" nell'editor: meta' bianco e meta' nero, per riconoscerlo.
fn invert_swatch(draw: &mut dyn DrawContext, r: [f32; 4]) {
    draw.fill(r, 0xFFFF_FFFF);
    draw.quad([[r[0] + r[2], r[1]], [r[0] + r[2], r[1] + r[3]], [r[0], r[1] + r[3]], [r[0] + r[2], r[1]]], 0xFF00_0000);
}

fn cell_at(grid: [f32; 4], mouse: [f32; 2]) -> Option<usize> {
    if !contains(grid, mouse) {
        return None;
    }
    let x = ((mouse[0] - grid[0]) / CELL) as usize;
    let y = ((mouse[1] - grid[1]) / CELL) as usize;
    (x < SIZE && y < SIZE).then_some(y * SIZE + x)
}

impl Editor {
    fn pick(&mut self, color: u32) {
        self.color = color;
        self.tool = Tool::Brush;
        if color != INVERT {
            let (h, s, v) = to_hsv(color);
            // Un grigio non ha tonalita': teniamo quella di prima.
            if s > 0.0 {
                self.hue = h;
            }
            self.sat = s;
            self.val = v;
        }
    }

    fn follow_mouse(&mut self, l: &Layout, mouse: [f32; 2]) {
        match self.held {
            Some(Held::Grid(paint)) => {
                let value = if paint { self.color } else { EMPTY };
                let from = self.last.unwrap_or(mouse);
                // Un punto ogni mezzo pixel della griglia, da dove era il mouse a dove e'.
                let steps = ((mouse[0] - from[0]).abs().max((mouse[1] - from[1]).abs()) / (CELL / 2.0)).ceil() as usize;
                for k in 0..=steps {
                    let t = if steps == 0 { 1.0 } else { k as f32 / steps as f32 };
                    let p = [from[0] + (mouse[0] - from[0]) * t, from[1] + (mouse[1] - from[1]) * t];
                    if let Some(i) = cell_at(l.grid, p) {
                        self.pixels[i] = value;
                    }
                }
                self.last = Some(mouse);
            }
            Some(Held::Square) => {
                self.sat = ((mouse[0] - l.square[0]) / l.square[2]).clamp(0.0, 1.0);
                self.val = 1.0 - ((mouse[1] - l.square[1]) / l.square[3]).clamp(0.0, 1.0);
                self.color = hsv(self.hue, self.sat, self.val);
                self.tool = Tool::Brush;
            }
            Some(Held::Hue) => {
                self.hue = ((mouse[1] - l.hue[1]) / l.hue[3]).clamp(0.0, 0.999) * 360.0;
                self.color = hsv(self.hue, self.sat, self.val);
                self.tool = Tool::Brush;
            }
            _ => {}
        }
    }
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Ok(mut slot) = EDITOR.lock() else { return };
    let Some(editor) = slot.as_mut() else { return };
    let size = draw.size();
    let mouse = screen.mouse;
    let l = layout(size);

    // --- "Vedi in gioco" tenuto premuto: solo il mirino, dove e come lo disegna il gioco.
    if editor.held == Some(Held::Preview) {
        paint(draw, &editor.pixels, game_origin(size), 1);
        return;
    }
    editor.follow_mouse(&l, mouse);
    let shown = ease(host.millis(), editor.opened, 200.0);

    // --- sfondo scuro come i menu vanilla, e il titolo.
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], fade(0xC010_1010, shown), fade(0xD010_1010, shown));
    let title = tr(host, "crosshair.title", "Crosshair");
    let tw = draw.text_width(&title);
    draw.text(&title, [((size[0] - tw) / 2.0).floor(), l.title_y], WHITE, true);

    // --- la griglia: scacchiera scura per i pixel vuoti, poi i pixel.
    let g = l.grid;
    draw.fill([g[0] - 1.0, g[1] - 1.0, g[2] + 2.0, g[3] + 2.0], 0xFF00_0000);
    for i in 0..SIZE * SIZE {
        let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
        let dark = if (i % SIZE + i / SIZE) % 2 == 0 { 0xFF2A_2A2A } else { 0xFF33_3333 };
        draw.fill([g[0] + x * CELL, g[1] + y * CELL, CELL, CELL], dark);
    }
    // Il centro dello schermo (il pixel 7,7), segnato appena.
    draw.fill([g[0] + 7.0 * CELL, g[1] + 7.0 * CELL, CELL, CELL], 0xFF40_4040);
    for (i, &p) in editor.pixels.iter().enumerate() {
        let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
        let r = [g[0] + x * CELL, g[1] + y * CELL, CELL, CELL];
        match p {
            EMPTY => {}
            INVERT => invert_swatch(draw, r),
            color => draw.fill(r, color),
        }
    }
    if let Some(i) = cell_at(g, mouse) {
        let r = [g[0] + (i % SIZE) as f32 * CELL, g[1] + (i / SIZE) as f32 * CELL, CELL, CELL];
        frame(draw, r, 0xC0FF_FFFF);
    }
    frame(draw, g, 0xFFA0_A0A0);

    // --- il quadrato dei colori: saturazione da sinistra a destra, luminosita' dall'alto in basso.
    let sq = l.square;
    let columns = 48;
    let col_w = sq[2] / columns as f32;
    for c in 0..columns {
        let s = c as f32 / (columns - 1) as f32;
        draw.fill_gradient([sq[0] + c as f32 * col_w, sq[1], col_w + 0.5, sq[3]], hsv(editor.hue, s, 1.0), 0xFF00_0000);
    }
    frame(draw, sq, 0xFFA0_A0A0);
    let marker = [sq[0] + editor.sat * sq[2] - 2.0, sq[1] + (1.0 - editor.val) * sq[3] - 2.0, 4.0, 4.0];
    frame(draw, marker, if editor.val > 0.5 { 0xFF00_0000 } else { WHITE });

    // --- la barra delle tonalita' (rosso, giallo, verde, azzurro, blu, viola, rosso).
    let hb = l.hue;
    for k in 0..6 {
        let y0 = hb[1] + hb[3] * k as f32 / 6.0;
        let y1 = hb[1] + hb[3] * (k + 1) as f32 / 6.0;
        draw.fill_gradient([hb[0], y0, hb[2], y1 - y0], hsv(k as f32 * 60.0, 1.0, 1.0), hsv((k + 1) as f32 * 60.0, 1.0, 1.0));
    }
    frame(draw, hb, 0xFFA0_A0A0);
    let hy = hb[1] + editor.hue / 360.0 * hb[3];
    draw.fill([hb[0] - 2.0, hy - 1.0, hb[2] + 4.0, 1.0], WHITE);
    draw.fill([hb[0] - 2.0, hy + 1.0, hb[2] + 4.0, 1.0], 0xFF00_0000);

    // --- i 16 colori di Minecraft.
    for (rect, color) in l.swatches.iter().zip(PALETTE) {
        draw.fill(*rect, color);
        let selected = editor.tool == Tool::Brush && editor.color == color;
        let edge = if selected { WHITE } else if contains(*rect, mouse) { 0xFFC0_C0C0 } else { 0xFF00_0000 };
        frame(draw, *rect, edge);
    }

    // --- pennello, gomma, "invertito" e il colore scelto.
    button(draw, l.brush, "", mouse, editor.tool == Tool::Brush);
    icon(draw, l.brush, "dfh_addons/brush", 16);
    button(draw, l.eraser, "", mouse, editor.tool == Tool::Eraser);
    icon(draw, l.eraser, "dfh_addons/eraser", 16);
    button(draw, l.invert, "", mouse, editor.tool == Tool::Brush && editor.color == INVERT);
    invert_swatch(draw, [l.invert[0] + 5.0, l.invert[1] + 5.0, 10.0, 10.0]);
    let chosen = l.chosen;
    draw.fill([chosen[0] - 1.0, chosen[1] - 1.0, chosen[2] + 2.0, chosen[3] + 2.0], 0xFFA0_A0A0);
    match (editor.tool, editor.color) {
        (Tool::Eraser, _) => draw.fill(chosen, 0xFF2A_2A2A),
        (_, INVERT) => invert_swatch(draw, chosen),
        (_, color) => draw.fill(chosen, color),
    }

    // --- i tasti in basso.
    let reset = host.translate("controls.reset").unwrap_or_else(|| "Reset".into());
    let done = host.translate("gui.done").unwrap_or_else(|| "Done".into());
    button(draw, l.reset, &reset, mouse, false);
    button(draw, l.preview, &tr(host, "crosshair.preview", "See in game"), mouse, false);
    button(draw, l.done, &done, mouse, false);

    // --- i suggerimenti dei tasti a icona.
    let tip = if contains(l.brush, mouse) {
        Some(tr(host, "crosshair.brush", "Brush"))
    } else if contains(l.eraser, mouse) {
        Some(tr(host, "crosshair.eraser", "Eraser"))
    } else if contains(l.invert, mouse) {
        Some(tr(host, "crosshair.invert", "Inverted, like the vanilla crosshair"))
    } else {
        None
    };
    if let Some(tip) = tip {
        let _ = draw.gui_tooltip(&[Text::literal(tip)], mouse);
    }
}

pub fn mouse_pressed(host: &dyn ClientHost, mouse: [f32; 2], button: i32, screen: [f32; 2]) {
    let Ok(mut slot) = EDITOR.lock() else { return };
    let Some(editor) = slot.as_mut() else { return };
    let l = layout(screen);
    // Tasto destro sulla griglia = cancella, sempre.
    if button == 1 {
        if contains(l.grid, mouse) {
            editor.held = Some(Held::Grid(false));
            editor.follow_mouse(&l, mouse);
        }
        return;
    }
    if button != 0 {
        return;
    }
    if contains(l.grid, mouse) {
        editor.held = Some(Held::Grid(editor.tool == Tool::Brush));
    } else if contains(l.square, mouse) {
        editor.held = Some(Held::Square);
    } else if contains([l.hue[0] - 2.0, l.hue[1], l.hue[2] + 4.0, l.hue[3]], mouse) {
        editor.held = Some(Held::Hue);
    } else if let Some(i) = l.swatches.iter().position(|r| contains(*r, mouse)) {
        editor.pick(PALETTE[i]);
        menu::click_sound(host);
    } else if contains(l.brush, mouse) {
        editor.tool = Tool::Brush;
        menu::click_sound(host);
    } else if contains(l.eraser, mouse) {
        editor.tool = Tool::Eraser;
        menu::click_sound(host);
    } else if contains(l.invert, mouse) {
        editor.pick(INVERT);
        menu::click_sound(host);
    } else if contains(l.reset, mouse) {
        editor.pixels = vanilla();
        menu::click_sound(host);
    } else if contains(l.preview, mouse) {
        editor.held = Some(Held::Preview);
        menu::click_sound(host);
    } else if contains(l.done, mouse) {
        menu::click_sound(host);
        let pixels = editor.pixels;
        *slot = None;
        save(host, &pixels);
        menu::request(Want::BackToPause);
        return;
    }
    editor.follow_mouse(&l, mouse);
}

/// Il mouse si muove con un tasto premuto: dipinge o sceglie il colore anche fra un fotogramma e l'altro.
pub fn mouse_dragged(mouse: [f32; 2], screen: [f32; 2]) {
    if let Ok(mut slot) = EDITOR.lock() {
        if let Some(editor) = slot.as_mut() {
            editor.follow_mouse(&layout(screen), mouse);
        }
    }
}

pub fn mouse_released(mouse: [f32; 2], screen: [f32; 2]) {
    if let Ok(mut slot) = EDITOR.lock() {
        if let Some(editor) = slot.as_mut() {
            editor.follow_mouse(&layout(screen), mouse);
            editor.held = None;
            editor.last = None;
        }
    }
}

/// INVIO salva e torna alla pausa; ESC torna alla pausa senza salvare. Vero = tasto nostro.
pub fn key(host: &dyn ClientHost, key: &str) -> bool {
    let save_it = match key {
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => true,
        "key.keyboard.escape" => false,
        _ => return false,
    };
    let Ok(mut slot) = EDITOR.lock() else { return true };
    if let Some(editor) = slot.take() {
        if save_it {
            save(host, &editor.pixels);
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
    fn strisce_del_mirino() {
        let v = vanilla();
        let pieces = runs(&v);
        // Ogni pixel non vuoto sta in una e una sola striscia.
        let filled = v.iter().filter(|&&p| p != EMPTY).count();
        assert_eq!(pieces.iter().map(|r| r.2).sum::<usize>(), filled);
        assert!(pieces.len() < filled);
        let mut row = [EMPTY; SIZE * SIZE];
        row[3] = 7;
        row[4] = 7;
        row[5] = 9;
        assert_eq!(runs(&row), vec![(0, 3, 2, 7), (0, 5, 1, 9)]);
    }

    #[test]
    fn il_file_torna_uguale() {
        let mut pixels = vanilla();
        pixels[0] = 0xFFFF_5555;
        pixels[SIZE * SIZE - 1] = 0xFF00_00AA;
        assert_eq!(parse(&to_text(&pixels)), Some(pixels));
        assert_eq!(parse("rotto"), None);
    }

    #[test]
    fn mirino_vanilla() {
        let pixels = vanilla();
        // 9 + 9 pixel con il centro in comune.
        assert_eq!(pixels.iter().filter(|&&p| p == INVERT).count(), 17);
        assert_eq!(pixels[7 * SIZE + 7], INVERT);
        assert_eq!(pixels[2 * SIZE + 7], EMPTY);
    }

    #[test]
    fn colori() {
        assert_eq!(hsv(0.0, 1.0, 1.0), 0xFFFF_0000);
        assert_eq!(hsv(120.0, 1.0, 1.0), 0xFF00_FF00);
        assert_eq!(hsv(240.0, 1.0, 0.5), 0xFF00_0080);
        let (h, s, v) = to_hsv(0xFF55_55FF);
        assert_eq!(hsv(h, s, v), 0xFF55_55FF);
    }
}
