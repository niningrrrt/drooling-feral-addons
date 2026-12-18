//! L'**editor delle elytra** (quarto tasto nel menu di pausa, quello con le elytra).
//!
//! - A sinistra il tuo personaggio con le ali, che gira da solo (trascini = lo giri tu);
//!   "In volo" apre le ali e le fa battere.
//! - Al centro la "rete" dell'ala (come nella texture: fuori, dentro, bordi, sopra e sotto):
//!   pennello, gomma (= buco: cambia la forma), secchiello, contagocce, annulla/ripeti.
//!   "Ali uguali" spento = l'ala destra si disegna a parte.
//! - A destra: "Disegna" (16 colori + tinta, saturazione, luminosita') o "Ricolora" (tre cursori
//!   sull'ala vanilla: per chi non vuole disegnare), l'effetto animato, la luce propria e 3 preset
//!   (clic = carica, Shift+clic = salva).
//! - In basso: Reset (elytra vanilla), Annulla (ESC) e Applica (lo vedono tutti).

use std::sync::Mutex;

use mod_api::client::hud_layout::Blend;
use mod_api::*;

use crate::crosshair::{PALETTE, hsv, to_hsv};
use crate::elytra::{self, Design, Effect, NET_FACES, NET_H, NET_W};
use crate::elytra_render as render;
use crate::menu::{self, contains};
use crate::texscreen::{button, outline, text_centered};
use crate::ui::{GRAY, WHITE, tr};
use crate::MOD_ID;

const SHIFT: u32 = 1;
const CTRL: u32 = 2;
const UNDO: usize = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Brush,
    Eraser,
    Fill,
    Picker,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Draw,
    Recolor,
}

/// Cosa sta trascinando il mouse.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Held {
    Canvas,
    Slider(usize),
    Preview { from_x: f32, from_yaw: f32 },
}

/// Cosa fare al prossimo tick (gli hook del mouse non possono mandare pacchetti).
#[derive(Clone, Debug)]
enum Pending {
    Apply(Option<Design>),
}

struct Editor {
    design: Design,
    /// L'ala vanilla (o del resource pack), base per "Ricolora" e "Reset".
    base: Vec<u32>,
    tool: Tool,
    mode: Mode,
    right: bool,
    color: u32,
    /// Tinta (0-360), saturazione e luminosita' (0-1) del colore scelto.
    hsv: [f32; 3],
    /// I cursori di "Ricolora": tinta, intensita', luminosita'.
    recolor: [f32; 3],
    undo: Vec<Design>,
    redo: Vec<Design>,
    held: Option<Held>,
    last_cell: Option<(usize, usize)>,
    flying: bool,
    angles: [f32; 3],
    yaw: f32,
    spin: bool,
    last_frame: u64,
    opened: u64,
    message: Option<(String, u64)>,
}

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.lock().ok()?.as_mut().map(f)
}

/// Si apre l'editor: parte dal tuo disegno (se ne hai uno) o dall'ala vanilla.
pub fn start(host: &dyn ClientHost, now: u64) {
    let base = elytra::vanilla(host);
    let design = render::own_design().unwrap_or_else(|| Design::new(base.clone()));
    let color = 0xFFB0_3A2E;
    let (h, s, v) = to_hsv(color);
    render::set_draft(Some((design.clone(), REST)));
    if let Ok(mut e) = EDITOR.lock() {
        *e = Some(Editor {
            design,
            base,
            tool: Tool::Brush,
            mode: Mode::Draw,
            right: false,
            color,
            hsv: [h, s, v],
            recolor: [270.0, 0.6, 1.0],
            undo: Vec::new(),
            redo: Vec::new(),
            held: None,
            last_cell: None,
            flying: false,
            angles: REST,
            yaw: 160.0,
            spin: true,
            last_frame: now,
            opened: now,
            message: None,
        });
    }
}

/// Si chiude (Applica, Annulla o ESC): l'anteprima addosso sparisce.
fn close() {
    render::set_draft(None);
    if let Ok(mut e) = EDITOR.lock() {
        *e = None;
    }
    menu::request(menu::Want::BackToPause);
}

/// Inizio di ogni tick: manda al server quello che "Applica"/"Reset" hanno chiesto.
pub fn tick(host: &mut dyn ClientHost) {
    let pending = PENDING.lock().ok().and_then(|mut p| p.take());
    if let Some(Pending::Apply(design)) = pending {
        let sent = elytra::send_design(host, design.as_ref());
        // Anche se il server non ha la mod, tu le vedi lo stesso.
        render::set_own(design);
        let key = if sent { "elytra.applied" } else { "elytra.applied_local" };
        let text = if sent { "Elytra applied: everyone with the mod sees them" } else { "Elytra applied (only you see them: the server lacks the mod)" };
        let line = tr(host, key, text);
        let _ = host.chat_line(Text::literal(line));
    }
}

// ============================================================================ impaginazione

const REST: [f32; 3] = [std::f32::consts::PI / 12.0, 0.0, -std::f32::consts::PI / 12.0];

struct Layout {
    preview: [f32; 4],
    fly: [f32; 4],
    tools: [[f32; 4]; 6],
    canvas: [f32; 4],
    cell: f32,
    wing_left: [f32; 4],
    wing_right: [f32; 4],
    same: [f32; 4],
    mode_draw: [f32; 4],
    mode_recolor: [f32; 4],
    swatches: [[f32; 4]; 16],
    chosen: [f32; 4],
    sliders: [[f32; 4]; 3],
    effect: [f32; 4],
    glow: [f32; 4],
    presets: [[f32; 4]; 3],
    reset: [f32; 4],
    cancel: [f32; 4],
    apply: [f32; 4],
}

fn layout(size: [f32; 2]) -> Layout {
    let [w, h] = size;
    let m = 6.0;
    let top = 20.0;
    let lw = 110.0;
    let rw = 118.0;
    let bottom = h - 24.0;
    let preview = [m, top, lw, bottom - top - 24.0];
    let fly = [m, bottom - 22.0, lw, 18.0];
    let cx0 = m + lw + 8.0;
    let cx1 = w - m - rw - 8.0;
    let tools = std::array::from_fn(|i| [cx0 + i as f32 * 22.0, top, 20.0, 20.0]);
    let area_top = top + 26.0;
    let area_bottom = bottom - 26.0;
    let cell = ((cx1 - cx0) / NET_W as f32).min((area_bottom - area_top) / NET_H as f32).floor().max(2.0);
    let cw = cell * NET_W as f32;
    let canvas = [(cx0 + (cx1 - cx0 - cw) / 2.0).floor(), area_top, cw, cell * NET_H as f32];
    let wy = canvas[1] + canvas[3] + 6.0;
    let third = ((cx1 - cx0) - 8.0) / 3.0;
    let wing_left = [cx0, wy, third, 18.0];
    let wing_right = [cx0 + third + 4.0, wy, third, 18.0];
    let same = [cx0 + 2.0 * (third + 4.0), wy, third, 18.0];
    let rx = w - m - rw;
    let mode_draw = [rx, top, rw / 2.0 - 1.0, 18.0];
    let mode_recolor = [rx + rw / 2.0 + 1.0, top, rw / 2.0 - 1.0, 18.0];
    let swatches = std::array::from_fn(|i| [rx + (i % 8) as f32 * 14.75, top + 22.0 + (i / 8) as f32 * 14.0, 13.0, 13.0]);
    let chosen = [rx, top + 52.0, 18.0, 18.0];
    let sliders = std::array::from_fn(|i| [rx, top + 76.0 + i as f32 * 12.0, rw, 8.0]);
    let effect = [rx, top + 114.0, rw, 18.0];
    let glow = [rx, top + 134.0, rw, 18.0];
    let presets = std::array::from_fn(|i| [rx + 40.0 + i as f32 * 26.0, top + 156.0, 24.0, 18.0]);
    let reset = [m, h - 22.0, 70.0, 20.0];
    let apply = [w - m - 80.0, h - 22.0, 80.0, 20.0];
    let cancel = [w - m - 164.0, h - 22.0, 80.0, 20.0];
    Layout {
        preview,
        fly,
        tools,
        canvas,
        cell,
        wing_left,
        wing_right,
        same,
        mode_draw,
        mode_recolor,
        swatches,
        chosen,
        sliders,
        effect,
        glow,
        presets,
        reset,
        cancel,
        apply,
    }
}

const TOOL_ICONS: [&str; 6] = ["dfh_addons/brush", "dfh_addons/eraser", "dfh_addons/fill", "dfh_addons/picker", "dfh_addons/undo", "dfh_addons/redo"];
const TOOLS: [Tool; 4] = [Tool::Brush, Tool::Eraser, Tool::Fill, Tool::Picker];

// ============================================================================ modifiche

impl Editor {
    fn pixels(&self) -> &[u32] {
        self.design.wing(self.right)
    }

    fn pixels_mut(&mut self) -> &mut Vec<u32> {
        match (&mut self.design.right, self.right) {
            (Some(r), true) => r,
            _ => &mut self.design.left,
        }
    }

    /// Prima di ogni modifica: una copia per "annulla".
    fn snapshot(&mut self) {
        self.undo.push(self.design.clone());
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn changed(&self) {
        render::set_draft(Some((self.design.clone(), self.angles)));
    }

    fn set_cell(&mut self, x: usize, y: usize, color: u32) {
        if x < NET_W && y < NET_H && elytra::used(x, y) {
            self.pixels_mut()[y * NET_W + x] = color;
        }
    }

    /// Il secchiello: riempie i texel vicini dello stesso colore, dentro la stessa faccia.
    fn fill(&mut self, x: usize, y: usize, color: u32) {
        let Some(face) = NET_FACES.iter().map(|f| f.0).find(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]) else {
            return;
        };
        let from = elytra::solid(self.pixels()[y * NET_W + x]);
        if from == elytra::solid(color) {
            return;
        }
        let mut stack = vec![(x, y)];
        while let Some((x, y)) = stack.pop() {
            if elytra::solid(self.pixels()[y * NET_W + x]) != from {
                continue;
            }
            self.set_cell(x, y, color);
            let [fx, fy, fw, fh] = face;
            if x > fx {
                stack.push((x - 1, y));
            }
            if x + 1 < fx + fw {
                stack.push((x + 1, y));
            }
            if y > fy {
                stack.push((x, y - 1));
            }
            if y + 1 < fy + fh {
                stack.push((x, y + 1));
            }
        }
    }

    /// Un clic o un trascinamento sulla tela, alla casella (x, y).
    fn paint(&mut self, x: usize, y: usize) {
        match self.tool {
            Tool::Brush | Tool::Eraser => {
                let color = if self.tool == Tool::Brush { self.color } else { 0 };
                // Dal punto di prima a questo, senza buchi anche se il mouse corre.
                let (fx, fy) = self.last_cell.unwrap_or((x, y));
                let steps = (x as i32 - fx as i32).abs().max((y as i32 - fy as i32).abs()).max(1);
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let cx = (fx as f32 + (x as f32 - fx as f32) * t).round() as usize;
                    let cy = (fy as f32 + (y as f32 - fy as f32) * t).round() as usize;
                    self.set_cell(cx, cy, color);
                }
            }
            Tool::Fill => self.fill(x, y, self.color),
            Tool::Picker => {
                let c = self.pixels()[y * NET_W + x];
                if elytra::solid(c) != 0 {
                    self.pick(c);
                }
                self.tool = Tool::Brush;
            }
        }
        self.last_cell = Some((x, y));
        self.changed();
    }

    fn pick(&mut self, color: u32) {
        self.color = color | 0xFF00_0000;
        let (h, s, v) = to_hsv(color);
        self.hsv = [h, s, v];
    }

    /// "Ricolora": l'ala vanilla con tinta, intensita' e luminosita' dei cursori (le ombre restano).
    fn apply_recolor(&mut self) {
        let [hue, amount, light] = self.recolor;
        let left: Vec<u32> = self
            .base
            .iter()
            .map(|&c| {
                if elytra::solid(c) == 0 {
                    return 0;
                }
                let (_, _, v) = to_hsv(c);
                hsv(hue, amount, (v * light).clamp(0.0, 1.0)) | 0xFF00_0000
            })
            .collect();
        self.design.left = left;
        self.design.right = None;
        self.changed();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.design, prev));
            self.changed();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.design, next));
            self.changed();
        }
    }

    fn say(&mut self, text: String, now: u64) {
        self.message = Some((text, now));
    }
}

fn cell_at(l: &Layout, p: [f32; 2]) -> Option<(usize, usize)> {
    if !contains(l.canvas, p) {
        return None;
    }
    let x = ((p[0] - l.canvas[0]) / l.cell) as usize;
    let y = ((p[1] - l.canvas[1]) / l.cell) as usize;
    (x < NET_W && y < NET_H).then_some((x, y))
}

fn slider_value(rect: [f32; 4], mouse: [f32; 2]) -> f32 {
    ((mouse[0] - rect[0]) / rect[2]).clamp(0.0, 1.0)
}

// ============================================================================ preset

fn preset_path(host: &dyn ClientHost, i: usize) -> std::path::PathBuf {
    host.instance_dir().join("config").join(MOD_ID).join("elytra_presets").join(format!("{}.bin", i + 1))
}

// ============================================================================ input

pub fn mouse_pressed(host: &dyn ClientHost, mouse: [f32; 2], button: i32, modifiers: u32, size: [f32; 2]) {
    let l = layout(size);
    let now = host.millis();
    let mut click = false;
    let mut pending = None;
    let mut back = false;
    with(|e| {
        if button == 0 && contains(l.preview, mouse) {
            e.held = Some(Held::Preview { from_x: mouse[0], from_yaw: e.yaw });
            e.spin = false;
            return;
        }
        if let Some((x, y)) = cell_at(&l, mouse) {
            if !elytra::used(x, y) {
                return;
            }
            e.snapshot();
            let tool = e.tool;
            // Destro = gomma, centrale = contagocce, a qualsiasi strumento.
            if button == 1 {
                e.tool = Tool::Eraser;
            } else if button == 2 {
                e.tool = Tool::Picker;
            }
            e.last_cell = None;
            e.paint(x, y);
            if button != 0 && e.tool != Tool::Brush {
                e.tool = tool;
            }
            e.held = Some(Held::Canvas);
            return;
        }
        if button != 0 {
            if button == 1 && contains(l.effect, mouse) {
                let i = Effect::ALL.iter().position(|&f| f == e.design.effect).unwrap_or(0);
                e.snapshot();
                e.design.effect = Effect::ALL[(i + Effect::ALL.len() - 1) % Effect::ALL.len()];
                e.changed();
                click = true;
            }
            return;
        }
        for (i, r) in l.tools.iter().enumerate() {
            if contains(*r, mouse) {
                match i {
                    0..=3 => e.tool = TOOLS[i],
                    4 => e.undo(),
                    _ => e.redo(),
                }
                click = true;
                return;
            }
        }
        if contains(l.fly, mouse) {
            e.flying = !e.flying;
            click = true;
        } else if contains(l.wing_left, mouse) {
            e.right = false;
            click = true;
        } else if contains(l.wing_right, mouse) {
            // Con le ali uguali la destra e' lo specchio: si separano al primo clic su "Destra".
            if e.design.right.is_none() {
                e.snapshot();
                e.design.right = Some(e.design.left.clone());
            }
            e.right = true;
            click = true;
        } else if contains(l.same, mouse) {
            e.snapshot();
            if e.design.right.is_some() {
                e.design.right = None;
                e.right = false;
            } else {
                e.design.right = Some(e.design.left.clone());
            }
            e.changed();
            click = true;
        } else if contains(l.mode_draw, mouse) {
            e.mode = Mode::Draw;
            click = true;
        } else if contains(l.mode_recolor, mouse) {
            e.mode = Mode::Recolor;
            e.snapshot();
            e.apply_recolor();
            click = true;
        } else if contains(l.effect, mouse) {
            let i = Effect::ALL.iter().position(|&f| f == e.design.effect).unwrap_or(0);
            e.snapshot();
            e.design.effect = Effect::ALL[(i + 1) % Effect::ALL.len()];
            e.changed();
            click = true;
        } else if contains(l.glow, mouse) {
            e.snapshot();
            e.design.glow = !e.design.glow;
            e.changed();
            click = true;
        } else if contains(l.reset, mouse) {
            e.snapshot();
            e.design = Design::new(e.base.clone());
            e.right = false;
            e.changed();
            click = true;
        } else if contains(l.cancel, mouse) {
            back = true;
            click = true;
        } else if contains(l.apply, mouse) {
            // Uguale alla vanilla (senza effetti) = nessun disegno: il server se lo scorda.
            let plain = e.design == Design::new(e.base.clone());
            pending = Some(Pending::Apply(if plain { None } else { Some(e.design.clone()) }));
            back = true;
            click = true;
        } else if let Some(i) = l.presets.iter().position(|r| contains(*r, mouse)) {
            let path = preset_path(host, i);
            if modifiers & SHIFT != 0 {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let ok = std::fs::write(&path, e.design.encode()).is_ok();
                let text = if ok { format!("{} {}", tr(host, "elytra.preset_saved", "Saved in preset"), i + 1) } else { String::from("!") };
                e.say(text, now);
            } else if let Some(d) = std::fs::read(&path).ok().and_then(|b| Design::decode(&b)) {
                e.snapshot();
                e.design = d;
                e.right = false;
                e.changed();
            } else {
                e.say(tr(host, "elytra.preset_empty", "Empty preset: Shift+click to save"), now);
            }
            click = true;
        } else if let Some(i) = l.swatches.iter().position(|r| contains(*r, mouse)) {
            if e.mode == Mode::Draw {
                e.pick(PALETTE[i]);
                if e.tool != Tool::Fill {
                    e.tool = Tool::Brush;
                }
                click = true;
            }
        } else if let Some(i) = l.sliders.iter().position(|r| contains(*r, mouse)) {
            if e.mode == Mode::Recolor {
                e.snapshot();
            }
            e.held = Some(Held::Slider(i));
            slide(e, i, slider_value(l.sliders[i], mouse));
        }
    });
    if let Some(p) = pending {
        if let Ok(mut slot) = PENDING.lock() {
            *slot = Some(p);
        }
    }
    if click {
        menu::click_sound(host);
    }
    if back {
        close();
    }
}

/// Un cursore spostato a `v` (0-1).
fn slide(e: &mut Editor, i: usize, v: f32) {
    match e.mode {
        Mode::Draw => {
            match i {
                0 => e.hsv[0] = v * 360.0,
                1 => e.hsv[1] = v,
                _ => e.hsv[2] = v,
            }
            e.color = hsv(e.hsv[0], e.hsv[1], e.hsv[2]) | 0xFF00_0000;
        }
        Mode::Recolor => {
            match i {
                0 => e.recolor[0] = v * 360.0,
                1 => e.recolor[1] = v,
                _ => e.recolor[2] = 0.3 + v * 1.4,
            }
            e.apply_recolor();
        }
    }
}

pub fn mouse_dragged(_host: &dyn ClientHost, mouse: [f32; 2], size: [f32; 2]) {
    let l = layout(size);
    with(|e| match e.held {
        Some(Held::Canvas) => {
            if matches!(e.tool, Tool::Brush | Tool::Eraser) {
                let x = (((mouse[0] - l.canvas[0]) / l.cell).max(0.0) as usize).min(NET_W - 1);
                let y = (((mouse[1] - l.canvas[1]) / l.cell).max(0.0) as usize).min(NET_H - 1);
                e.paint(x, y);
            }
        }
        Some(Held::Slider(i)) => slide(e, i, slider_value(l.sliders[i], mouse)),
        Some(Held::Preview { from_x, from_yaw }) => e.yaw = from_yaw - (mouse[0] - from_x) * 1.5,
        None => {}
    });
}

pub fn mouse_released(_host: &dyn ClientHost) {
    with(|e| {
        // Dopo la gomma o il contagocce col destro/centrale si torna allo strumento di prima.
        e.held = None;
        e.last_cell = None;
    });
}

pub fn scrolled(amount: f64) {
    with(|e| {
        e.spin = false;
        e.yaw += amount as f32 * 15.0;
    });
}

/// ESC = annulla; Ctrl+Z / Ctrl+Y; B, E, G, I = strumenti; F = in volo.
pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    if key == "key.keyboard.escape" {
        menu::click_sound(host);
        close();
        return true;
    }
    with(|e| match (key, modifiers & CTRL != 0) {
        ("key.keyboard.z", true) => e.undo(),
        ("key.keyboard.y", true) => e.redo(),
        ("key.keyboard.b", false) => e.tool = Tool::Brush,
        ("key.keyboard.e", false) => e.tool = Tool::Eraser,
        ("key.keyboard.g", false) => e.tool = Tool::Fill,
        ("key.keyboard.i", false) => e.tool = Tool::Picker,
        ("key.keyboard.f", false) => e.flying = !e.flying,
        _ => {}
    });
    true
}

// ============================================================================ disegno

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let size = draw.size();
    let l = layout(size);
    let mouse = screen.mouse;
    let now = host.millis();
    let mut guard = match EDITOR.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(e) = guard.as_mut() else { return };
    let dt = (now.saturating_sub(e.last_frame).min(100)) as f32 / 1000.0;
    e.last_frame = now;

    // Sfondo scuro che entra sfumando.
    let fade_in = menu::ease(now, e.opened, 250.0);
    draw.fill([0.0, 0.0, size[0], size[1]], menu::fade(0xE010_1018, fade_in));
    text_centered(draw, &tr(host, "elytra.title", "Elytra Editor"), size[0] / 2.0, 6.0, WHITE);

    // --- anteprima: le ali si avvicinano dolcemente agli angoli voluti (in volo battono).
    let t = now as f32 / 1000.0;
    let target = if e.flying {
        [std::f32::consts::PI / 9.0, 0.0, -std::f32::consts::FRAC_PI_2 + 0.35 + 0.35 * (t * 5.0).sin()]
    } else {
        // Da fermo le ali "respirano" appena.
        [REST[0], REST[1], REST[2] + 0.03 * (t * 1.6).sin()]
    };
    let k = 1.0 - (-dt * 10.0).exp();
    for i in 0..3 {
        e.angles[i] += (target[i] - e.angles[i]) * k;
    }
    render::set_draft_angles(e.angles);
    if e.spin {
        e.yaw += dt * 25.0;
    }
    let p = l.preview;
    draw.fill(p, 0x8000_0000);
    outline(draw, p, 0x60FF_FFFF);
    if let Some(player) = host.local_player() {
        let scale = (p[3] / 2.9).min(p[2] / 1.6);
        let view = GuiEntityView::new([p[0], p[1], p[0] + p[2], p[1] + p[3]], scale, 0.0, GuiEntityLook::Turned { yaw: e.yaw, pitch: 0.0 });
        let _ = draw.entity(&GuiEntity::existing(player.entity()), view);
    }
    let fly_label = if e.flying { tr(host, "elytra.flying", "Flying") } else { tr(host, "elytra.standing", "Standing") };
    button(draw, l.fly, &fly_label, mouse, true);

    // --- strumenti
    for (i, r) in l.tools.iter().enumerate() {
        let lit = i < 4 && e.tool == TOOLS[i];
        let active = match i {
            4 => !e.undo.is_empty(),
            5 => !e.redo.is_empty(),
            _ => true,
        };
        let _ = draw.widget_button(*r, &Text::literal(""), active, active && (lit || contains(*r, mouse)));
        let _ = draw.gui_paint(&[GuiDraw::Sprite {
            sprite: TOOL_ICONS[i].into(),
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

    // --- la rete dell'ala
    let c = l.canvas;
    let cell = l.cell;
    draw.fill([c[0] - 2.0, c[1] - 2.0, c[2] + 4.0, c[3] + 4.0], 0xFF20_2028);
    let pixels = e.pixels().to_vec();
    for y in 0..NET_H {
        for x in 0..NET_W {
            if !elytra::used(x, y) {
                continue;
            }
            let r = [c[0] + x as f32 * cell, c[1] + y as f32 * cell, cell, cell];
            let col = elytra::solid(pixels[y * NET_W + x]);
            if col == 0 {
                // Buco: scacchiera.
                let light = (x + y) % 2 == 0;
                draw.fill(r, if light { 0xFF55_5560 } else { 0xFF40_4048 });
            } else {
                draw.fill(r, col);
            }
        }
    }
    for (rect, _, _) in NET_FACES {
        let r = [c[0] + rect[0] as f32 * cell, c[1] + rect[1] as f32 * cell, rect[2] as f32 * cell, rect[3] as f32 * cell];
        outline(draw, r, 0x70FF_FFFF);
    }
    let hover = cell_at(&l, mouse).filter(|&(x, y)| elytra::used(x, y));
    if let Some((x, y)) = hover {
        let r = [c[0] + x as f32 * cell, c[1] + y as f32 * cell, cell, cell];
        outline(draw, r, 0xFFFF_FFFF);
        if let Some((_, key, name)) = NET_FACES.iter().find(|(f, _, _)| x >= f[0] && x < f[0] + f[2] && y >= f[1] && y < f[1] + f[3]) {
            let label = tr(host, key, name);
            draw.text(&label, [c[0], c[1] - 10.0], GRAY, false);
        }
    }

    // --- ala sinistra / destra / uguali
    let mirror = e.design.right.is_none();
    let left_label = tr(host, "elytra.wing_left", "Left wing");
    let right_label = tr(host, "elytra.wing_right", "Right wing");
    let same_label = if mirror { tr(host, "elytra.same_on", "Same: ON") } else { tr(host, "elytra.same_off", "Same: OFF") };
    let _ = draw.widget_button(l.wing_left, &Text::literal(left_label), true, !e.right || contains(l.wing_left, mouse));
    let _ = draw.widget_button(l.wing_right, &Text::literal(right_label), true, (e.right && !mirror) || contains(l.wing_right, mouse));
    button(draw, l.same, &same_label, mouse, true);

    // --- pannello a destra
    let _ = draw.widget_button(l.mode_draw, &Text::literal(tr(host, "elytra.mode_draw", "Draw")), true, e.mode == Mode::Draw || contains(l.mode_draw, mouse));
    let _ = draw.widget_button(l.mode_recolor, &Text::literal(tr(host, "elytra.mode_recolor", "Recolor")), true, e.mode == Mode::Recolor || contains(l.mode_recolor, mouse));
    let values = match e.mode {
        Mode::Draw => {
            for (r, color) in l.swatches.iter().zip(PALETTE) {
                draw.fill(*r, color);
                if color == e.color {
                    outline(draw, *r, WHITE);
                }
            }
            draw.fill(l.chosen, e.color);
            outline(draw, l.chosen, WHITE);
            draw.text(&format!("#{:06X}", e.color & 0xFF_FFFF), [l.chosen[0] + 24.0, l.chosen[1] + 5.0], WHITE, true);
            [e.hsv[0] / 360.0, e.hsv[1], e.hsv[2]]
        }
        Mode::Recolor => {
            text_centered(draw, &tr(host, "elytra.recolor_hint", "Tint the vanilla elytra"), l.mode_draw[0] + 59.0, l.swatches[0][1] + 4.0, GRAY);
            let sample = hsv(e.recolor[0], e.recolor[1], (0.75 * e.recolor[2]).clamp(0.0, 1.0)) | 0xFF00_0000;
            draw.fill(l.chosen, sample);
            outline(draw, l.chosen, WHITE);
            [e.recolor[0] / 360.0, e.recolor[1], (e.recolor[2] - 0.3) / 1.4]
        }
    };
    for (i, r) in l.sliders.iter().enumerate() {
        // Il fondo del cursore: arcobaleno per la tinta, sfumatura per gli altri.
        let steps = 24;
        for s in 0..steps {
            let v = (s as f32 + 0.5) / steps as f32;
            let color = match i {
                0 => hsv(v * 360.0, 1.0, 1.0),
                1 => hsv(if e.mode == Mode::Draw { e.hsv[0] } else { e.recolor[0] }, v, 1.0),
                _ => hsv(if e.mode == Mode::Draw { e.hsv[0] } else { e.recolor[0] }, if e.mode == Mode::Draw { e.hsv[1] } else { e.recolor[1] }, v),
            } | 0xFF00_0000;
            let x0 = r[0] + r[2] * s as f32 / steps as f32;
            draw.fill([x0.floor(), r[1], (r[2] / steps as f32).ceil(), r[3]], color);
        }
        outline(draw, *r, 0x80FF_FFFF);
        let kx = (r[0] + r[2] * values[i]).round();
        draw.fill([kx - 1.0, r[1] - 2.0, 3.0, r[3] + 4.0], WHITE);
        draw.fill([kx, r[1] - 1.0, 1.0, r[3] + 2.0], 0xFF00_0000);
    }
    let (fx_key, fx_name) = e.design.effect.name();
    let effect_label = format!("{}: {}", tr(host, "elytra.effect", "Effect"), tr(host, fx_key, fx_name));
    button(draw, l.effect, &effect_label, mouse, true);
    let glow_label = if e.design.glow { tr(host, "elytra.glow_on", "Glow: ON") } else { tr(host, "elytra.glow_off", "Glow: OFF") };
    button(draw, l.glow, &glow_label, mouse, true);
    draw.text(&tr(host, "elytra.presets", "Presets"), [l.mode_draw[0], l.presets[0][1] + 5.0], GRAY, false);
    for (i, r) in l.presets.iter().enumerate() {
        button(draw, *r, &(i + 1).to_string(), mouse, true);
    }

    // --- in basso
    button(draw, l.reset, &tr(host, "elytra.reset", "Vanilla"), mouse, true);
    button(draw, l.cancel, &tr(host, "elytra.cancel", "Cancel"), mouse, true);
    button(draw, l.apply, &tr(host, "elytra.apply", "Apply"), mouse, true);

    // --- suggerimenti e messaggi
    if let Some((text, at)) = &e.message {
        let alpha = 1.0 - (now.saturating_sub(*at) as f32 / 2500.0);
        if alpha > 0.0 {
            text_centered(draw, text, size[0] / 2.0, size[1] - 38.0, menu::fade(0xFFFF_FF55, alpha));
        }
    }
    let tip = if l.presets.iter().any(|r| contains(*r, mouse)) {
        Some(tr(host, "elytra.preset_tip", "Click = load, Shift+click = save"))
    } else if contains(l.preview, mouse) {
        Some(tr(host, "elytra.preview_tip", "Drag or scroll to turn"))
    } else if contains(l.effect, mouse) {
        Some(tr(host, "elytra.effect_tip", "Click = next, right click = previous"))
    } else if hover.is_some() {
        Some(tr(host, "elytra.canvas_tip", "Left = paint, right = erase (hole), middle = pick color"))
    } else {
        None
    };
    if let Some(tip) = tip {
        let _ = draw.gui_tooltip(&[Text::literal(tip)], mouse);
    }
}
