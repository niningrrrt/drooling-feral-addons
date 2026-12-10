//! Waypoint: punti che salvi tu, con un nome e un colore. Si vedono come un'etichetta sullo
//! schermo (nome e distanza) nel punto giusto del mondo, e come un raggio verticale colorato.
//!
//! Come si usano:
//! - **N** (B era gia' la ruota delle emote di Horizon): un waypoint dove sei ("Waypoint 1", "Waypoint 2"...).
//! - `/wp add [nome]`: lo stesso, con il nome che vuoi (se esiste gia', lo sposta qui).
//! - `/wp remove <nome>`, `/wp hide <nome>`, `/wp show <nome>`, `/wp list`.
//!
//! I comandi `/wp` restano sul tuo client: il server non li vede.
//!
//! Ogni mondo (o server) ha la sua lista, salvata in `horizon-mod-data/dfh_drooling_feral_addons/
//! waypoints/<mondo>.tsv` nella cartella del gioco: una riga per waypoint, campi separati da TAB.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use mod_api::prelude::*;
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
    List,
    /// `/wp` da solo o sbagliato: spieghiamo come si usa.
    Help,
}

/// I comandi da mostrare (colorati e completati con TAB) nella chat.
pub fn register_commands(event: &mut RegisterClientCommandsEvent<'_>) {
    for usage in [
        "wp add [name:text]",
        "wp remove <name:text>",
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
            Action::List => {
                list(host, &book.points);
                None
            }
            Action::Help => {
                say(host, "/wp add [name], /wp remove <name>, /wp show <name>, /wp hide <name>, /wp list", "gray");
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

/// Sull'HUD: per ogni waypoint davanti a te, un'etichetta col nome e la distanza nel suo punto.
pub fn draw_labels(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if !enabled(host, "waypoints") {
        return;
    }
    let Some(me) = ui::player_position(host) else { return };
    let [screen_w, screen_h] = draw.size();
    // Prima i lontani, cosi' i vicini finiscono sopra.
    let mut points: Vec<(f64, Waypoint)> =
        shown(host).into_iter().map(|p| (distance(me, centre(&p)), p)).collect();
    points.sort_by(|a, b| b.0.total_cmp(&a.0));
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
        let lines = [(point.name.clone(), point.color), (format!("{dist:.0} m"), ui::WHITE)];
        let [w, h] = ui::text_box_size(draw, &lines);
        // Un rombo del colore del waypoint sul punto, l'etichetta sopra.
        let diamond = [[x, y - 4.0], [x + 4.0, y], [x, y + 4.0], [x - 4.0, y]];
        draw.quad(diamond, point.color);
        ui::text_box(draw, [(x - w / 2.0).floor(), (y - h - 8.0).floor()], &lines);
    }
}

/// Nel mondo: un raggio colorato che sale dal waypoint.
pub fn draw_beams(host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    if !enabled(host, "waypoints") || !matches!(event.stage, RenderLevelStage::AfterTranslucentBlocks) {
        return;
    }
    let lines: Vec<WorldLine> = shown(host)
        .iter()
        .map(|point| {
            let [x, y, z] = centre(point);
            let color = point.color & 0x00FF_FFFF | 0xA000_0000;
            WorldLine::new([x, y - 0.5, z], [x, y + BEAM_HEIGHT, z], color, 3.0, WorldDepth::Tested)
        })
        .collect();
    if !lines.is_empty() {
        let _ = event.draw.lines(&lines);
    }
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
