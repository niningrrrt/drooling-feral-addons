//! **HogDrop**: il telefono (tasto H) per mandare fino a due pile di oggetti, oppure dei livelli di
//! esperienza, a un altro giocatore collegato. Chi riceve accetta o rifiuta; se rifiuta, tutto torna a
//! chi l'aveva mandato ("HogDrop refused"). Tra due invii alla stessa persona: 10 minuti.
//!
//! Qui c'e' quello che serve a TUTTE E DUE le parti: i "pacchetti" (i messaggi tra il gioco di chi
//! gioca e il server) e il colore del pallino del giocatore. Il resto sta in:
//! - `hogdrop_server.rs`: il server tiene gli oggetti "in viaggio", controlla e consegna;
//! - `hogdrop_client.rs`: il telefono (tasti, pagine, suoni);
//! - `hogdrop_phone.rs`: il telefono 3D in mano;
//! - `hogdrop_gui.rs`: il telefono nelle schermate (menu, inventario, esperienza, notifica).
//!
//! I pacchetti sono "facoltativi" (`optional`): un server senza questa mod non rifiuta nessuno, il
//! telefono resta solo vuoto.

use std::sync::OnceLock;

use mod_api::*;

use crate::{MOD_ID, hogdrop_client as client, hogdrop_server as server};

/// Quante pile si possono mandare insieme.
pub const MAX_STACKS: usize = 2;
/// Quanti livelli di esperienza al massimo per volta.
pub const MAX_LEVELS: i32 = 30;
/// Attesa tra due invii alla stessa persona.
pub const COOLDOWN_MS: u64 = 10 * 60 * 1000;
/// Dopo quanto un HogDrop senza risposta torna indietro da solo.
pub const EXPIRE_MS: u64 = 10 * 60 * 1000;

// ============================================================================ i pacchetti

/// Client -> server: "dammi la lista dei giocatori" (e gli HogDrop che mi aspettano).
#[derive(PayloadCodec, Clone, Debug)]
pub struct Ask {
    pub what: u8,
}

/// Una pila da mandare: la casella dell'inventario (0-35), quanti e che oggetto (per controllo).
#[derive(PayloadCodec, Clone, Debug)]
pub struct Entry {
    pub slot: u8,
    pub count: u8,
    pub item: String,
}

/// Client -> server: "manda questo a quel giocatore".
#[derive(PayloadCodec, Clone, Debug)]
pub struct SendDrop {
    pub to_hi: i64,
    pub to_lo: i64,
    pub items: Vec<Entry>,
    pub levels: i32,
}

/// Client -> server: la risposta di chi riceve.
#[derive(PayloadCodec, Clone, Debug)]
pub struct Answer {
    pub drop: i32,
    pub accept: bool,
}

/// Un giocatore nella lista del telefono; `wait` = secondi di attesa prima di potergli mandare altro.
#[derive(PayloadCodec, Clone, Debug)]
pub struct Contact {
    pub hi: i64,
    pub lo: i64,
    pub name: String,
    pub wait: i32,
}

/// Server -> client: la lista, chi sei tu e il tuo livello (il massimo dello slider).
#[derive(PayloadCodec, Clone, Debug)]
pub struct Contacts {
    pub you_hi: i64,
    pub you_lo: i64,
    pub level: i32,
    pub players: Vec<Contact>,
}

/// Server -> client: ti e' arrivato un HogDrop. Gli oggetti viaggiano come NBT (per disegnarli).
#[derive(PayloadCodec, Clone, Debug)]
pub struct Incoming {
    pub drop: i32,
    pub from: String,
    pub from_hi: i64,
    pub from_lo: i64,
    pub items: Vec<Vec<u8>>,
    pub levels: i32,
}

/// Server -> client: quell'HogDrop non c'e' piu' (scaduto o gia' risposto da un altro gioco).
#[derive(PayloadCodec, Clone, Debug)]
pub struct Gone {
    pub drop: i32,
}

/// Server -> client (a chi manda): com'e' andata. Vedi [`Outcome`].
#[derive(PayloadCodec, Clone, Debug)]
pub struct Sent {
    pub code: u8,
}

/// I risultati di un invio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Sent = 0,
    Cooldown = 1,
    Offline = 2,
    Changed = 3,
    Refused = 4,
    Accepted = 5,
    Invalid = 6,
}

static ASK: OnceLock<ToServer<Ask>> = OnceLock::new();
static SEND: OnceLock<ToServer<SendDrop>> = OnceLock::new();
static ANSWER: OnceLock<ToServer<Answer>> = OnceLock::new();
static CONTACTS: OnceLock<ToClient<Contacts>> = OnceLock::new();
static INCOMING: OnceLock<ToClient<Incoming>> = OnceLock::new();
static GONE: OnceLock<ToClient<Gone>> = OnceLock::new();
static SENT: OnceLock<ToClient<Sent>> = OnceLock::new();

fn id(name: &str) -> PayloadId {
    PayloadId(format!("{MOD_ID}:hogdrop_{name}"))
}

/// All'avvio: dichiara i pacchetti. Ogni pacchetto ha chi lo riceve (una funzione del server o del
/// client) e ci da' un "gettone" (`ToServer`/`ToClient`) con cui spedirlo.
pub fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let base = payloads.registrar("1");
    let mut view = base.optional();
    let _ = ASK.set(view.play_to_server_typed::<Ask>(id("ask"), |v, cx| server::on_ask(v, cx)));
    let _ = SEND.set(view.play_to_server_typed::<SendDrop>(id("send"), |v, cx| server::on_send(v, cx)));
    let _ = ANSWER.set(view.play_to_server_typed::<Answer>(id("answer"), |v, cx| server::on_answer(v, cx)));
    let _ = CONTACTS.set(view.play_to_client_typed::<Contacts>(id("contacts"), |v, cx| client::on_contacts(v, cx)));
    let _ = INCOMING.set(view.play_to_client_typed::<Incoming>(id("incoming"), |v, cx| client::on_incoming(v, cx)));
    let _ = GONE.set(view.play_to_client_typed::<Gone>(id("gone"), |v, cx| client::on_gone(v, cx)));
    let _ = SENT.set(view.play_to_client_typed::<Sent>(id("sent"), |v, cx| client::on_sent(v, cx)));
}

// Spedire. `Err` = il server non ha HogDrop (o non c'e' un server): niente di grave.

pub fn ask(host: &mut dyn ClientHost) -> bool {
    ASK.get().is_some_and(|t| t.send(host, &Ask { what: ASK_LIST }).is_ok())
}

/// Il saluto all'ingresso: "ho HogDrop" (cosi' gli altri mi vedono nella lista).
pub fn hello(host: &mut dyn ClientHost) -> bool {
    ASK.get().is_some_and(|t| t.send(host, &Ask { what: ASK_HELLO }).is_ok())
}

/// `Ask::what`: la lista dei giocatori, oppure solo il saluto.
pub const ASK_LIST: u8 = 0;
pub const ASK_HELLO: u8 = 1;

pub fn send(host: &mut dyn ClientHost, drop: &SendDrop) -> bool {
    SEND.get().is_some_and(|t| t.send(host, drop).is_ok())
}

pub fn answer(host: &mut dyn ClientHost, drop: i32, accept: bool) -> bool {
    ANSWER.get().is_some_and(|t| t.send(host, &Answer { drop, accept }).is_ok())
}

pub fn to_contacts(host: &mut dyn ServerHost, player: PlayerRef, v: &Contacts) {
    if let Some(t) = CONTACTS.get() {
        let _ = t.send(host, player, v);
    }
}

pub fn to_incoming(host: &mut dyn ServerHost, player: PlayerRef, v: &Incoming) {
    if let Some(t) = INCOMING.get() {
        let _ = t.send(host, player, v);
    }
}

pub fn to_gone(host: &mut dyn ServerHost, player: PlayerRef, drop: i32) {
    if let Some(t) = GONE.get() {
        let _ = t.send(host, player, &Gone { drop });
    }
}

pub fn to_sent(host: &mut dyn ServerHost, player: PlayerRef, code: Outcome) {
    if let Some(t) = SENT.get() {
        let _ = t.send(host, player, &Sent { code: code as u8 });
    }
}

// ============================================================================ UUID e colore

/// Un UUID (128 bit) diviso in due numeri da 64, perche' i pacchetti non hanno il tipo da 128.
pub fn split(uuid: u128) -> (i64, i64) {
    ((uuid >> 64) as u64 as i64, uuid as u64 as i64)
}

/// Il contrario di [`split`].
pub fn join(hi: i64, lo: i64) -> u128 {
    ((hi as u64 as u128) << 64) | (lo as u64 as u128)
}

/// Il colore (0xAARRGGBB) del pallino del giocatore nella barra dei giocatori: lo stesso conto del
/// gioco (`UUID.hashCode`, poi luminosita' 0,9).
pub fn dot_color(uuid: u128) -> u32 {
    let hilo = (uuid >> 64) as u64 ^ uuid as u64;
    let hash = ((hilo >> 32) as i32) ^ (hilo as i32);
    set_brightness(0xFF00_0000 | hash as u32, 0.9)
}

/// `ARGB.setBrightness` di Minecraft: stessa tinta, luminosita' `brightness`.
fn set_brightness(color: u32, brightness: f32) -> u32 {
    let [alpha, r, g, b] = color.to_be_bytes().map(i32::from);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let range = (max - min) as f32;
    let saturation = if max != 0 { range / max as f32 } else { 0.0 };
    let argb = |r: i32, g: i32, b: i32| u32::from_be_bytes([alpha as u8, r as u8, g as u8, b as u8]);
    let round = |v: f32| (v * 255.0).round() as i32;
    if saturation == 0.0 {
        let v = round(brightness);
        return argb(v, v, v);
    }
    let (cr, cg, cb) = ((max - r) as f32 / range, (max - g) as f32 / range, (max - b) as f32 / range);
    let mut hue = if r == max {
        cb - cg
    } else if g == max {
        2.0 + cr - cb
    } else {
        4.0 + cg - cr
    } / 6.0;
    if hue < 0.0 {
        hue += 1.0;
    }
    let segment = (hue - hue.floor()) * 6.0;
    let offset = segment - segment.floor();
    let primary = brightness * (1.0 - saturation);
    let secondary = brightness * (1.0 - saturation * offset);
    let tertiary = brightness * (1.0 - saturation * (1.0 - offset));
    let full = round(brightness);
    match segment as i32 {
        0 => argb(full, round(tertiary), round(primary)),
        1 => argb(round(secondary), full, round(primary)),
        2 => argb(round(primary), full, round(tertiary)),
        3 => argb(round(primary), round(secondary), full),
        4 => argb(round(tertiary), round(primary), full),
        5 => argb(full, round(primary), round(secondary)),
        _ => argb(r, g, b),
    }
}

/// Punti di esperienza per passare dal livello `level` al successivo (come il gioco).
pub fn xp_for_next(level: i32) -> i32 {
    if level >= 30 {
        112 + (level - 30) * 9
    } else if level >= 15 {
        37 + (level - 15) * 5
    } else {
        7 + level * 2
    }
}

/// I punti contenuti negli ultimi `levels` livelli di chi e' al livello `level`.
pub fn points_of_levels(level: i32, levels: i32) -> i32 {
    let from = (level - levels).max(0);
    (from..level).map(xp_for_next).sum()
}

/// L'ora (millisecondi dal 1970): i tempi di attesa valgono anche dopo un riavvio del server.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_avanti_e_indietro() {
        let u = 0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210u128;
        let (hi, lo) = split(u);
        assert_eq!(join(hi, lo), u);
    }

    #[test]
    fn colore_come_il_gioco() {
        // UUID.hashCode di (1 << 64 | 2) = 3 -> ARGB 0xFF000003 -> blu scurissimo portato a 0,9.
        let c = dot_color(0x0000_0001_0000_0000_0000_0000_0000_0002);
        assert_eq!(c >> 24, 0xFF);
        assert_eq!(c & 0xFF, 230);
    }

    #[test]
    fn punti_dei_livelli() {
        // Da 0 a 1: 7 punti; da 0 a 2: 7 + 9.
        assert_eq!(points_of_levels(1, 1), 7);
        assert_eq!(points_of_levels(2, 2), 16);
        assert_eq!(points_of_levels(30, 30), 1395);
        assert_eq!(points_of_levels(3, 10), points_of_levels(3, 3));
    }
}
