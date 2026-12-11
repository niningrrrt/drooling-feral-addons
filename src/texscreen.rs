//! La schermata delle texture dell'HUD (tasto col cuore nel menu di pausa).
//!
//! Prima si sceglie COSA cambiare (caselle divise per categoria: cuori, fame, armatura, hotbar,
//! bolle, esperienza), poi si apre l'editor giusto (`texedit`): pixel per pixel, o solo il colore
//! per bolle e barra dell'esperienza. A destra: "Ripristina tutto", "Salva come preset" e i 3
//! preset (la X per cancellarne uno chiede conferma con un secondo clic).
//! Quello che fai resta in una copia (`working`) finche' non premi Fatto: allora la mod scrive il
//! resource pack e il gioco ricarica le risorse (vedi `textures.rs`).

use std::sync::Mutex;

use mod_api::client::hud_layout::{GuiDraw, PoseOp};
use mod_api::text::TextStyle;
use mod_api::*;

use crate::menu::{self, Want, contains, ease, fade};
use crate::texedit::{Action, PixelEditor, TintEditor};
use crate::textures::{self, ENTRIES, Entry, GROUPS, Group, Image, Kind, PRESETS, Set};
use crate::ui::{GOLD, GRAY, WHITE, tr};

enum View {
    Select,
    Pixels(PixelEditor),
    Tint(TintEditor),
}

#[derive(Clone, Copy, PartialEq)]
enum Confirm {
    ResetAll,
    Delete(usize),
}

/// Quanto dura una richiesta di conferma (secondo clic).
const CONFIRM_MS: u64 = 3000;

struct Screen {
    opened: u64,
    last_frame: u64,
    /// La copia su cui si lavora, e quella in uso nel gioco quando la schermata si e' aperta.
    working: Set,
    applied: Set,
    view: View,
    /// Quando e' cambiata la vista (per l'animazione di entrata).
    switched: u64,
    scroll: f32,
    scroll_target: f32,
    /// Trascinando la barra: dove l'hai presa, rispetto alla cima del cursore.
    bar_grab: Option<f32>,
    /// Da 0 a 1: quanto e' "sollevata" ogni casella sotto il mouse.
    hover: Vec<f32>,
    /// La casella appena salvata, che lampeggia.
    flash: Option<(usize, u64)>,
    confirm: Option<(Confirm, u64)>,
    toast: Option<(String, u64)>,
    presets: [Option<Set>; PRESETS],
}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

pub fn start(host: &dyn ClientHost, now: u64) {
    let applied = textures::current(host);
    let screen = Screen {
        opened: now,
        last_frame: now,
        working: applied.clone(),
        applied,
        view: View::Select,
        switched: now,
        scroll: 0.0,
        scroll_target: 0.0,
        bar_grab: None,
        hover: vec![0.0; ENTRIES.len()],
        flash: None,
        confirm: None,
        toast: None,
        presets: textures::presets(host),
    };
    if let Ok(mut slot) = SCREEN.lock() {
        *slot = Some(screen);
    }
}

// ============================================================================ pezzi di disegno in comune

pub(crate) fn button(draw: &mut dyn DrawContext, rect: [f32; 4], label: &str, mouse: [f32; 2], active: bool) {
    let _ = draw.widget_button(rect, &Text::literal(label), active, active && contains(rect, mouse));
}

/// Un tasto con la scritta colorata (`#RRGGBB`).
pub(crate) fn button_colored(draw: &mut dyn DrawContext, rect: [f32; 4], label: &str, color: &str, mouse: [f32; 2], lit: bool) {
    let mut style = TextStyle::default();
    style.color = Some(color.to_string());
    let text = Text::literal(label).with_style(style);
    let _ = draw.widget_button(rect, &text, true, lit || contains(rect, mouse));
}

/// Una cornice di 1 pixel attorno (fuori) al rettangolo.
pub(crate) fn outline(draw: &mut dyn DrawContext, r: [f32; 4], color: u32) {
    draw.fill([r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1] + r[3], r[2] + 2.0, 1.0], color);
    draw.fill([r[0] - 1.0, r[1], 1.0, r[3]], color);
    draw.fill([r[0] + r[2], r[1], 1.0, r[3]], color);
}

/// Disegna un'immagine con l'angolo in `at`, ogni pixel grande `scale`. I pixel uguali vicini sulla
/// stessa riga diventano UN rettangolo solo: la hotbar (4004 pixel) costa poche centinaia di disegni.
pub(crate) fn paint_image(draw: &mut dyn DrawContext, image: &Image, at: [f32; 2], scale: f32, alpha: f32) {
    let mut ops = Vec::with_capacity(64);
    ops.push(GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1]), PoseOp::Scale(scale, scale)]));
    for y in 0..image.h {
        let mut x = 0;
        while x < image.w {
            let p = image.get(x, y);
            let mut end = x + 1;
            while end < image.w && image.get(end, y) == p {
                end += 1;
            }
            if p >> 24 != 0 {
                ops.push(GuiDraw::Fill { x0: x as i32, y0: y as i32, x1: end as i32, y1: y as i32 + 1, color: fade(p, alpha) });
            }
            x = end;
        }
    }
    ops.push(GuiDraw::Pop);
    let _ = draw.gui_paint(&ops);
}

/// Testo centrato su `cx`.
pub(crate) fn text_centered(draw: &mut dyn DrawContext, text: &str, cx: f32, y: f32, color: u32) {
    let w = draw.text_width(text);
    draw.text(text, [(cx - w / 2.0).floor(), y], color, true);
}

/// Testo a capo dentro `width` (a parole). Risponde quante righe ha scritto.
pub(crate) fn text_wrapped(draw: &mut dyn DrawContext, text: &str, at: [f32; 2], width: f32, color: u32) -> usize {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if draw.text_width(&format!("{line} {word}")) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    for (i, line) in lines.iter().enumerate() {
        draw.text(line, [at[0], at[1] + i as f32 * 10.0], color, false);
    }
    lines.len()
}

/// Il nome di una casella, tradotto.
pub(crate) fn entry_name(host: &dyn ClientHost, entry: &Entry) -> String {
    tr(host, &format!("tex.{}", entry.id.replace('/', ".")), entry.name)
}

pub(crate) fn group_name(host: &dyn ClientHost, group: Group) -> String {
    let (key, fallback) = group.key();
    tr(host, &format!("tex.group.{key}"), fallback)
}

/// Avvicina `value` a `target` in modo morbido, qualunque sia il tempo fra due fotogrammi.
pub(crate) fn approach(value: f32, target: f32, dt_ms: f32, speed_ms: f32) -> f32 {
    let k = 1.0 - (-dt_ms / speed_ms).exp();
    if (target - value).abs() < 0.01 { target } else { value + (target - value) * k }
}

// ============================================================================ impaginazione della scelta

struct SelLayout {
    list: [f32; 4],
    bar: [f32; 4],
    reset_all: [f32; 4],
    save_preset: [f32; 4],
    presets_y: f32,
    presets: [[f32; 4]; PRESETS],
    deletes: [[f32; 4]; PRESETS],
    hint: [f32; 3],
    done: [f32; 4],
}

fn sel_layout(size: [f32; 2]) -> SelLayout {
    let m = 10.0;
    let top = 26.0;
    let right_w = (size[0] * 0.3).clamp(110.0, 150.0).floor();
    let rx = size[0] - m - right_w;
    let list = [m, top, rx - m - 18.0, size[1] - top - 34.0];
    let presets_y = top + 56.0;
    let presets = std::array::from_fn(|k| [rx, presets_y + 12.0 + k as f32 * 24.0, right_w - 24.0, 20.0]);
    let deletes = std::array::from_fn(|k| [rx + right_w - 20.0, presets_y + 12.0 + k as f32 * 24.0, 20.0, 20.0]);
    SelLayout {
        list,
        bar: [list[0] + list[2] + 4.0, top, 6.0, list[3]],
        reset_all: [rx, top, right_w, 20.0],
        save_preset: [rx, top + 24.0, right_w, 20.0],
        presets_y,
        presets,
        deletes,
        hint: [rx, presets_y + 12.0 + PRESETS as f32 * 24.0 + 4.0, right_w],
        done: [(size[0] / 2.0 - 75.0).floor(), size[1] - 26.0, 150.0, 20.0],
    }
}

/// Una casella: `rect` dentro la lista (senza lo scorrimento), anteprima grande `scale`.
struct Tile {
    entry: usize,
    rect: [f32; 4],
    scale: f32,
}

/// Grandezza dell'anteprima di una casella (alla scala 1).
fn preview_size(entry: &Entry) -> [f32; 2] {
    match entry.kind {
        Kind::Pixels => textures::default_image(entry.id).map(|i| [i.w as f32, i.h as f32]).unwrap_or([9.0, 9.0]),
        // Le tre bolle una accanto all'altra.
        Kind::Tint if entry.group == Group::Air => [3.0 * 9.0 + 4.0, 9.0],
        Kind::Tint => [182.0, 5.0],
    }
}

/// Titoli delle categorie (y) e caselle, per una lista larga `width`; e l'altezza totale.
fn tiles(width: f32) -> (Vec<(Group, f32)>, Vec<Tile>, f32) {
    let mut headers = Vec::new();
    let mut out = Vec::new();
    let mut y = 2.0;
    for group in GROUPS {
        headers.push((group, y));
        y += 12.0;
        let (mut x, mut row_h) = (0.0f32, 0.0f32);
        for (i, entry) in ENTRIES.iter().enumerate().filter(|(_, e)| e.group == group) {
            let [pw, ph] = preview_size(entry);
            let scale = if pw <= 12.0 {
                3.0
            } else if pw <= 40.0 {
                if entry.kind == Kind::Tint { 2.0 } else { 1.0 }
            } else {
                ((width - 10.0) / pw).min(1.0)
            };
            let w = (pw * scale + 10.0).max(36.0).min(width);
            let h = (ph * scale + 10.0).max(36.0);
            if x > 0.0 && x + w > width {
                x = 0.0;
                y += row_h + 4.0;
                row_h = 0.0;
            }
            out.push(Tile { entry: i, rect: [x, y, w, h], scale });
            x += w + 4.0;
            row_h = row_h.max(h);
        }
        y += row_h + 8.0;
    }
    (headers, out, y)
}

// ============================================================================ disegno

/// L'anteprima di una casella con le scelte di `set`, centrata nel rettangolo `r`.
fn paint_preview(draw: &mut dyn DrawContext, set: &Set, entry: &Entry, r: [f32; 4], scale: f32, now: u64) {
    let [pw, ph] = preview_size(entry);
    let at = [(r[0] + (r[2] - pw * scale) / 2.0).floor(), (r[1] + (r[3] - ph * scale) / 2.0).floor()];
    match (entry.kind, entry.group) {
        (Kind::Pixels, _) => {
            if let Some(image) = set.shown(entry.id) {
                paint_image(draw, &image, at, scale, 1.0);
            }
        }
        (Kind::Tint, Group::Air) => {
            for (k, name) in entry.members.iter().enumerate() {
                if let Some(image) = set.shown(name) {
                    paint_image(draw, &image, [at[0] + k as f32 * 11.0 * scale, at[1]], scale, 1.0);
                }
            }
        }
        (Kind::Tint, _) => {
            // La barra che si riempie piano piano.
            let fill = ((now % 4000) as f32 / 4000.0 * 1.25).min(1.0);
            if let Some(back) = set.shown("experience_bar_background") {
                paint_image(draw, &back, at, scale, 1.0);
            }
            if let Some(mut front) = set.shown("experience_bar_progress") {
                let cut = (front.w as f32 * fill) as usize;
                for (i, p) in front.px.iter_mut().enumerate() {
                    if i % front.w >= cut {
                        *p = 0;
                    }
                }
                paint_image(draw, &front, at, scale, 1.0);
            }
        }
    }
}

fn render_select(host: &dyn ClientHost, draw: &mut dyn DrawContext, s: &mut Screen, mouse: [f32; 2], now: u64, dt: f32) {
    let size = draw.size();
    let l = sel_layout(size);
    let shown = ease(now, s.switched, 260.0);
    let slide = ((1.0 - shown) * 14.0).round();

    // --- la lista: categorie e caselle, con lo scorrimento morbido.
    let list = l.list;
    let (headers, tiles, content_h) = tiles(list[2]);
    let max_scroll = (content_h - list[3]).max(0.0);
    s.scroll_target = s.scroll_target.clamp(0.0, max_scroll);
    s.scroll = approach(s.scroll, s.scroll_target, dt, 70.0).clamp(0.0, max_scroll);
    let top = list[1] - s.scroll + slide;
    draw.fill([list[0] - 4.0, list[1] - 4.0, list[2] + 8.0, list[3] + 8.0], fade(0x9000_0000, shown));
    let _ = draw.push_clip(list);
    for (group, y) in &headers {
        let name = group_name(host, *group);
        draw.text(&name, [list[0], top + y], fade(0xFFFF_FFA0, shown), true);
        let w = draw.text_width(&name);
        draw.fill([list[0] + w + 4.0, top + y + 4.0, list[2] - w - 4.0, 1.0], fade(0x40FF_FFFF, shown));
    }
    let inside_list = contains(list, mouse);
    let mut hovered = None;
    for tile in &tiles {
        let entry = &ENTRIES[tile.entry];
        let base = [list[0] + tile.rect[0], top + tile.rect[1], tile.rect[2], tile.rect[3]];
        let over = inside_list && s.bar_grab.is_none() && contains(base, mouse);
        if over {
            hovered = Some(tile.entry);
        }
        let lift = &mut s.hover[tile.entry];
        *lift = approach(*lift, if over { 1.0 } else { 0.0 }, dt, 60.0);
        let up = (*lift * 2.0).round();
        let r = [base[0], base[1] - up, base[2], base[3]];
        // Ombra sotto la casella sollevata, sfondo, bordo (oro se cambiata, bianco sotto il mouse).
        if *lift > 0.05 {
            draw.fill([r[0] + 1.0, base[1] + 1.0, r[2], r[3]], fade(0x8000_0000, *lift));
        }
        draw.fill_gradient(r, fade(0xFF2A_2A2A, shown), fade(0xFF1C_1C1C, shown));
        let modified = s.working.is_modified(entry);
        let edge = if *lift > 0.5 {
            WHITE
        } else if modified {
            0xFFC8_8A1E
        } else {
            0xFF50_5050
        };
        outline(draw, r, fade(edge, shown));
        paint_preview(draw, &s.working, entry, r, tile.scale, now);
        if modified {
            // Il puntino d'oro che "respira".
            let pulse = 0.7 + 0.3 * ((now as f32 / 300.0).sin() * 0.5 + 0.5);
            draw.fill([r[0] + r[2] - 5.0, r[1] + 2.0, 3.0, 3.0], fade(GOLD, pulse * shown));
        }
        if let Some((which, at)) = s.flash {
            if which == tile.entry {
                let a = 1.0 - ease(now, at, 700.0);
                draw.fill(r, fade(0xA0FF_FFFF, a));
            }
        }
    }
    let _ = draw.pop_clip();

    // --- la barra per scorrere (solo se serve).
    if max_scroll > 0.0 {
        let bar = l.bar;
        draw.fill(bar, fade(0x8000_0000, shown));
        let thumb_h = (bar[3] * list[3] / content_h).max(16.0);
        let thumb_y = bar[1] + (bar[3] - thumb_h) * (s.scroll / max_scroll);
        let lit = s.bar_grab.is_some() || contains([bar[0], thumb_y, bar[2], thumb_h], mouse);
        draw.fill([bar[0], thumb_y, bar[2], thumb_h], if lit { 0xFFC0_C0C0 } else { 0xFF80_8080 });
        draw.fill([bar[0], thumb_y, bar[2] - 1.0, thumb_h - 1.0], if lit { 0xFFFF_FFFF } else { 0xFFC0_C0C0 });
    }

    // --- a destra: ripristina, salva come preset, i preset.
    let pending = s.confirm.filter(|(_, at)| now.saturating_sub(*at) < CONFIRM_MS).map(|(c, _)| c);
    let confirming = |what: Confirm| pending == Some(what);
    if confirming(Confirm::ResetAll) {
        button_colored(draw, l.reset_all, &tr(host, "tex.confirm", "Click again to confirm"), "#FF5555", mouse, true);
    } else {
        button(draw, l.reset_all, &tr(host, "tex.reset_all", "Reset all textures"), mouse, !s.working.is_empty());
    }
    button(draw, l.save_preset, &tr(host, "tex.save_preset", "Save as preset"), mouse, !s.working.is_empty());
    let saved = s.presets.iter().filter(|p| p.is_some()).count();
    let label = format!("{} ({saved}/{PRESETS})", tr(host, "tex.load_preset", "Load saved preset"));
    draw.text(&label, [l.reset_all[0], l.presets_y], WHITE, true);
    for k in 0..PRESETS {
        let rect = l.presets[k];
        match &s.presets[k] {
            Some(preset) => {
                button(draw, rect, &format!("Preset {}", k + 1), mouse, true);
                // Il cuore del preset, piccolo, a sinistra nel tasto.
                if let Some(heart) = preset.shown("heart/full") {
                    paint_image(draw, &heart, [rect[0] + 5.0, rect[1] + 5.0], 1.0, 1.0);
                }
                if confirming(Confirm::Delete(k)) {
                    button_colored(draw, l.deletes[k], "X", "#FF5555", mouse, true);
                } else {
                    button_colored(draw, l.deletes[k], "X", "#FF8080", mouse, false);
                }
            }
            None => {
                button(draw, rect, &tr(host, "tex.empty_slot", "Empty slot"), mouse, false);
                button(draw, l.deletes[k], "X", mouse, false);
            }
        }
    }
    let hint = tr(host, "tex.hint", "Changes are applied when you press Done, as the resource pack \"DFH Textures\".");
    text_wrapped(draw, &hint, [l.hint[0], l.hint[1]], l.hint[2], GRAY);

    // --- Fatto.
    let done = host.translate("gui.done").unwrap_or_else(|| "Done".into());
    button(draw, l.done, &done, mouse, true);

    // --- i suggerimenti.
    if let Some(i) = hovered {
        let entry = &ENTRIES[i];
        let state = if s.working.is_modified(entry) {
            Text::literal(tr(host, "tex.modified", "Modified")).with_style(color_style("#FFAA00"))
        } else {
            Text::literal(tr(host, "tex.default", "Default")).with_style(color_style("#AAAAAA"))
        };
        let lines = [Text::literal(entry_name(host, entry)), state];
        let _ = draw.gui_tooltip(&lines, mouse);
    } else if let Some(k) = (0..PRESETS).find(|&k| contains(l.deletes[k], mouse) && s.presets[k].is_some()) {
        let tip = if confirming(Confirm::Delete(k)) {
            tr(host, "tex.delete_confirm", "Click again to delete")
        } else {
            tr(host, "tex.delete", "Delete preset")
        };
        let _ = draw.gui_tooltip(&[Text::literal(tip)], mouse);
    } else if let Some(k) = (0..PRESETS).find(|&k| contains(l.presets[k], mouse)) {
        if let Some(preset) = &s.presets[k] {
            let n = preset.modified_count();
            let _ = draw.gui_tooltip(&[Text::literal(format!("{n} {}", tr(host, "tex.changed", "textures changed")))], mouse);
        }
    }
}

fn color_style(color: &str) -> TextStyle {
    let mut style = TextStyle::default();
    style.color = Some(color.to_string());
    style
}

pub fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    let Ok(mut slot) = SCREEN.lock() else { return };
    let Some(s) = slot.as_mut() else { return };
    let now = host.millis();
    let dt = now.saturating_sub(s.last_frame).min(100) as f32;
    s.last_frame = now;
    let size = draw.size();
    let mouse = screen.mouse;
    let shown = ease(now, s.opened, 220.0);

    // Sfondo scuro come i menu vanilla, che appare piano.
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], fade(0xE010_1010, shown), fade(0xF010_1010, shown));

    let title = match &s.view {
        View::Select => tr(host, "tex.title", "HUD Textures"),
        View::Pixels(e) => format!("{}  >  {}", group_name(host, e.entry.group), entry_name(host, e.entry)),
        View::Tint(e) => entry_name(host, e.entry),
    };
    text_centered(draw, &title, size[0] / 2.0, 9.0, fade(WHITE, shown.max(0.05)));

    if matches!(s.view, View::Select) {
        render_select(host, draw, s, mouse, now, dt);
    }
    let Screen { working, view, switched, .. } = s;
    match view {
        View::Select => {}
        View::Pixels(editor) => editor.render(host, draw, working, mouse, now, dt, *switched),
        View::Tint(editor) => editor.render(host, draw, working, mouse, now, *switched),
    }

    // Il messaggio in alto, che scende e poi sparisce.
    if let Some((text, at)) = &s.toast {
        let age = now.saturating_sub(*at);
        if age > 2200 {
            s.toast = None;
        } else {
            let a = ease(now, *at, 180.0) * (1.0 - ((age as f32 - 1800.0) / 400.0).clamp(0.0, 1.0));
            let w = draw.text_width(text) + 16.0;
            let y = -14.0 + 34.0 * ease(now, *at, 220.0);
            let r = [((size[0] - w) / 2.0).floor(), y.floor(), w, 16.0];
            draw.fill(r, fade(0xE010_1010, a));
            outline(draw, r, fade(0xFFC8_8A1E, a));
            text_centered(draw, text, size[0] / 2.0, r[1] + 4.0, fade(WHITE, a));
        }
    }
}

// ============================================================================ mouse e tasti

fn close(host: &dyn ClientHost, s: &Screen) {
    if s.working != s.applied {
        textures::apply(host, &s.working);
    }
    menu::request(Want::BackToPause);
}

fn toast(s: &mut Screen, text: String, now: u64) {
    s.toast = Some((text, now));
}

fn open_entry(host: &dyn ClientHost, s: &mut Screen, i: usize, now: u64) {
    let entry = &ENTRIES[i];
    s.view = match entry.kind {
        Kind::Pixels => match (s.working.shown(entry.id), textures::default_image(entry.id)) {
            (Some(image), Some(base)) => View::Pixels(PixelEditor::new(host, entry, image, base.clone(), now)),
            _ => return,
        },
        Kind::Tint => View::Tint(TintEditor::new(entry, s.working.tint(entry.id), now)),
    };
    s.switched = now;
}

/// Torna alla scelta; `saved` = la casella da far lampeggiare.
fn back_to_select(s: &mut Screen, saved: Option<usize>, now: u64) {
    s.view = View::Select;
    s.switched = now;
    s.flash = saved.map(|i| (i, now + 180));
}

fn handle(host: &dyn ClientHost, s: &mut Screen, action: Action, now: u64) {
    let entry = match &s.view {
        View::Pixels(e) => e.entry,
        View::Tint(e) => e.entry,
        View::Select => return,
    };
    let index = ENTRIES.iter().position(|e| e.id == entry.id);
    match action {
        Action::None => {}
        Action::Back => back_to_select(s, None, now),
        Action::SaveImage(image) => {
            s.working.set_image(entry.id, image);
            back_to_select(s, index, now);
            toast(s, format!("{}: {}", entry_name(host, entry), tr(host, "tex.saved", "saved")), now);
        }
        Action::SaveTint(tint) => {
            s.working.set_tint(entry.id, tint);
            back_to_select(s, index, now);
            toast(s, format!("{}: {}", entry_name(host, entry), tr(host, "tex.saved", "saved")), now);
        }
    }
}

pub fn mouse_pressed(host: &dyn ClientHost, mouse: [f32; 2], button: i32, modifiers: u32, size: [f32; 2]) {
    let Ok(mut slot) = SCREEN.lock() else { return };
    let Some(s) = slot.as_mut() else { return };
    let now = host.millis();
    let action = match &mut s.view {
        View::Pixels(e) => e.mouse_pressed(host, mouse, button, modifiers, size, now),
        View::Tint(e) => e.mouse_pressed(host, mouse, button, size, now),
        View::Select => {
            if select_pressed(host, s, mouse, button, size, now) {
                *slot = None;
            }
            return;
        }
    };
    handle(host, s, action, now);
}

/// Un clic nella scelta. Vero = la schermata si chiude.
fn select_pressed(host: &dyn ClientHost, s: &mut Screen, mouse: [f32; 2], button: i32, size: [f32; 2], now: u64) -> bool {
    if button != 0 {
        return false;
    }
    let l = sel_layout(size);
    let (_, tiles, content_h) = tiles(l.list[2]);
    let max_scroll = (content_h - l.list[3]).max(0.0);
    let pending = s.confirm.filter(|(_, at)| now.saturating_sub(*at) < CONFIRM_MS).map(|(c, _)| c);
    let confirming = |what: Confirm| pending == Some(what);

    // La barra per scorrere: presa sul cursore, o salto dove hai cliccato.
    if max_scroll > 0.0 && contains([l.bar[0] - 2.0, l.bar[1], l.bar[2] + 4.0, l.bar[3]], mouse) {
        let thumb_h = (l.bar[3] * l.list[3] / content_h).max(16.0);
        let thumb_y = l.bar[1] + (l.bar[3] - thumb_h) * (s.scroll / max_scroll);
        let grab = if mouse[1] >= thumb_y && mouse[1] < thumb_y + thumb_h { mouse[1] - thumb_y } else { thumb_h / 2.0 };
        s.bar_grab = Some(grab);
        drag_bar(s, mouse, size);
        return false;
    }
    if contains(l.list, mouse) {
        let top = l.list[1] - s.scroll;
        if let Some(tile) = tiles.iter().find(|t| contains([l.list[0] + t.rect[0], top + t.rect[1], t.rect[2], t.rect[3]], mouse)) {
            menu::click_sound(host);
            open_entry(host, s, tile.entry, now);
        }
        return false;
    }
    if contains(l.reset_all, mouse) && !s.working.is_empty() {
        menu::click_sound(host);
        if confirming(Confirm::ResetAll) {
            s.working = Set::default();
            s.confirm = None;
            toast(s, tr(host, "tex.reset_done", "All textures are back to default"), now);
        } else {
            s.confirm = Some((Confirm::ResetAll, now));
        }
    } else if contains(l.save_preset, mouse) && !s.working.is_empty() {
        menu::click_sound(host);
        match s.presets.iter().position(Option::is_none) {
            Some(k) => {
                textures::save_preset(host, k, &s.working);
                s.presets[k] = Some(s.working.clone());
                toast(s, format!("{} Preset {}", tr(host, "tex.preset_saved", "Saved as"), k + 1), now);
            }
            None => toast(s, tr(host, "tex.presets_full", "All 3 slots are full: delete one first"), now),
        }
    } else if let Some(k) = (0..PRESETS).find(|&k| contains(l.deletes[k], mouse)) {
        if s.presets[k].is_some() {
            menu::click_sound(host);
            if confirming(Confirm::Delete(k)) {
                textures::delete_preset(host, k);
                s.presets[k] = None;
                s.confirm = None;
                toast(s, format!("Preset {} {}", k + 1, tr(host, "tex.preset_deleted", "deleted")), now);
            } else {
                s.confirm = Some((Confirm::Delete(k), now));
            }
        }
    } else if let Some(k) = (0..PRESETS).find(|&k| contains(l.presets[k], mouse)) {
        if let Some(preset) = s.presets[k].clone() {
            menu::click_sound(host);
            s.working = preset;
            toast(s, format!("Preset {} {}", k + 1, tr(host, "tex.preset_loaded", "loaded")), now);
        }
    } else if contains(l.done, mouse) {
        menu::click_sound(host);
        close(host, s);
        return true;
    }
    false
}

fn drag_bar(s: &mut Screen, mouse: [f32; 2], size: [f32; 2]) {
    let Some(grab) = s.bar_grab else { return };
    let l = sel_layout(size);
    let (_, _, content_h) = tiles(l.list[2]);
    let max_scroll = (content_h - l.list[3]).max(0.0);
    let thumb_h = (l.bar[3] * l.list[3] / content_h).max(16.0);
    let room = (l.bar[3] - thumb_h).max(1.0);
    let t = ((mouse[1] - grab - l.bar[1]) / room).clamp(0.0, 1.0);
    s.scroll_target = t * max_scroll;
    s.scroll = s.scroll_target;
}

pub fn mouse_dragged(host: &dyn ClientHost, mouse: [f32; 2], button: i32, size: [f32; 2]) {
    let Ok(mut slot) = SCREEN.lock() else { return };
    let Some(s) = slot.as_mut() else { return };
    match &mut s.view {
        View::Pixels(e) => e.mouse_dragged(host, mouse, button, size),
        View::Tint(e) => e.mouse_dragged(mouse, size),
        View::Select => drag_bar(s, mouse, size),
    }
}

pub fn mouse_released(host: &dyn ClientHost, mouse: [f32; 2], button: i32, size: [f32; 2]) {
    let Ok(mut slot) = SCREEN.lock() else { return };
    let Some(s) = slot.as_mut() else { return };
    match &mut s.view {
        View::Pixels(e) => e.mouse_released(host, mouse, button, size),
        View::Tint(e) => e.mouse_released(mouse, size),
        View::Select => {
            drag_bar(s, mouse, size);
            s.bar_grab = None;
        }
    }
}

pub fn scrolled(host: &dyn ClientHost, mouse: [f32; 2], amount: f64, size: [f32; 2]) {
    let Ok(mut slot) = SCREEN.lock() else { return };
    let Some(s) = slot.as_mut() else { return };
    match &mut s.view {
        View::Pixels(e) => e.scrolled(host, mouse, amount as f32, size),
        View::Tint(_) => {}
        View::Select => s.scroll_target -= amount as f32 * 28.0,
    }
}

/// I tasti: ESC e INVIO. Vero = tasto nostro.
pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    let Ok(mut slot) = SCREEN.lock() else { return false };
    let Some(s) = slot.as_mut() else { return false };
    let now = host.millis();
    let action = match &mut s.view {
        View::Pixels(e) => e.key(host, key, modifiers, now),
        View::Tint(e) => e.key(host, key, now),
        View::Select => {
            if matches!(key, "key.keyboard.escape" | "key.keyboard.enter" | "key.keyboard.keypad.enter") {
                menu::click_sound(host);
                close(host, s);
                *slot = None;
                return true;
            }
            return false;
        }
    };
    let Some(action) = action else { return false };
    handle(host, s, action, now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caselle_dentro_la_lista() {
        let (headers, tiles, height) = tiles(263.0);
        assert_eq!(headers.len(), GROUPS.len());
        assert_eq!(tiles.len(), ENTRIES.len());
        for t in &tiles {
            assert!(t.rect[0] >= 0.0 && t.rect[0] + t.rect[2] <= 263.0, "casella {} fuori", ENTRIES[t.entry].id);
        }
        assert!(height > 200.0);
        // La hotbar sta intera, alla scala 1.
        let hotbar = tiles.iter().find(|t| ENTRIES[t.entry].id == "hotbar").unwrap();
        assert_eq!(hotbar.scale, 1.0);
    }

    #[test]
    fn impaginazione_427x240() {
        let l = sel_layout([427.0, 240.0]);
        assert!(l.hint[1] < l.done[1]);
        assert!(l.list[0] + l.list[2] < l.reset_all[0]);
        assert!(l.done[1] + l.done[3] <= 240.0);
    }
}
