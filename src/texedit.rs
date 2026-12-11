//! Gli editor delle texture dell'HUD (aperti dalla schermata di scelta, `texscreen`).
//!
//! - `PixelEditor`: disegni la texture pixel per pixel, come l'editor del mirino ma con zoom
//!   (rotellina) e spostamento (tasto centrale), pennello, gomma, secchiello, contagocce,
//!   specchio, griglia, annulla/ripeti, colori recenti e l'anteprima "in gioco" animata.
//! - `TintEditor`: per bolle e barra dell'esperienza cambi solo tonalita', saturazione e
//!   luminosita' (tre cursori), con l'anteprima animata.

use std::sync::Mutex;

use mod_api::client::hud_layout::Blend;
use mod_api::*;

use crate::crosshair::{PALETTE, hsv, to_hsv};
use crate::menu::{self, contains, ease, fade};
use crate::texscreen::{approach, button, button_colored, outline, paint_image, text_centered, text_wrapped};
use crate::textures::{self, Entry, Group, Image, Set, Tint};
use crate::ui::{GRAY, WHITE, tr};
use crate::MOD_ID;

/// Cosa chiede un editor alla schermata.
pub enum Action {
    None,
    Back,
    SaveImage(Image),
    SaveTint(Tint),
}

const CTRL: u32 = 2;
const SHIFT: u32 = 1;
const RECENT: usize = 8;
const UNDO: usize = 64;
/// I livelli di zoom (pixel della GUI per pixel della texture), oltre a quello che "sta tutto".
const ZOOMS: [f32; 11] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0];

// ============================================================================ colori recenti

static RECENT_COLORS: Mutex<Option<Vec<u32>>> = Mutex::new(None);

fn recent_path(host: &dyn ClientHost) -> std::path::PathBuf {
    host.instance_dir().join("config").join(MOD_ID).join("recent_colors.txt")
}

fn recent(host: &dyn ClientHost) -> Vec<u32> {
    let Ok(mut slot) = RECENT_COLORS.lock() else { return Vec::new() };
    slot.get_or_insert_with(|| {
        std::fs::read_to_string(recent_path(host))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| u32::from_str_radix(l.trim(), 16).ok())
            .filter(|c| c >> 24 != 0)
            .take(RECENT)
            .collect()
    })
    .clone()
}

fn remember_color(host: &dyn ClientHost, color: u32) {
    let mut colors = recent(host);
    colors.retain(|&c| c != color);
    colors.insert(0, color);
    colors.truncate(RECENT);
    let text: String = colors.iter().map(|c| format!("{c:08X}\n")).collect();
    let _ = std::fs::write(recent_path(host), text);
    if let Ok(mut slot) = RECENT_COLORS.lock() {
        *slot = Some(colors);
    }
}

// ============================================================================ l'anteprima "in gioco"

/// I tre sprite della stessa famiglia (pieno, mezzo, vuoto) di quello che stai disegnando.
fn family(id: &str) -> [String; 3] {
    let s = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
    if id.starts_with("heart/vehicle") {
        s("heart/vehicle_full", "heart/vehicle_half", "heart/vehicle_container")
    } else if id.starts_with("heart/") && id.contains("hardcore") {
        s("heart/hardcore_full", "heart/hardcore_half", "heart/container_hardcore")
    } else if let Some(rest) = id.strip_prefix("heart/") {
        let kind = rest.trim_end_matches("full").trim_end_matches("half");
        let kind = if kind == "container" { "" } else { kind };
        [format!("heart/{kind}full"), format!("heart/{kind}half"), "heart/container".to_string()]
    } else if id.starts_with("food") {
        let tail = if id.ends_with("_hunger") { "_hunger" } else { "" };
        [format!("food_full{tail}"), format!("food_half{tail}"), format!("food_empty{tail}")]
    } else {
        s("armor_full", "armor_half", "armor_empty")
    }
}

/// Una fila di 10 icone come nell'HUD, che si svuota e si riempie, e sotto le tre icone grandi.
fn paint_row(draw: &mut dyn DrawContext, get: &dyn Fn(&str) -> Option<Image>, entry: &Entry, r: [f32; 4], now: u64) {
    let [full, half, empty] = family(entry.id);
    let (full, half, empty) = (get(&full), get(&half), get(&empty));
    let phase = (now / 220 % 40) as i32;
    let value = if phase < 20 { 20 - phase } else { phase - 20 };
    let x0 = (r[0] + (r[2] - 81.0) / 2.0).floor();
    let y0 = r[1] + 4.0;
    for i in 0..10 {
        // La fame si riempie da destra, come nel gioco.
        let slot = if entry.group == Group::Hunger { 9 - i } else { i };
        let at = [x0 + slot as f32 * 8.0, y0];
        let level = value - 2 * i;
        let icon = if level >= 2 { &full } else if level == 1 { &half } else { &empty };
        if entry.group != Group::Armor {
            if let Some(e) = &empty {
                paint_image(draw, e, at, 1.0, 1.0);
            }
        }
        if let Some(image) = icon {
            paint_image(draw, image, at, 1.0, 1.0);
        }
    }
    for (k, icon) in [&full, &half, &empty].into_iter().enumerate() {
        if let Some(image) = icon {
            let at = [(r[0] + r[2] / 2.0 - 31.0 + k as f32 * 22.0).floor(), r[1] + 18.0];
            paint_image(draw, image, at, 2.0, 1.0);
        }
    }
}

fn paint_context(draw: &mut dyn DrawContext, get: &dyn Fn(&str) -> Option<Image>, entry: &Entry, r: [f32; 4], now: u64) {
    match entry.group {
        Group::Hotbar if entry.id.starts_with("hotbar_offhand") => {
            for (k, name) in ["hotbar_offhand_left", "hotbar_offhand_right"].into_iter().enumerate() {
                if let Some(image) = get(name) {
                    let at = [(r[0] + r[2] / 2.0 - 31.0 + k as f32 * 33.0).floor(), r[1] + 8.0];
                    paint_image(draw, &image, at, 1.0, 1.0);
                }
            }
        }
        Group::Hotbar => {
            let scale = ((r[2] - 6.0) / 182.0).min(1.0);
            let at = [r[0] + (r[2] - 182.0 * scale) / 2.0, r[1] + (r[3] - 22.0 * scale) / 2.0];
            if let Some(bar) = get("hotbar") {
                paint_image(draw, &bar, at, scale, 1.0);
            }
            // La casella scelta che scorre da sola.
            let slot = (now / 700 % 9) as f32;
            if let Some(sel) = get("hotbar_selection") {
                paint_image(draw, &sel, [at[0] + (slot * 20.0 - 1.0) * scale, at[1] - scale], scale, 1.0);
            }
        }
        _ => paint_row(draw, get, entry, r, now),
    }
}

// ============================================================================ l'editor dei pixel

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Brush,
    Eraser,
    Fill,
    Picker,
}

#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// Dipinge questo colore (0 = cancella) passando sulla tela.
    Paint(u32),
    Pan,
    Square,
    Hue,
    Alpha,
    Original,
}

/// I tasti a icona a sinistra, nell'ordine.
#[derive(Clone, Copy, PartialEq)]
enum Button {
    Tool(Tool),
    Mirror,
    Grid,
    Undo,
    Redo,
}

const BUTTONS: [(Button, &str); 8] = [
    (Button::Tool(Tool::Brush), "dfh_addons/brush"),
    (Button::Tool(Tool::Eraser), "dfh_addons/eraser"),
    (Button::Tool(Tool::Fill), "dfh_addons/fill"),
    (Button::Tool(Tool::Picker), "dfh_addons/picker"),
    (Button::Mirror, "dfh_addons/mirror"),
    (Button::Grid, "dfh_addons/grid"),
    (Button::Undo, "dfh_addons/undo"),
    (Button::Redo, "dfh_addons/redo"),
];

pub struct PixelEditor {
    pub entry: &'static Entry,
    image: Image,
    /// Com'era all'apertura (per sapere se hai cambiato qualcosa) e quella di partenza (Ripristina).
    start: Image,
    base: Image,
    undo: Vec<Vec<u32>>,
    redo: Vec<Vec<u32>>,
    /// La tela prima del tratto in corso.
    stroke: Option<Vec<u32>>,
    tool: Tool,
    mirror: bool,
    grid: bool,
    color: u32,
    hue: f32,
    sat: f32,
    val: f32,
    alpha: f32,
    held: Option<Held>,
    last: Option<[f32; 2]>,
    last_cell: Option<(usize, usize)>,
    /// Zoom (pixel della GUI per pixel) e il punto della texture al centro della tela; `target_*`
    /// e' dove stanno andando (lo zoom scivola).
    cell: f32,
    center: [f32; 2],
    target_cell: f32,
    target_center: [f32; 2],
    confirm_back: Option<u64>,
    last_frame: u64,
}

struct EdLayout {
    back: [f32; 4],
    tools: [[f32; 4]; 8],
    preview: [f32; 4],
    reset: [f32; 4],
    original: [f32; 4],
    canvas: [f32; 4],
    save: [f32; 4],
    panel: [f32; 4],
    square: [f32; 4],
    hue: [f32; 4],
    alpha: [f32; 4],
    swatches: [[f32; 4]; 16],
    recent_y: f32,
    recent: [[f32; 4]; RECENT],
    chosen: [f32; 4],
}

fn ed_layout(size: [f32; 2]) -> EdLayout {
    let m = 8.0;
    let wide = size[0] >= 400.0;
    let lw = if wide { 100.0 } else { 80.0 };
    let rw = if wide { 124.0 } else { 112.0 };
    let cols = ((lw + 4.0) / 24.0f32).floor() as usize;
    let tools = std::array::from_fn(|i| [m + (i % cols) as f32 * 24.0, 50.0 + (i / cols) as f32 * 24.0, 20.0, 20.0]);
    let tools_end = 50.0 + BUTTONS.len().div_ceil(cols) as f32 * 24.0;
    let cx0 = m + lw + 10.0;
    let cx1 = size[0] - m - rw - 10.0;
    let cw = cx1 - cx0;
    let half = ((cw - 4.0) / 2.0).floor();
    let rx = size[0] - m - rw;
    let sw = ((rw - 14.0) / 8.0).floor();
    let swatches = std::array::from_fn(|i| [rx + (i % 8) as f32 * (sw + 2.0), 100.0 + (i / 8) as f32 * (sw + 2.0), sw, sw]);
    let recent_y = 100.0 + 2.0 * (sw + 2.0) + 4.0;
    let recent = std::array::from_fn(|i| [rx + i as f32 * (sw + 2.0), recent_y + 10.0, sw, sw]);
    EdLayout {
        back: [m, 24.0, lw, 20.0],
        tools,
        preview: [m, tools_end + 12.0, lw, 40.0],
        reset: [cx0, 24.0, half, 20.0],
        original: [cx0 + half + 4.0, 24.0, cw - half - 4.0, 20.0],
        canvas: [cx0, 50.0, cw, size[1] - 50.0 - 32.0],
        save: [(cx0 + cw / 2.0 - 60.0).floor(), size[1] - 26.0, 120.0, 20.0],
        panel: [rx - 5.0, 19.0, rw + 10.0, recent_y + 10.0 + sw + 28.0 - 19.0],
        square: [rx, 24.0, rw - 16.0, 56.0],
        hue: [rx + rw - 10.0, 24.0, 10.0, 56.0],
        alpha: [rx, 86.0, rw, 6.0],
        swatches,
        recent_y,
        recent,
        chosen: [rx, recent_y + 10.0 + sw + 6.0, 28.0, 14.0],
    }
}

/// Il colore piu' usato (non trasparente) dell'immagine: il primo colore del pennello.
fn main_color(image: &Image) -> u32 {
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for &p in image.px.iter().filter(|p| *p >> 24 != 0) {
        match counts.iter_mut().find(|(c, _)| *c == p) {
            Some((_, n)) => *n += 1,
            None => counts.push((p, 1)),
        }
    }
    counts.iter().max_by_key(|(_, n)| *n).map(|(c, _)| *c).unwrap_or(0xFFFF_FFFF)
}

/// I pixel della linea da `a` a `b` (Bresenham).
fn line(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (a.0 as i32, a.1 as i32);
    let (x1, y1) = (b.0 as i32, b.1 as i32);
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let mut out = vec![(x as usize, y as usize)];
    while (x, y) != (x1, y1) {
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
        out.push((x as usize, y as usize));
    }
    out
}

/// Riempie col colore `value` la zona dello stesso colore attorno a (x, y). Vero = ha cambiato.
fn flood(image: &mut Image, x: usize, y: usize, value: u32) -> bool {
    let target = image.get(x, y);
    if target == value {
        return false;
    }
    let mut stack = vec![(x, y)];
    while let Some((x, y)) = stack.pop() {
        if image.get(x, y) != target {
            continue;
        }
        image.px[y * image.w + x] = value;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if x + 1 < image.w {
            stack.push((x + 1, y));
        }
        if y + 1 < image.h {
            stack.push((x, y + 1));
        }
    }
    true
}

impl PixelEditor {
    pub fn new(_host: &dyn ClientHost, entry: &'static Entry, image: Image, base: Image, now: u64) -> PixelEditor {
        let mut editor = PixelEditor {
            entry,
            start: image.clone(),
            image,
            base,
            undo: Vec::new(),
            redo: Vec::new(),
            stroke: None,
            tool: Tool::Brush,
            mirror: false,
            grid: true,
            color: 0,
            hue: 0.0,
            sat: 1.0,
            val: 1.0,
            alpha: 1.0,
            held: None,
            last: None,
            last_cell: None,
            cell: 0.0,
            center: [0.0; 2],
            target_cell: 0.0,
            target_center: [0.0; 2],
            confirm_back: None,
            last_frame: now,
        };
        editor.pick(main_color(&editor.image));
        editor
    }

    fn changed(&self) -> bool {
        self.image != self.start
    }

    fn pick(&mut self, color: u32) {
        self.color = color;
        let (h, s, v) = to_hsv(color);
        if s > 0.0 {
            self.hue = h;
        }
        self.sat = s;
        self.val = v;
        self.alpha = (color >> 24) as f32 / 255.0;
        self.tool = Tool::Brush;
    }

    fn update_color(&mut self) {
        let a = (self.alpha * 255.0).round() as u32;
        self.color = if a == 0 { 0 } else { (hsv(self.hue, self.sat, self.val) & 0x00FF_FFFF) | (a << 24) };
        self.tool = Tool::Brush;
    }

    // --- la tela: zoom e posizione

    fn fit(&self, canvas: [f32; 4]) -> f32 {
        let f = ((canvas[2] - 8.0) / self.image.w as f32).min((canvas[3] - 8.0) / self.image.h as f32);
        if f >= 1.0 { f.floor().min(32.0) } else { f }
    }

    fn origin(canvas: [f32; 4], center: [f32; 2], cell: f32) -> [f32; 2] {
        [canvas[0] + canvas[2] / 2.0 - center[0] * cell, canvas[1] + canvas[3] / 2.0 - center[1] * cell]
    }

    fn cell_at(&self, canvas: [f32; 4], mouse: [f32; 2]) -> Option<(usize, usize)> {
        if !contains(canvas, mouse) || self.cell <= 0.0 {
            return None;
        }
        let o = Self::origin(canvas, self.center, self.cell);
        let (x, y) = (((mouse[0] - o[0]) / self.cell).floor(), ((mouse[1] - o[1]) / self.cell).floor());
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.image.w && (y as usize) < self.image.h).then_some((x as usize, y as usize))
    }

    fn clamp_center(&self, c: [f32; 2]) -> [f32; 2] {
        [c[0].clamp(0.0, self.image.w as f32), c[1].clamp(0.0, self.image.h as f32)]
    }

    pub fn scrolled(&mut self, _host: &dyn ClientHost, mouse: [f32; 2], amount: f32, size: [f32; 2]) {
        let l = ed_layout(size);
        if !contains(l.canvas, mouse) || amount == 0.0 {
            return;
        }
        let fit = self.fit(l.canvas);
        let mut levels: Vec<f32> = ZOOMS.to_vec();
        levels.push(fit);
        levels.push((fit * 0.5).min(1.0));
        levels.sort_by(|a, b| a.total_cmp(b));
        levels.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        let now = self.target_cell;
        let next = if amount > 0.0 {
            levels.iter().copied().find(|&z| z > now + 0.01)
        } else {
            levels.iter().rev().copied().find(|&z| z < now - 0.01)
        };
        let Some(next) = next else { return };
        // Il punto sotto il mouse resta sotto il mouse.
        let c = [l.canvas[0] + l.canvas[2] / 2.0, l.canvas[1] + l.canvas[3] / 2.0];
        let p = [self.target_center[0] + (mouse[0] - c[0]) / now, self.target_center[1] + (mouse[1] - c[1]) / now];
        self.target_center = self.clamp_center([p[0] - (mouse[0] - c[0]) / next, p[1] - (mouse[1] - c[1]) / next]);
        self.target_cell = next;
    }

    // --- dipingere

    fn put(&mut self, x: usize, y: usize, value: u32) {
        let w = self.image.w;
        self.image.px[y * w + x] = value;
        if self.mirror {
            self.image.px[y * w + (w - 1 - x)] = value;
        }
    }

    fn follow(&mut self, l: &EdLayout, mouse: [f32; 2]) {
        match self.held {
            Some(Held::Paint(value)) => {
                let from = self.last.unwrap_or(mouse);
                let step = (self.cell / 2.0).max(0.5);
                let steps = ((mouse[0] - from[0]).abs().max((mouse[1] - from[1]).abs()) / step).ceil() as usize;
                for k in 0..=steps {
                    let t = if steps == 0 { 1.0 } else { k as f32 / steps as f32 };
                    let p = [from[0] + (mouse[0] - from[0]) * t, from[1] + (mouse[1] - from[1]) * t];
                    if let Some((x, y)) = self.cell_at(l.canvas, p) {
                        self.put(x, y, value);
                        self.last_cell = Some((x, y));
                    }
                }
                self.last = Some(mouse);
            }
            Some(Held::Pan) => {
                let from = self.last.unwrap_or(mouse);
                let d = [(mouse[0] - from[0]) / self.cell, (mouse[1] - from[1]) / self.cell];
                self.center = self.clamp_center([self.center[0] - d[0], self.center[1] - d[1]]);
                self.target_center = self.clamp_center([self.target_center[0] - d[0], self.target_center[1] - d[1]]);
                self.last = Some(mouse);
            }
            Some(Held::Square) => {
                self.sat = ((mouse[0] - l.square[0]) / l.square[2]).clamp(0.0, 1.0);
                self.val = 1.0 - ((mouse[1] - l.square[1]) / l.square[3]).clamp(0.0, 1.0);
                if self.alpha <= 0.0 {
                    self.alpha = 1.0;
                }
                self.update_color();
            }
            Some(Held::Hue) => {
                self.hue = ((mouse[1] - l.hue[1]) / l.hue[3]).clamp(0.0, 0.999) * 360.0;
                if self.alpha <= 0.0 {
                    self.alpha = 1.0;
                }
                self.update_color();
            }
            Some(Held::Alpha) => {
                self.alpha = ((mouse[0] - l.alpha[0]) / l.alpha[2]).clamp(0.0, 1.0);
                self.update_color();
            }
            _ => {}
        }
    }

    fn push_undo(&mut self, before: Vec<u32>) {
        self.undo.push(before);
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(px) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.image.px, px));
        }
    }

    fn redo(&mut self) {
        if let Some(px) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.image.px, px));
        }
    }

    /// INDIETRO: se hai cambiato qualcosa, il primo clic chiede conferma.
    fn back(&mut self, now: u64) -> Action {
        let confirmed = self.confirm_back.is_some_and(|at| now.saturating_sub(at) < 3000);
        if !self.changed() || confirmed {
            Action::Back
        } else {
            self.confirm_back = Some(now);
            Action::None
        }
    }

    fn press_button(&mut self, which: Button) {
        match which {
            Button::Tool(tool) => self.tool = tool,
            Button::Mirror => self.mirror = !self.mirror,
            Button::Grid => self.grid = !self.grid,
            Button::Undo => self.undo(),
            Button::Redo => self.redo(),
        }
    }

    pub fn mouse_pressed(&mut self, host: &dyn ClientHost, mouse: [f32; 2], button: i32, modifiers: u32, size: [f32; 2], now: u64) -> Action {
        let l = ed_layout(size);
        if button == 2 && contains(l.canvas, mouse) {
            self.held = Some(Held::Pan);
            self.last = Some(mouse);
            return Action::None;
        }
        if let Some((x, y)) = self.cell_at(l.canvas, mouse) {
            if button != 0 && button != 1 {
                return Action::None;
            }
            let picker = button == 0 && (self.tool == Tool::Picker || modifiers & CTRL != 0);
            if picker {
                let p = self.image.get(x, y);
                if p >> 24 == 0 {
                    self.tool = Tool::Eraser;
                } else {
                    self.pick(p);
                }
                menu::click_sound(host);
                return Action::None;
            }
            let erase = button == 1 || self.tool == Tool::Eraser;
            let value = if erase { 0 } else { self.color };
            let before = self.image.px.clone();
            if self.tool == Tool::Fill && button == 0 {
                let mut changed = flood(&mut self.image, x, y, value);
                if self.mirror {
                    let mirrored = self.image.w - 1 - x;
                    changed |= flood(&mut self.image, mirrored, y, value);
                }
                if changed {
                    self.push_undo(before);
                    if value != 0 {
                        remember_color(host, value);
                    }
                }
                return Action::None;
            }
            // Shift+clic: una linea dritta dall'ultimo pixel dipinto.
            if modifiers & SHIFT != 0 {
                if let Some(from) = self.last_cell {
                    for (px, py) in line(from, (x, y)) {
                        self.put(px, py, value);
                    }
                }
            }
            self.stroke = Some(before);
            self.held = Some(Held::Paint(value));
            self.last = Some(mouse);
            self.follow(&l, mouse);
            return Action::None;
        }
        if button != 0 {
            return Action::None;
        }
        if contains(l.square, mouse) {
            self.held = Some(Held::Square);
        } else if contains([l.hue[0] - 2.0, l.hue[1], l.hue[2] + 4.0, l.hue[3]], mouse) {
            self.held = Some(Held::Hue);
        } else if contains([l.alpha[0], l.alpha[1] - 2.0, l.alpha[2], l.alpha[3] + 4.0], mouse) {
            self.held = Some(Held::Alpha);
        } else if let Some(i) = l.swatches.iter().position(|r| contains(*r, mouse)) {
            self.pick(PALETTE[i]);
            menu::click_sound(host);
        } else if let Some(i) = l.recent.iter().position(|r| contains(*r, mouse)) {
            if let Some(&c) = recent(host).get(i) {
                self.pick(c);
                menu::click_sound(host);
            }
        } else if let Some(i) = l.tools.iter().position(|r| contains(*r, mouse)) {
            self.press_button(BUTTONS[i].0);
            menu::click_sound(host);
        } else if contains(l.back, mouse) {
            menu::click_sound(host);
            return self.back(now);
        } else if contains(l.reset, mouse) {
            if self.image != self.base {
                menu::click_sound(host);
                let before = std::mem::replace(&mut self.image.px, self.base.px.clone());
                self.push_undo(before);
            }
        } else if contains(l.original, mouse) {
            menu::click_sound(host);
            self.held = Some(Held::Original);
        } else if contains(l.save, mouse) {
            menu::click_sound(host);
            return Action::SaveImage(self.image.clone());
        }
        self.follow(&l, mouse);
        Action::None
    }

    pub fn mouse_dragged(&mut self, _host: &dyn ClientHost, mouse: [f32; 2], _button: i32, size: [f32; 2]) {
        self.follow(&ed_layout(size), mouse);
    }

    pub fn mouse_released(&mut self, host: &dyn ClientHost, mouse: [f32; 2], _button: i32, size: [f32; 2]) {
        self.follow(&ed_layout(size), mouse);
        if let (Some(Held::Paint(value)), Some(before)) = (self.held, self.stroke.take()) {
            if before != self.image.px {
                self.push_undo(before);
                if value != 0 {
                    remember_color(host, value);
                }
            }
        }
        self.held = None;
        self.last = None;
    }

    /// Tasti: B E F I = strumenti, M specchio, G griglia, Ctrl+Z / Ctrl+Y, INVIO salva, ESC indietro.
    pub fn key(&mut self, _host: &dyn ClientHost, key: &str, modifiers: u32, now: u64) -> Option<Action> {
        let ctrl = modifiers & CTRL != 0;
        match key {
            "key.keyboard.escape" => return Some(self.back(now)),
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => return Some(Action::SaveImage(self.image.clone())),
            "key.keyboard.z" if ctrl && modifiers & SHIFT != 0 => self.redo(),
            "key.keyboard.z" if ctrl => self.undo(),
            "key.keyboard.y" if ctrl => self.redo(),
            "key.keyboard.b" => self.tool = Tool::Brush,
            "key.keyboard.e" => self.tool = Tool::Eraser,
            "key.keyboard.f" => self.tool = Tool::Fill,
            "key.keyboard.i" => self.tool = Tool::Picker,
            "key.keyboard.m" => self.mirror = !self.mirror,
            "key.keyboard.g" => self.grid = !self.grid,
            _ => return None,
        }
        Some(Action::None)
    }

    // --- disegno

    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, working: &Set, mouse: [f32; 2], now: u64, dt: f32, opened: u64) {
        let size = draw.size();
        let l = ed_layout(size);
        let _ = dt;
        let dt = now.saturating_sub(self.last_frame).min(100) as f32;
        self.last_frame = now;
        let shown = ease(now, opened, 240.0);
        if self.target_cell <= 0.0 {
            // Prima volta: la texture intera al centro, e lo zoom che arriva da piu' lontano.
            self.target_cell = self.fit(l.canvas);
            self.target_center = [self.image.w as f32 / 2.0, self.image.h as f32 / 2.0];
            self.cell = self.target_cell * 0.6;
            self.center = self.target_center;
        }
        self.cell = approach(self.cell, self.target_cell, dt, 55.0);
        self.center = [approach(self.center[0], self.target_center[0], dt, 55.0), approach(self.center[1], self.target_center[1], dt, 55.0)];
        self.follow(&l, mouse);
        let original = self.held == Some(Held::Original);

        // --- a sinistra: indietro, gli strumenti, l'anteprima in gioco.
        if self.confirm_back.is_some_and(|at| now.saturating_sub(at) < 3000) {
            button_colored(draw, l.back, &tr(host, "tex.discard", "Discard changes?"), "#FF5555", mouse, true);
        } else {
            button(draw, l.back, &format!("< {}", tr(host, "tex.back", "Back to textures")), mouse, true);
        }
        for (i, (which, sprite)) in BUTTONS.iter().enumerate() {
            let r = l.tools[i];
            let on = match which {
                Button::Tool(t) => self.tool == *t,
                Button::Mirror => self.mirror,
                Button::Grid => self.grid,
                Button::Undo => !self.undo.is_empty(),
                Button::Redo => !self.redo.is_empty(),
            };
            let active = !matches!(which, Button::Undo | Button::Redo) || on;
            let lit = matches!(which, Button::Tool(_) | Button::Mirror | Button::Grid) && on;
            let _ = draw.widget_button(r, &Text::literal(""), active, active && (lit || contains(r, mouse)));
            let _ = draw.gui_paint(&[GuiDraw::Sprite {
                sprite: (*sprite).into(),
                x: r[0] as i32 + 2,
                y: r[1] as i32 + 2,
                w: 16,
                h: 16,
                region: None,
                color: if active { WHITE } else { 0x80FF_FFFF },
                blend: Blend::Textured,
            }]);
            if lit {
                draw.fill([r[0] + 2.0, r[1] + r[3] - 3.0, r[2] - 4.0, 1.0], 0xFFFF_FF55);
            }
        }
        let p = l.preview;
        draw.text(&tr(host, "tex.in_game", "In game"), [p[0], p[1] - 10.0], GRAY, false);
        draw.fill(p, 0x8000_0000);
        outline(draw, p, 0xFF40_4040);
        let id = self.entry.id;
        let shown_image = if original { &self.base } else { &self.image };
        let get = |name: &str| if name == id { Some(shown_image.clone()) } else { working.shown(name) };
        let _ = draw.push_clip(p);
        paint_context(draw, &get, self.entry, p, now);
        let _ = draw.pop_clip();

        // --- al centro: ripristina, originale, la tela, salva.
        let reset = host.translate("controls.reset").unwrap_or_else(|| "Reset".into());
        button(draw, l.reset, &reset, mouse, self.image != self.base);
        let _ = draw.widget_button(l.original, &Text::literal(tr(host, "tex.original", "View original")), true, original || contains(l.original, mouse));
        self.paint_canvas(draw, &l, mouse, shown, original);
        button(draw, l.save, &tr(host, "tex.save", "Save to textures"), mouse, true);

        // --- a destra: i colori.
        self.paint_colors(host, draw, &l, mouse);

        // --- i suggerimenti.
        let tip = if let Some(i) = l.tools.iter().position(|r| contains(*r, mouse)) {
            Some(match BUTTONS[i].0 {
                Button::Tool(Tool::Brush) => tr(host, "tex.tool.brush", "Brush (B)"),
                Button::Tool(Tool::Eraser) => tr(host, "tex.tool.eraser", "Eraser (E, or right click)"),
                Button::Tool(Tool::Fill) => tr(host, "tex.tool.fill", "Fill (F)"),
                Button::Tool(Tool::Picker) => tr(host, "tex.tool.picker", "Color picker (I, or Ctrl+click)"),
                Button::Mirror => tr(host, "tex.tool.mirror", "Mirror left-right (M)"),
                Button::Grid => tr(host, "tex.tool.grid", "Grid (G)"),
                Button::Undo => tr(host, "tex.tool.undo", "Undo (Ctrl+Z)"),
                Button::Redo => tr(host, "tex.tool.redo", "Redo (Ctrl+Y)"),
            })
        } else if contains(l.canvas, mouse) && self.held.is_none() {
            None
        } else if contains(l.original, mouse) {
            Some(tr(host, "tex.original_tip", "Hold to see the texture you started from"))
        } else {
            None
        };
        if let Some(tip) = tip {
            let _ = draw.gui_tooltip(&[Text::literal(tip)], mouse);
        }
    }

    fn paint_canvas(&self, draw: &mut dyn DrawContext, l: &EdLayout, mouse: [f32; 2], shown: f32, original: bool) {
        let c = l.canvas;
        draw.fill(c, fade(0xFF14_1414, shown));
        let _ = draw.push_clip(c);
        let o = Self::origin(c, self.center, self.cell);
        let image = if original { &self.base } else { &self.image };
        let (w, h) = (image.w, image.h);
        // Scacchiera sotto i pixel trasparenti (ogni pixel trasparente meta' chiaro e meta' scuro).
        let mut ops = vec![
            GuiDraw::Push(vec![mod_api::client::hud_layout::PoseOp::Translate(o[0], o[1]), mod_api::client::hud_layout::PoseOp::Scale(self.cell, self.cell)]),
            GuiDraw::Fill { x0: 0, y0: 0, x1: w as i32, y1: h as i32, color: 0xFF3A_3A3A },
        ];
        for y in 0..h {
            for x in 0..w {
                if (x + y) % 2 == 0 && image.get(x, y) >> 24 == 0 {
                    ops.push(GuiDraw::Fill { x0: x as i32, y0: y as i32, x1: x as i32 + 1, y1: y as i32 + 1, color: 0xFF4C_4C4C });
                }
            }
        }
        ops.push(GuiDraw::Pop);
        let _ = draw.gui_paint(&ops);
        paint_image(draw, image, o, self.cell, 1.0);
        // La griglia, quando i pixel sono abbastanza grandi.
        if self.grid && self.cell >= 5.0 {
            let line_color = 0x30FF_FFFF;
            for x in 0..=w {
                draw.fill([o[0] + x as f32 * self.cell, o[1], 1.0, h as f32 * self.cell], line_color);
            }
            for y in 0..=h {
                draw.fill([o[0], o[1] + y as f32 * self.cell, w as f32 * self.cell, 1.0], line_color);
            }
        }
        // Lo specchio: la linea in mezzo.
        if self.mirror {
            draw.fill([o[0] + w as f32 * self.cell / 2.0 - 0.5, o[1] - 4.0, 1.0, h as f32 * self.cell + 8.0], 0xC0FF_FF55);
        }
        if let Some((x, y)) = self.cell_at(c, mouse) {
            let mut cells = vec![x];
            if self.mirror {
                cells.push(w - 1 - x);
            }
            for cx in cells {
                let r = [o[0] + cx as f32 * self.cell, o[1] + y as f32 * self.cell, self.cell, self.cell];
                if self.tool == Tool::Brush && self.cell >= 3.0 {
                    draw.fill(r, fade(self.color, 0.55));
                }
                outline(draw, r, 0xE0FF_FFFF);
            }
        }
        let _ = draw.pop_clip();
        outline(draw, c, fade(0xFF60_6060, shown));
        // Grandezza e zoom, in basso a destra della tela.
        let info = format!("{}x{}  {}%", w, h, (self.cell * 100.0).round());
        let tw = draw.text_width(&info);
        draw.text(&info, [c[0] + c[2] - tw - 3.0, c[1] + c[3] - 10.0], 0xA0FF_FFFF, false);
    }

    fn paint_colors(&self, host: &dyn ClientHost, draw: &mut dyn DrawContext, l: &EdLayout, mouse: [f32; 2]) {
        draw.fill(l.panel, 0x9000_0000);
        outline(draw, l.panel, 0xFF40_4040);
        // Quadrato: saturazione da sinistra a destra, luminosita' dall'alto in basso.
        let sq = l.square;
        let columns = 40;
        let col_w = sq[2] / columns as f32;
        for k in 0..columns {
            let s = k as f32 / (columns - 1) as f32;
            draw.fill_gradient([sq[0] + k as f32 * col_w, sq[1], col_w + 0.5, sq[3]], hsv(self.hue, s, 1.0), 0xFF00_0000);
        }
        outline(draw, sq, 0xFFA0_A0A0);
        let marker = [sq[0] + self.sat * sq[2] - 2.0, sq[1] + (1.0 - self.val) * sq[3] - 2.0, 4.0, 4.0];
        outline(draw, marker, if self.val > 0.5 { 0xFF00_0000 } else { WHITE });
        // Tonalita'.
        let hb = l.hue;
        for k in 0..6 {
            let y0 = hb[1] + hb[3] * k as f32 / 6.0;
            let y1 = hb[1] + hb[3] * (k + 1) as f32 / 6.0;
            draw.fill_gradient([hb[0], y0, hb[2], y1 - y0], hsv(k as f32 * 60.0, 1.0, 1.0), hsv((k + 1) as f32 * 60.0, 1.0, 1.0));
        }
        outline(draw, hb, 0xFFA0_A0A0);
        let hy = hb[1] + self.hue / 360.0 * hb[3];
        draw.fill([hb[0] - 2.0, hy - 1.0, hb[2] + 4.0, 1.0], WHITE);
        draw.fill([hb[0] - 2.0, hy + 1.0, hb[2] + 4.0, 1.0], 0xFF00_0000);
        // Opacita': scacchiera e poi il colore da trasparente a pieno.
        let al = l.alpha;
        for k in 0..(al[2] / 3.0) as usize {
            let shade = if k % 2 == 0 { 0xFF55_5555 } else { 0xFF88_8888 };
            draw.fill([al[0] + k as f32 * 3.0, al[1], 3.0, al[3]], shade);
        }
        let solid = hsv(self.hue, self.sat, self.val) & 0x00FF_FFFF;
        let steps = 24;
        for k in 0..steps {
            let a = ((k as f32 + 0.5) / steps as f32 * 255.0) as u32;
            draw.fill([al[0] + al[2] * k as f32 / steps as f32, al[1], al[2] / steps as f32 + 0.5, al[3]], solid | (a << 24));
        }
        outline(draw, al, 0xFFA0_A0A0);
        let ax = al[0] + self.alpha * al[2];
        draw.fill([ax - 1.0, al[1] - 2.0, 2.0, al[3] + 4.0], WHITE);
        // I 16 colori di Minecraft e i recenti.
        for (rect, color) in l.swatches.iter().zip(PALETTE) {
            draw.fill(*rect, color);
            let edge = if self.tool == Tool::Brush && self.color == color {
                WHITE
            } else if contains(*rect, mouse) {
                0xFFC0_C0C0
            } else {
                0xFF00_0000
            };
            outline(draw, *rect, edge);
        }
        draw.text(&tr(host, "tex.recent", "Recent colors"), [l.recent[0][0], l.recent_y], GRAY, false);
        let colors = recent(host);
        for (i, rect) in l.recent.iter().enumerate() {
            match colors.get(i) {
                Some(&c) => {
                    draw.fill(*rect, c);
                    let edge = if contains(*rect, mouse) { 0xFFC0_C0C0 } else { 0xFF00_0000 };
                    outline(draw, *rect, edge);
                }
                None => outline(draw, *rect, 0xFF30_3030),
            }
        }
        // Il colore del pennello (o la gomma) e il suo codice.
        let ch = l.chosen;
        draw.fill(ch, 0xFF3A_3A3A);
        draw.fill([ch[0], ch[1], ch[2] / 2.0, ch[3] / 2.0], 0xFF4C_4C4C);
        draw.fill([ch[0] + ch[2] / 2.0, ch[1] + ch[3] / 2.0, ch[2] / 2.0, ch[3] / 2.0], 0xFF4C_4C4C);
        let label = match self.tool {
            Tool::Eraser => tr(host, "crosshair.eraser", "Eraser"),
            _ => {
                draw.fill(ch, self.color);
                let a = self.color >> 24;
                if a == 255 { format!("#{:06X}", self.color & 0xFF_FFFF) } else { format!("#{:06X} {}%", self.color & 0xFF_FFFF, a * 100 / 255) }
            }
        };
        outline(draw, ch, 0xFFA0_A0A0);
        draw.text(&label, [ch[0] + ch[2] + 5.0, ch[1] + 3.0], WHITE, false);
    }
}

// ============================================================================ l'editor della tonalita'

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Hue,
    Sat,
    Val,
}

pub struct TintEditor {
    pub entry: &'static Entry,
    tint: Tint,
    start: Tint,
    held: Option<Slider>,
    original: bool,
    confirm_back: Option<u64>,
}

struct TintLayout {
    back: [f32; 4],
    preview: [f32; 4],
    sliders: [[f32; 4]; 3],
    reset: [f32; 4],
    original: [f32; 4],
    save: [f32; 4],
}

fn tint_layout(size: [f32; 2]) -> TintLayout {
    let m = 8.0;
    let lw = if size[0] >= 400.0 { 100.0 } else { 80.0 };
    let cx0 = m + lw + 10.0;
    let cx1 = size[0] - m;
    let cw = cx1 - cx0;
    let bottom = size[1] - 26.0;
    TintLayout {
        back: [m, 24.0, lw, 20.0],
        preview: [cx0, 24.0, cw, 90.0],
        sliders: std::array::from_fn(|k| [cx0, 132.0 + k as f32 * 26.0, cw, 8.0]),
        reset: [cx0, bottom, 70.0, 20.0],
        original: [cx1 - 86.0, bottom, 86.0, 20.0],
        save: [(cx0 + cw / 2.0 - 60.0).floor(), bottom, 120.0, 20.0],
    }
}

impl TintEditor {
    pub fn new(entry: &'static Entry, tint: Tint, _now: u64) -> TintEditor {
        TintEditor { entry, tint, start: tint, held: None, original: false, confirm_back: None }
    }

    /// Il colore che rappresenta il gruppo: il piu' vivace (saturazione x luminosita') dei suoi sprite.
    fn sample(&self) -> u32 {
        let vivid = |p: &u32| {
            let (_, s, v) = to_hsv(*p);
            (s * v * 1000.0) as i32
        };
        self.entry
            .members
            .iter()
            .filter_map(|n| textures::default_image(n))
            .flat_map(|i| i.px.iter().copied())
            .filter(|p| p >> 24 != 0)
            .max_by_key(vivid)
            .unwrap_or(0xFF55_55FF)
    }

    fn set_from(&mut self, which: Slider, track: [f32; 4], x: f32) {
        let t = ((x - track[0]) / track[2]).clamp(0.0, 1.0);
        match which {
            Slider::Hue => {
                let h = t * 360.0 - 180.0;
                self.tint.hue = if h.abs() < 5.0 { 0.0 } else { h };
            }
            Slider::Sat => {
                let v = t * 2.0;
                self.tint.sat = if (v - 1.0).abs() < 0.04 { 1.0 } else { v };
            }
            Slider::Val => {
                let v = t * 2.0;
                self.tint.val = if (v - 1.0).abs() < 0.04 { 1.0 } else { v };
            }
        }
    }

    fn back(&mut self, now: u64) -> Action {
        let confirmed = self.confirm_back.is_some_and(|at| now.saturating_sub(at) < 3000);
        if self.tint == self.start || confirmed {
            Action::Back
        } else {
            self.confirm_back = Some(now);
            Action::None
        }
    }

    pub fn mouse_pressed(&mut self, host: &dyn ClientHost, mouse: [f32; 2], button: i32, size: [f32; 2], now: u64) -> Action {
        let l = tint_layout(size);
        for (k, which) in [Slider::Hue, Slider::Sat, Slider::Val].into_iter().enumerate() {
            let t = l.sliders[k];
            if contains([t[0] - 3.0, t[1] - 4.0, t[2] + 6.0, t[3] + 8.0], mouse) {
                if button == 1 {
                    // Destro: quel cursore torna com'era.
                    match which {
                        Slider::Hue => self.tint.hue = 0.0,
                        Slider::Sat => self.tint.sat = 1.0,
                        Slider::Val => self.tint.val = 1.0,
                    }
                    menu::click_sound(host);
                } else if button == 0 {
                    self.held = Some(which);
                    self.set_from(which, t, mouse[0]);
                }
                return Action::None;
            }
        }
        if button != 0 {
            return Action::None;
        }
        if contains(l.back, mouse) {
            menu::click_sound(host);
            return self.back(now);
        } else if contains(l.reset, mouse) && !self.tint.is_none() {
            menu::click_sound(host);
            self.tint = Tint::NONE;
        } else if contains(l.original, mouse) {
            menu::click_sound(host);
            self.original = true;
        } else if contains(l.save, mouse) {
            menu::click_sound(host);
            return Action::SaveTint(self.tint);
        }
        Action::None
    }

    pub fn mouse_dragged(&mut self, mouse: [f32; 2], size: [f32; 2]) {
        let l = tint_layout(size);
        if let Some(which) = self.held {
            let k = which as usize;
            self.set_from(which, l.sliders[k], mouse[0]);
        }
    }

    pub fn mouse_released(&mut self, mouse: [f32; 2], size: [f32; 2]) {
        self.mouse_dragged(mouse, size);
        self.held = None;
        self.original = false;
    }

    pub fn key(&mut self, _host: &dyn ClientHost, key: &str, now: u64) -> Option<Action> {
        match key {
            "key.keyboard.escape" => Some(self.back(now)),
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => Some(Action::SaveTint(self.tint)),
            _ => None,
        }
    }

    pub fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, working: &Set, mouse: [f32; 2], now: u64, opened: u64) {
        let l = tint_layout(draw.size());
        let shown = ease(now, opened, 240.0);
        if self.confirm_back.is_some_and(|at| now.saturating_sub(at) < 3000) {
            button_colored(draw, l.back, &tr(host, "tex.discard", "Discard changes?"), "#FF5555", mouse, true);
        } else {
            button(draw, l.back, &format!("< {}", tr(host, "tex.back", "Back to textures")), mouse, true);
        }
        let hint = tr(host, "tex.tint_hint", "Only the color of these textures can change.");
        text_wrapped(draw, &hint, [l.back[0], l.back[1] + 30.0], l.back[2], GRAY);

        // --- l'anteprima animata.
        let p = l.preview;
        draw.fill(p, fade(0x8000_0000, shown));
        outline(draw, p, 0xFF40_4040);
        let tint = if self.original { Tint::NONE } else { self.tint };
        let mut set = working.clone();
        set.set_tint(self.entry.id, tint);
        let get = |name: &str| set.shown(name);
        let _ = draw.push_clip(p);
        if self.entry.group == Group::Air {
            // Le tre bolle grandi e, sotto, la fila dell'HUD che si svuota (con la bolla che scoppia).
            for (k, name) in self.entry.members.iter().enumerate() {
                if let Some(image) = get(name) {
                    paint_image(draw, &image, [(p[0] + p[2] / 2.0 - 52.0 + k as f32 * 38.0).floor(), p[1] + 8.0], 3.0, 1.0);
                }
            }
            let t = now % 7000;
            let left = 10 - (t / 500).min(10) as usize;
            let popping = t % 500 < 250 && left < 10;
            let x0 = (p[0] + (p[2] - 160.0) / 2.0).floor();
            for i in 0..10 {
                // Nel gioco le bolle si tolgono da destra.
                let slot = 9 - i;
                let name = if i < left {
                    "air"
                } else if i == left && popping {
                    "air_bursting"
                } else {
                    "air_empty"
                };
                if let Some(image) = get(name) {
                    paint_image(draw, &image, [x0 + slot as f32 * 16.0, p[1] + 56.0], 2.0, 1.0);
                }
            }
        } else {
            let scale = ((p[2] - 12.0) / 182.0).min(2.0);
            let x0 = p[0] + (p[2] - 182.0 * scale) / 2.0;
            let fill = ((now % 5000) as f32 / 5000.0 * 1.3).min(1.0);
            for (row, amount) in [(0.0, fill), (1.0, 1.0)] {
                let y = p[1] + 26.0 + row * 34.0;
                if let Some(back) = get("experience_bar_background") {
                    paint_image(draw, &back, [x0, y], scale, 1.0);
                }
                if let Some(mut front) = get("experience_bar_progress") {
                    let cut = (front.w as f32 * amount) as usize;
                    for (i, px) in front.px.iter_mut().enumerate() {
                        if i % front.w >= cut {
                            *px = 0;
                        }
                    }
                    paint_image(draw, &front, [x0, y], scale, 1.0);
                }
            }
            text_centered(draw, "30", p[0] + p[2] / 2.0, p[1] + 13.0, 0xFF80_FF20);
        }
        let _ = draw.pop_clip();

        // --- i tre cursori.
        let sample = self.sample();
        let labels = [
            format!("{}: {:+.0}\u{00B0}", tr(host, "tex.hue", "Hue"), self.tint.hue),
            format!("{}: {:.0}%", tr(host, "tex.saturation", "Saturation"), self.tint.sat * 100.0),
            format!("{}: {:.0}%", tr(host, "tex.brightness", "Brightness"), self.tint.val * 100.0),
        ];
        for (k, which) in [Slider::Hue, Slider::Sat, Slider::Val].into_iter().enumerate() {
            let t = l.sliders[k];
            draw.text(&labels[k], [t[0], t[1] - 11.0], WHITE, true);
            let columns = 60;
            for c in 0..columns {
                let f = (c as f32 + 0.5) / columns as f32;
                let probe = match which {
                    Slider::Hue => Tint { hue: f * 360.0 - 180.0, ..self.tint },
                    Slider::Sat => Tint { sat: f * 2.0, ..self.tint },
                    Slider::Val => Tint { val: f * 2.0, ..self.tint },
                };
                // `apply` non tocca nulla con la tinta "nessuna": la forziamo con un passo minimo.
                let color = if probe.is_none() { sample } else { probe.apply(sample) };
                draw.fill([t[0] + t[2] * c as f32 / columns as f32, t[1], t[2] / columns as f32 + 0.5, t[3]], color);
            }
            outline(draw, t, 0xFFA0_A0A0);
            // Il segno del "com'era" in mezzo, e la maniglia.
            draw.fill([t[0] + t[2] / 2.0 - 0.5, t[1] + t[3], 1.0, 3.0], 0xFFA0_A0A0);
            let f = match which {
                Slider::Hue => (self.tint.hue + 180.0) / 360.0,
                Slider::Sat => self.tint.sat / 2.0,
                Slider::Val => self.tint.val / 2.0,
            };
            let hx = (t[0] + f * t[2]).round();
            let lit = self.held == Some(which) || contains([t[0] - 3.0, t[1] - 4.0, t[2] + 6.0, t[3] + 8.0], mouse);
            draw.fill([hx - 3.0, t[1] - 3.0, 6.0, t[3] + 6.0], 0xFF00_0000);
            draw.fill([hx - 2.0, t[1] - 2.0, 4.0, t[3] + 4.0], if lit { WHITE } else { 0xFFC6_C6C6 });
        }

        let reset = host.translate("controls.reset").unwrap_or_else(|| "Reset".into());
        button(draw, l.reset, &reset, mouse, !self.tint.is_none());
        let _ = draw.widget_button(l.original, &Text::literal(tr(host, "tex.original", "View original")), true, self.original || contains(l.original, mouse));
        button(draw, l.save, &tr(host, "tex.save", "Save to textures"), mouse, true);
        if l.sliders.iter().any(|t| contains([t[0] - 3.0, t[1] - 4.0, t[2] + 6.0, t[3] + 8.0], mouse)) && self.held.is_none() {
            let _ = draw.gui_tooltip(&[Text::literal(tr(host, "tex.slider_tip", "Right click: back to default"))], mouse);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn famiglie() {
        assert_eq!(family("heart/poisoned_half"), ["heart/poisoned_full", "heart/poisoned_half", "heart/container"]);
        assert_eq!(family("heart/container"), ["heart/full", "heart/half", "heart/container"]);
        assert_eq!(family("heart/container_hardcore")[0], "heart/hardcore_full");
        assert_eq!(family("food_empty_hunger"), ["food_full_hunger", "food_half_hunger", "food_empty_hunger"]);
        assert_eq!(family("armor_half")[2], "armor_empty");
        for e in textures::ENTRIES.iter().filter(|e| matches!(e.group, Group::Hearts | Group::Hunger | Group::Armor)) {
            for name in family(e.id) {
                assert!(textures::default_image(&name).is_some(), "{} -> {name}", e.id);
            }
        }
    }

    #[test]
    fn linee_e_secchiello() {
        assert_eq!(line((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1), (3, 1)]);
        let mut image = Image { w: 3, h: 3, px: vec![0, 0, 1, 0, 1, 1, 1, 1, 0] };
        assert!(flood(&mut image, 0, 0, 7));
        assert_eq!(image.px, [7, 7, 1, 7, 1, 1, 1, 1, 0]);
        assert!(!flood(&mut image, 0, 0, 7));
    }

    #[test]
    fn impaginazione_editor() {
        for size in [[427.0, 240.0], [320.0, 240.0], [480.0, 270.0]] {
            let l = ed_layout(size);
            assert!(l.canvas[2] > 60.0, "{size:?}");
            assert!(l.canvas[0] + l.canvas[2] < l.square[0], "{size:?}");
            assert!(l.chosen[1] + l.chosen[3] < size[1], "{size:?}");
            assert!(l.preview[1] + l.preview[3] < size[1], "{size:?}");
        }
    }
}
