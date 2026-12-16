//! Waypoint: punti che salvi tu, con un nome e un colore. Si vedono come un'etichetta sullo
//! schermo (nome e distanza) nel punto giusto del mondo, e come un raggio verticale colorato.
//!
//! Come si usano:
//! - **N** (B era gia' la ruota delle emote di Horizon): un waypoint dove sei ("Waypoint 1", "Waypoint 2"...).
//! - `/wp add [nome]`: lo stesso, con il nome che vuoi (se esiste gia', lo sposta qui).
//! - `/wp remove <nome>`, `/wp hide <nome>`, `/wp show <nome>`, `/wp list`.
//! - `/wp hide all` e `/wp show all`: nasconde / mostra TUTTI i waypoint in una volta.
//!
//! Le etichette non hanno sfondo (solo testo con ombra). Quelle lontane dal mirino sono piccole e
//! semitrasparenti (anche il raggio): quando ci punti sopra tornano grandi e piene.
//!
//! I comandi `/wp` restano sul tuo client: il server non li vede.
//!
//! Ogni mondo (o server) ha la sua lista, salvata in `horizon-mod-data/dfh_drooling_feral_addons/
//! waypoints/<mondo>.tsv` nella cartella del gioco: una riga per waypoint, campi separati da TAB.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use mod_api::prelude::*;
use mod_api::client::hud_layout::PoseOp;
use mod_api::text::TextStyle;
use mod_api::*;

use crate::ui::{self, tr};
use crate::{MOD_ID, enabled};

/// Un waypoint.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Waypoint {
    pub name: String,
    pub dimension: String,
    pub pos: [i32; 3],
    pub color: u32,
    pub visible: bool,
}

/// I waypoint del mondo aperto.
struct Book {
    /// Il nome del file del mondo da cui li abbiamo letti (`None` = nessun mondo aperto).
    world: Option<String>,
    points: Vec<Waypoint>,
}

static BOOK: Mutex<Book> = Mutex::new(Book { world: None, points: Vec::new() });
static TICKS: AtomicU32 = AtomicU32::new(0);

/// I colori, a giro: azzurro, rosa, giallo, verde, oro, blu, rosso, bianco.
const PALETTE: [u32; 8] =
    [0xFF55_FFFF, 0xFFFF_55FF, 0xFFFF_FF55, 0xFF55_FF55, 0xFFFF_AA00, 0xFF55_55FF, 0xFFFF_5555, 0xFFFF_FFFF];

/// Quanto sale il raggio sopra il waypoint, in blocchi.
const BEAM_HEIGHT: f64 = 256.0;

// ============================================================================ comandi

/// Cosa chiede un comando `/wp ...`.
#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    Add(Option<String>),
    Remove(String),
    Show(String),
    Hide(String),
    /// `/wp show all`
    ShowAll,
    /// `/wp hide all`
    HideAll,
    List,
    /// `/wp` da solo o sbagliato: spieghiamo come si usa.
    Help,
}

/// I comandi da mostrare (colorati e completati con TAB) nella chat.
pub fn register_commands(event: &mut RegisterClientCommandsEvent<'_>) {
    for usage in [
        "wp add [name:text]",
        "wp remove <name:text>",
        "wp show all",
        "wp hide all",
        "wp show <name:text>",
        "wp hide <name:text>",
        "wp list",
    ] {
        event.commands.push(Command::new(usage));
    }
}

/// "wp add Casa mia" -> `Action::Add(Some("Casa mia"))`. `None` se il comando non e' nostro.
pub(crate) fn parse(command: &str) -> Option<Action> {
    let mut words = command.trim().splitn(3, ' ');
    if words.next()? != "wp" {
        return None;
    }
    let verb = words.next().unwrap_or("");
    let name = words.next().map(str::trim).filter(|name| !name.is_empty()).map(String::from);
    Some(match (verb, name) {
        ("add", name) => Action::Add(name),
        ("remove", Some(name)) => Action::Remove(name),
        // "all" vince su un waypoint che si chiama proprio "all".
        ("show", Some(name)) if name.eq_ignore_ascii_case("all") => Action::ShowAll,
        ("hide", Some(name)) if name.eq_ignore_ascii_case("all") => Action::HideAll,
        ("show", Some(name)) => Action::Show(name),
        ("hide", Some(name)) => Action::Hide(name),
        ("list", _) => Action::List,
        _ => Action::Help,
    })
}

/// Un comando scritto in chat: se e' `/wp ...` lo eseguiamo e lo "prendiamo" (`Flow::Cancel`:
/// non va al server).
pub fn command(host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
    let Some(action) = parse(event.command) else { return Flow::Continue };
    if !enabled(host, "waypoints") {
        return Flow::Continue;
    }
    run(host, action);
    Flow::Cancel
}

/// A ogni tick: carica la lista quando cambi mondo, e N aggiunge un waypoint.
pub fn tick(host: &mut dyn ClientHost) {
    if TICKS.fetch_add(1, Ordering::Relaxed) % 20 == 0 {
        load_if_world_changed(host);
    }
    while host.consume_click(MOD_ID, "add_waypoint") {
        if enabled(host, "waypoints") {
            run(host, Action::Add(None));
        }
    }
}

fn run(host: &mut dyn ClientHost, action: Action) {
    load_if_world_changed(host);
    let message = {
        let Ok(mut book) = BOOK.lock() else { return };
        if book.world.is_none() {
            return;
        }
        match action {
            Action::Add(name) => add_here(host, &mut book, name),
            Action::Remove(name) => match find(&book.points, &name) {
                Some(i) => {
                    let gone = book.points.remove(i);
                    Some(format!("{} {}", tr(host, "wp.removed", "Removed waypoint"), gone.name))
                }
                None => Some(not_found(host, &name)),
            },
            Action::Show(name) | Action::Hide(name) if find(&book.points, &name).is_none() => {
                Some(not_found(host, &name))
            }
            Action::Show(name) => {
                let i = find(&book.points, &name).unwrap_or_default();
                book.points[i].visible = true;
                Some(format!("{} {}", tr(host, "wp.shown", "Showing"), book.points[i].name))
            }
            Action::Hide(name) => {
                let i = find(&book.points, &name).unwrap_or_default();
                book.points[i].visible = false;
                Some(format!("{} {}", tr(host, "wp.hidden", "Hidden"), book.points[i].name))
            }
            Action::ShowAll | Action::HideAll if book.points.is_empty() => {
                Some(tr(host, "wp.none", "No waypoints yet: press N or type /wp add <name>"))
            }
            Action::ShowAll | Action::HideAll => {
                let visible = matches!(action, Action::ShowAll);
                // CONCETTO RUST - `iter_mut()`: un riferimento MODIFICABILE a ogni elemento, per
                // cambiarli tutti senza usare indici.
                for point in book.points.iter_mut() {
                    point.visible = visible;
                }
                let text = if visible {
                    tr(host, "wp.shown_all", "Showing all waypoints")
                } else {
                    tr(host, "wp.hidden_all", "Hidden all waypoints")
                };
                Some(format!("{text} ({})", book.points.len()))
            }
            Action::List => {
                list(host, &book.points);
                None
            }
            Action::Help => {
                say(host, "/wp add [name], /wp remove <name>, /wp show <name|all>, /wp hide <name|all>, /wp list", "gray");
                None
            }
        }
    };
    if let Some(message) = message {
        save(host);
        say(host, &message, "aqua");
    }
}

/// Aggiunge (o sposta, se il nome c'e' gia') un waypoint ai piedi del giocatore.
fn add_here(host: &dyn ClientHost, book: &mut Book, name: Option<String>) -> Option<String> {
    let pos = ui::block_of(ui::player_position(host)?);
    let dimension = ui::player_dimension(host)?;
    let name = name.map(|name| clean(&name)).unwrap_or_else(|| free_name(&book.points));
    let [x, y, z] = pos;
    if let Some(i) = find(&book.points, &name) {
        let point = &mut book.points[i];
        point.pos = pos;
        point.dimension = dimension;
        point.visible = true;
        return Some(format!("{} {} -> {x} {y} {z}", tr(host, "wp.moved", "Moved waypoint"), point.name));
    }
    let color = PALETTE[book.points.len() % PALETTE.len()];
    book.points.push(Waypoint { name: name.clone(), dimension, pos, color, visible: true });
    Some(format!("{} {name}: {x} {y} {z}", tr(host, "wp.added", "Added waypoint")))
}

/// Il primo "Waypoint N" libero.
pub(crate) fn free_name(points: &[Waypoint]) -> String {
    (1..).map(|n| format!("Waypoint {n}")).find(|name| find(points, name).is_none()).unwrap_or_default()
}

/// Cerca per nome, senza badare a maiuscole e minuscole.
fn find(points: &[Waypoint], name: &str) -> Option<usize> {
    points.iter().position(|point| point.name.eq_ignore_ascii_case(name.trim()))
}

fn not_found(host: &dyn ClientHost, name: &str) -> String {
    format!("{}: {name}", tr(host, "wp.not_found", "No waypoint called"))
}

/// Ogni waypoint in chat, col suo colore: nome, dove, e se e' nascosto.
fn list(host: &mut dyn ClientHost, points: &[Waypoint]) {
    if points.is_empty() {
        let text = tr(host, "wp.none", "No waypoints yet: press N or type /wp add <name>");
        say(host, &text, "gray");
        return;
    }
    let hidden = tr(host, "wp.hidden_tag", "hidden");
    for point in points {
        let [x, y, z] = point.pos;
        let mut line = format!("{}: {x} {y} {z} ({})", point.name, ui::dimension_name(&point.dimension));
        if !point.visible {
            line.push_str(&format!(" [{hidden}]"));
        }
        say(host, &line, &format!("#{:06X}", point.color & 0xFF_FFFF));
    }
}

/// Una riga in chat, solo per noi.
fn say(host: &mut dyn ClientHost, text: &str, color: &str) {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    let _ = host.chat_line(Text::literal(text.to_string()).with_style(style));
}

/// Niente TAB e a capo nei nomi (romperebbero il file), e al massimo 32 caratteri.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(32).collect::<String>().trim().to_string()
}

// ============================================================================ salvataggio

/// Il nome del file del mondo: "sp_<cartella del salvataggio>" in single player,
/// "mp_<indirizzo>" su un server. Solo lettere minuscole, cifre, `_`, `-` e `.`.
fn world_key(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    let raw = if server.integrated_local {
        format!("sp_{}", server.save_folder.or(server.name)?)
    } else {
        format!("mp_{}", server.address.or(server.name)?)
    };
    let key: String = raw
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' })
        .collect();
    ConfigPath::is_valid_name(&key).then_some(key)
}

fn file(world: &str) -> Option<ConfigPath> {
    ConfigPath::new(&format!("waypoints/{world}.tsv")).ok()
}

fn load_if_world_changed(host: &dyn ClientHost) {
    let world = world_key(host);
    let Ok(mut book) = BOOK.lock() else { return };
    if book.world == world {
        return;
    }
    book.points = world
        .as_deref()
        .and_then(file)
        .and_then(|path| host.data_files().read(&path).ok())
        .map(|bytes| from_text(&String::from_utf8_lossy(&bytes)))
        .unwrap_or_default();
    book.world = world;
}

fn save(host: &dyn ClientHost) {
    let Ok(book) = BOOK.lock() else { return };
    let Some(path) = book.world.as_deref().and_then(file) else { return };
    let _ = host.data_files().write(&path, to_text(&book.points).as_bytes());
}

/// Una riga per waypoint: dimensione, x, y, z, colore, visibile (1/0), nome.
pub(crate) fn to_text(points: &[Waypoint]) -> String {
    points
        .iter()
        .map(|p| {
            let [x, y, z] = p.pos;
            format!("{}\t{x}\t{y}\t{z}\t{:08X}\t{}\t{}\n", p.dimension, p.color, u8::from(p.visible), p.name)
        })
        .collect()
}

/// Il contrario di `to_text`. Le righe rovinate si saltano.
pub(crate) fn from_text(text: &str) -> Vec<Waypoint> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.splitn(7, '\t').collect();
            let [dimension, x, y, z, color, visible, name] = f.as_slice() else { return None };
            Some(Waypoint {
                name: name.to_string(),
                dimension: dimension.to_string(),
                pos: [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?],
                color: u32::from_str_radix(color, 16).ok()?,
                visible: *visible != "0",
            })
        })
        .collect()
}

// ============================================================================ disegno

/// I waypoint da disegnare: visibili e nella dimensione dove sei.
fn shown(host: &dyn ClientHost) -> Vec<Waypoint> {
    let Some(here) = ui::player_dimension(host) else { return Vec::new() };
    let Ok(book) = BOOK.lock() else { return Vec::new() };
    book.points.iter().filter(|p| p.visible && p.dimension == here).cloned().collect()
}

/// Quanto ogni waypoint e' "guardato" (0 = lontano dal mirino, 1 = sotto il mirino), per nome:
/// lo calcola l'HUD e lo usa anche il raggio nel mondo (un fotogramma dopo: non si nota).
static FOCUS: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());

/// Entro questa distanza dal mirino (in frazione dell'altezza dello schermo) l'etichetta e' piena...
const FOCUS_NEAR: f32 = 0.06;
/// ...e da qui in poi e' piccola e trasparente; in mezzo sfuma.
const FOCUS_FAR: f32 = 0.18;
/// Grandezza e opacita' (0-255) di un'etichetta che non stai guardando.
const SMALL_SCALE: f32 = 0.6;
const FAINT_ALPHA: f32 = 90.0;

/// 0..1: quanto il punto `[x, y]` dello schermo e' vicino al mirino (il centro).
pub(crate) fn focus(x: f32, y: f32, screen_w: f32, screen_h: f32) -> f32 {
    let off = ((x - screen_w / 2.0).powi(2) + (y - screen_h / 2.0).powi(2)).sqrt() / screen_h.max(1.0);
    (1.0 - (off - FOCUS_NEAR) / (FOCUS_FAR - FOCUS_NEAR)).clamp(0.0, 1.0)
}

/// Lo stesso colore con opacita' `alpha` (0-255; sotto 4 il gioco non disegna il testo).
fn with_alpha(argb: u32, alpha: f32) -> u32 {
    (argb & 0x00FF_FFFF) | ((alpha.clamp(4.0, 255.0) as u32) << 24)
}

/// Sull'HUD: per ogni waypoint davanti a te, nome e distanza (senza sfondo) nel suo punto.
pub fn draw_labels(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if !enabled(host, "waypoints") {
        return;
    }
    let points = shown(host);
    let mut focuses = Vec::new();
    // Nessun waypoint da mostrare (il caso piu' comune): nessun altro lavoro.
    if !points.is_empty() {
        if let Some(me) = ui::player_position(host) {
            focuses = paint_labels(host, draw, me, points);
        }
    }
    if let Ok(mut saved) = FOCUS.lock() {
        *saved = focuses;
    }
}

fn paint_labels(host: &dyn ClientHost, draw: &mut dyn DrawContext, me: [f64; 3], points: Vec<Waypoint>) -> Vec<(String, f32)> {
    let [screen_w, screen_h] = draw.size();
    // Prima i lontani, cosi' i vicini finiscono sopra.
    let mut points: Vec<(f64, Waypoint)> = points.into_iter().map(|p| (distance(me, centre(&p)), p)).collect();
    points.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut focuses = Vec::with_capacity(points.len());
    // Tutti i testi in UN solo pacchetto di disegni: piu' leggero di tante chiamate separate.
    let mut ops = Vec::new();
    for (dist, point) in points {
        // Un po' sopra il blocco, dove sta la testa.
        let mut at = centre(&point);
        at[1] += 1.5;
        let Some([nx, ny, _]) = host.project(at) else { continue };
        let x = (nx + 1.0) / 2.0 * screen_w;
        let y = (1.0 - ny) / 2.0 * screen_h;
        if !(0.0..=screen_w).contains(&x) || !(0.0..=screen_h).contains(&y) {
            continue;
        }
        let f = focus(x, y, screen_w, screen_h);
        let scale = SMALL_SCALE + (1.0 - SMALL_SCALE) * f;
        let alpha = FAINT_ALPHA + (255.0 - FAINT_ALPHA) * f;
        // Il rombo del colore del waypoint sul punto (piu' piccolo se non lo guardi).
        let r = 4.0 * scale;
        draw.quad([[x, y - r], [x + r, y], [x, y + r], [x - r, y]], with_alpha(point.color, alpha));
        // Le due righe centrate sopra il rombo, alla grandezza giusta (Push = sposta e rimpicciolisci).
        let lines = [(point.name.clone(), point.color), (format!("{dist:.0} m"), ui::WHITE)];
        let top = y - r - 3.0 - lines.len() as f32 * ui::LINE * scale;
        ops.push(GuiDraw::Push(vec![PoseOp::Translate(x.round(), top.round()), PoseOp::Scale(scale, scale)]));
        for (i, (text, color)) in lines.into_iter().enumerate() {
            let w = draw.text_width(&text);
            ops.push(GuiDraw::Text {
                text: Text::literal(text),
                x: (-w / 2.0).round() as i32,
                y: i as i32 * ui::LINE as i32,
                color: with_alpha(color, alpha),
                shadow: true,
            });
        }
        ops.push(GuiDraw::Pop);
        focuses.push((point.name, f));
    }
    if !ops.is_empty() {
        let _ = draw.gui_paint(&ops);
    }
    focuses
}

/// Nel mondo: un raggio colorato che sale dal waypoint (piu' tenue se non lo guardi).
pub fn draw_beams(host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    if !enabled(host, "waypoints") || !matches!(event.stage, RenderLevelStage::AfterTranslucentBlocks) {
        return;
    }
    let points = shown(host);
    if points.is_empty() {
        return;
    }
    let focuses = FOCUS.lock().map(|f| f.clone()).unwrap_or_default();
    let lines: Vec<WorldLine> = points
        .iter()
        .map(|point| {
            let [x, y, z] = centre(point);
            // Fuori dallo schermo l'etichetta non c'e': raggio tenue.
            let f = focuses.iter().find(|(name, _)| *name == point.name).map_or(0.0, |(_, f)| *f);
            let color = with_alpha(point.color, 80.0 + 80.0 * f);
            WorldLine::new([x, y - 0.5, z], [x, y + BEAM_HEIGHT, z], color, 2.0 + f, WorldDepth::Tested)
        })
        .collect();
    let _ = event.draw.lines(&lines);
}

/// Il centro del blocco del waypoint.
fn centre(point: &Waypoint) -> [f64; 3] {
    let [x, y, z] = point.pos;
    [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5]
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(name: &str) -> Waypoint {
        Waypoint { name: name.into(), dimension: "minecraft:overworld".into(), pos: [1, -64, 3], color: PALETTE[0], visible: true }
    }

    #[test]
    fn comandi() {
        assert_eq!(parse("wp add"), Some(Action::Add(None)));
        assert_eq!(parse("wp add Casa mia"), Some(Action::Add(Some("Casa mia".into()))));
        assert_eq!(parse("wp remove Casa mia"), Some(Action::Remove("Casa mia".into())));
        assert_eq!(parse("wp list"), Some(Action::List));
        assert_eq!(parse("wp remove"), Some(Action::Help));
        assert_eq!(parse("wp"), Some(Action::Help));
        assert_eq!(parse("tp 0 0 0"), None);
        assert_eq!(parse("wpx add"), None);
    }

    #[test]
    fn salva_e_rilegge() {
        let mut hidden = point("Miniera\u{e8} 2");
        hidden.visible = false;
        let points = vec![point("Casa"), hidden];
        assert_eq!(from_text(&to_text(&points)), points);
        assert!(from_text("rotta\t1\n").is_empty());
    }

    #[test]
    fn nomi_liberi() {
        assert_eq!(free_name(&[]), "Waypoint 1");
        assert_eq!(free_name(&[point("Waypoint 1"), point("waypoint 2")]), "Waypoint 3");
        assert_eq!(find(&[point("Casa")], "casa"), Some(0));
        assert_eq!(clean("  a\tb\nc  "), "abc");
    }
}
