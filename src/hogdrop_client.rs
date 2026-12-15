//! HogDrop, parte del CLIENT: lo stato del telefono e i passaggi tra le sue pagine.
//!
//! - H: tiri fuori il telefono (solo a mani vuote, anche la mano sinistra). W e S scorrono la lista
//!   dei giocatori (intanto non cammini), Invio / Spazio / clic sinistro sceglie. H lo rimette via.
//! - Scelto un giocatore, il telefono viene al centro: "Wire items", "Back", "Wire Experience".
//! - "Wire items" apre l'inventario con il telefono a destra: ci trascini fino a 2 pile, poi la spunta.
//! - "Wire Experience": uno slider da 0 a 30 livelli (non piu' dei tuoi), poi la spunta.
//! - Chi riceve vede il telefono con Accept / Refuse (anche se non l'aveva in mano).
//!
//! Gli hook delle schermate e del mouse possono solo GUARDARE il gioco (`&dyn ClientHost`): quello
//! che cambia il gioco (aprire schermate, spedire pacchetti) va in una coda e si fa nel tick o nel
//! fotogramma dopo, dove l'hook riceve `&mut dyn ClientHost`.

use std::sync::Mutex;

use mod_api::*;

use crate::MOD_ID;
use crate::hogdrop::{self, Contact, Contacts, Entry, Gone, Incoming, Outcome, SendDrop, Sent};

/// La pagina del telefono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// In tasca.
    Off,
    /// In mano, con la lista dei giocatori.
    List,
    /// Al centro: "Wire items", "Back", "Wire Experience".
    Menu,
    /// Inventario aperto con il telefono a destra.
    Items,
    /// Al centro, con lo slider dei livelli.
    Xp,
    /// Al centro: ti e' arrivato un HogDrop.
    Incoming,
    /// In mano un attimo con la spunta, poi in tasca.
    Sent,
}

/// Una pila messa nel telefono: la casella dell'inventario da cui viene (numero del giocatore e
/// numero nel menu aperto), quanti pezzi e com'era la pila.
#[derive(Clone, Debug)]
pub struct Pick {
    pub slot: u32,
    pub menu: usize,
    pub count: u32,
    pub stack: ItemStack,
}

/// Da dove arriva la pila che stai trascinando.
#[derive(Clone, Debug)]
pub enum DragFrom {
    Inventory { slot: u32, menu: usize },
    Phone(usize),
}

/// La pila che stai trascinando col mouse.
#[derive(Clone, Debug)]
pub struct Drag {
    pub stack: ItemStack,
    pub count: u32,
    pub from: DragFrom,
    pub start: [f32; 2],
    pub moved: bool,
}

/// Una pila che vola da un posto all'altro (animazione).
#[derive(Clone, Debug)]
pub struct Fly {
    pub stack: ItemStack,
    pub count: u32,
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub size: [f32; 2],
    pub start: u64,
    pub ms: f32,
    /// Il telefono (indice della pila) o l'inventario (numero nel menu): li' l'oggetto resta
    /// nascosto finche' non atterra.
    pub into_phone: Option<usize>,
    pub into_menu: Option<usize>,
}

/// Un HogDrop arrivato e non ancora risposto.
#[derive(Clone, Debug)]
pub struct Received {
    pub id: i32,
    pub from: String,
    pub items: Vec<ItemStack>,
    pub levels: i32,
}

/// Le cose da fare quando il gioco si puo' cambiare.
#[derive(Clone, Debug)]
enum Action {
    SendItems,
    SendXp,
    Answer(i32, bool),
}

pub struct State {
    pub page: Page,
    /// Quando il telefono e' arrivato in mano / quando ha iniziato a tornare in tasca.
    pub out_at: u64,
    pub away_at: Option<u64>,
    /// Quando la pagina al centro e' comparsa (per l'animazione).
    pub gui_at: u64,
    pub contacts: Vec<Contact>,
    pub contacts_at: u64,
    pub answered: bool,
    pub you: u128,
    pub level: i32,
    pub selected: usize,
    pub target: Option<(u128, String)>,
    pub picks: Vec<Pick>,
    pub drag: Option<Drag>,
    pub flies: Vec<Fly>,
    pub levels: i32,
    pub slider_held: bool,
    pub incoming: Vec<Received>,
    /// Gli HogDrop che hai chiuso con ESC: non si riaprono da soli (H li riapre).
    pub dismissed: Vec<i32>,
    pub sent_at: u64,
    /// Una nostra schermata e' aperta / l'inventario l'abbiamo aperto noi.
    pub screen_open: bool,
    pub inv_open: bool,
    nav: (i8, u64, u64),
    last_ask: u64,
    /// L'ultimo saluto al server (0 = mai, in questo mondo).
    hello_at: u64,
    actions: Vec<Action>,
    /// L'ultimo fotogramma: dove sta il mouse (gli hook del mouse lo ricevono, il disegno anche).
    pub mouse: [f32; 2],
}

impl State {
    const fn new() -> Self {
        Self {
            page: Page::Off,
            out_at: 0,
            away_at: None,
            gui_at: 0,
            contacts: Vec::new(),
            contacts_at: 0,
            answered: false,
            you: 0,
            level: 0,
            selected: 0,
            target: None,
            picks: Vec::new(),
            drag: None,
            flies: Vec::new(),
            levels: 0,
            slider_held: false,
            incoming: Vec::new(),
            dismissed: Vec::new(),
            sent_at: 0,
            screen_open: false,
            inv_open: false,
            nav: (0, 0, 0),
            last_ask: 0,
            hello_at: 0,
            actions: Vec::new(),
            mouse: [0.0; 2],
        }
    }

    /// I secondi di attesa di un giocatore della lista, contando il tempo passato dalla risposta.
    pub fn wait_left(&self, contact: &Contact, now: u64) -> i32 {
        let passed = (now.saturating_sub(self.contacts_at) / 1000) as i32;
        (contact.wait - passed).max(0)
    }

    /// Quanti pezzi di quella casella sono gia' nel telefono.
    pub fn picked_from(&self, menu: usize) -> u32 {
        self.picks.iter().filter(|p| p.menu == menu).map(|p| p.count).sum()
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

/// Apre la scatola dello stato e lo passa a `f` (vedi il `Mutex` in hogdrop_server.rs).
pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().ok().map(|mut s| f(&mut s))
}

pub fn page() -> Page {
    with(|s| s.page).unwrap_or(Page::Off)
}

/// Il telefono e' in mano (o sta arrivando / tornando): niente camminare, niente clic nel mondo.
pub fn in_hand() -> bool {
    matches!(page(), Page::List | Page::Sent)
}

/// Una pagina al centro dello schermo (la nostra schermata).
pub fn on_screen() -> bool {
    matches!(page(), Page::Menu | Page::Xp | Page::Incoming)
}

// ============================================================================ suoni

pub const CLICK: &str = "dfh_drooling_feral_addons:hogdrop.click";
pub const DRAWER: &str = "dfh_drooling_feral_addons:hogdrop.drawer_open";
const RECEIVED: &str = "dfh_drooling_feral_addons:hogdrop.received";
const EXPERIENCE: &str = "dfh_drooling_feral_addons:hogdrop.experience";
const DENY: &str = "minecraft:block.note_block.bass";

pub fn sound(host: &dyn ClientHost, id: &str) {
    let _ = host.play_local_sound(&SoundPlay::ui(id), 0);
}

fn deny(host: &dyn ClientHost) {
    let mut play = SoundPlay::ui(DENY);
    play.pitch = 0.6;
    play.volume = 0.6;
    let _ = host.play_local_sound(&play, 0);
}

// ============================================================================ mani vuote

/// Niente in mano, ne' nella destra ne' nella sinistra.
fn hands_empty(host: &dyn ClientHost) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(living) = host.living(player.entity()) else { return false };
    if living.alive(host) == Some(false) {
        return false;
    }
    [EquipmentSlot::MainHand, EquipmentSlot::OffHand].iter().all(|slot| living.equipment(host, *slot).is_none())
}

// ============================================================================ il tick

/// Il tasto H.
fn press_h(host: &mut dyn ClientHost, now: u64) {
    let page = page();
    match page {
        Page::Off => {
            let pending = with(|s| !s.incoming.is_empty()).unwrap_or(false);
            if pending {
                go(Page::Incoming, now);
            } else if !hands_empty(host) {
                deny(host);
            } else {
                with(|s| {
                    s.page = Page::List;
                    s.out_at = now;
                    s.away_at = None;
                    s.answered = false;
                    s.last_ask = now;
                });
                hogdrop::ask(host);
            }
        }
        Page::List => put_away(now),
        _ => {}
    }
}

/// Il telefono torna in tasca (con l'animazione).
fn put_away(now: u64) {
    with(|s| {
        if matches!(s.page, Page::List | Page::Sent) {
            s.away_at = Some(now);
        }
        s.page = Page::Off;
        s.picks.clear();
        s.drag = None;
        s.flies.clear();
        s.slider_held = false;
    });
}

/// Cambia pagina. Le schermate si aprono/chiudono nel tick.
pub fn go(page: Page, now: u64) {
    with(|s| {
        let was = s.page;
        s.page = page;
        match page {
            Page::List => {
                if !matches!(was, Page::List | Page::Sent) {
                    s.out_at = now;
                }
                s.away_at = None;
                s.picks.clear();
                s.drag = None;
                s.flies.clear();
            }
            Page::Menu | Page::Xp | Page::Incoming => {
                s.gui_at = now;
                if page == Page::Xp {
                    s.levels = 0;
                }
                if page == Page::Menu {
                    s.picks.clear();
                    s.drag = None;
                    s.flies.clear();
                }
            }
            Page::Items => {
                s.picks.clear();
                s.drag = None;
                s.flies.clear();
                s.gui_at = now;
            }
            Page::Sent => {
                s.sent_at = now;
                s.out_at = now;
                s.away_at = None;
            }
            Page::Off => {}
        }
    });
}

/// L'inventario del giocatore e' la schermata aperta?
fn inventory_showing(host: &dyn ClientHost) -> bool {
    host.observed_screen_id().is_some_and(|id| id.id == "inventory")
}

/// A ogni tick: tasto H, mani vuote, schermate da aprire o chiudere, lista da aggiornare.
pub fn tick(host: &mut dyn ClientHost) {
    let now = host.millis();
    while host.consume_click(MOD_ID, "hogdrop") {
        press_h(host, now);
    }
    flush(host);
    // Il saluto al server (all'ingresso e poi ogni minuto): "ho HogDrop".
    let hello = with(|s| s.hello_at).unwrap_or(0);
    if hello == 0 || now.saturating_sub(hello) > 60_000 {
        // Fuori da un mondo l'invio fallisce: si riprova al tick dopo.
        if hogdrop::hello(host) {
            with(|s| s.hello_at = now.max(1));
        }
    }
    let page = page();
    // Con qualcosa in mano il telefono torna in tasca.
    if page == Page::List && !hands_empty(host) {
        put_away(now);
    }
    if page == Page::Sent && now.saturating_sub(with(|s| s.sent_at).unwrap_or(0)) > 900 {
        put_away(now);
    }
    // Lista aggiornata ogni 3 secondi mentre la guardi.
    if page == Page::List && now.saturating_sub(with(|s| s.last_ask).unwrap_or(0)) > 3000 {
        with(|s| s.last_ask = now);
        hogdrop::ask(host);
    }
    // Un HogDrop arrivato: il telefono compare da solo, appena non c'e' un'altra schermata.
    let fresh = with(|s| s.incoming.iter().any(|r| !s.dismissed.contains(&r.id))).unwrap_or(false);
    if fresh && matches!(page, Page::Off | Page::List) && host.observed_screen_id().is_none() {
        go(Page::Incoming, now);
    }
    screens(host, now);
}

/// Mette le schermate d'accordo con la pagina. Se una nostra schermata e' sparita senza che
/// l'abbiamo chiusa noi, l'ha chiusa il giocatore (ESC): si torna indietro di una pagina.
fn screens(host: &mut dyn ClientHost, now: u64) {
    let (page, screen_open, inv_open) = with(|s| (s.page, s.screen_open, s.inv_open)).unwrap_or((Page::Off, false, false));
    match page {
        Page::Menu | Page::Xp | Page::Incoming => {
            if inv_open {
                if inventory_showing(host) {
                    host.close_screen();
                }
                with(|s| s.inv_open = false);
            }
            if !screen_open {
                if host.mod_screen() == Some(MOD_ID) || host.mod_screen_open(MOD_ID) {
                    with(|s| {
                        s.screen_open = true;
                        s.gui_at = now;
                    });
                } else if page == Page::Incoming {
                    // C'e' un'altra schermata: riproviamo quando si chiude.
                    with(|s| s.page = Page::Off);
                }
            } else if host.mod_screen() != Some(MOD_ID) {
                with(|s| s.screen_open = false);
                match page {
                    Page::Menu => go(Page::List, now),
                    Page::Xp => go(Page::Menu, now),
                    _ => {
                        with(|s| {
                            let ids: Vec<i32> = s.incoming.iter().map(|r| r.id).collect();
                            s.dismissed.extend(ids);
                        });
                        go(Page::Off, now);
                    }
                }
            }
        }
        Page::Items => {
            if screen_open {
                host.mod_screen_close(MOD_ID);
                with(|s| s.screen_open = false);
            }
            if !inv_open {
                if host.open_inventory() {
                    with(|s| s.inv_open = true);
                } else {
                    go(Page::Menu, now);
                }
            } else if !inventory_showing(host) {
                with(|s| s.inv_open = false);
                go(Page::Menu, now);
            }
        }
        Page::Off | Page::List | Page::Sent => {
            if screen_open {
                host.mod_screen_close(MOD_ID);
                with(|s| s.screen_open = false);
            }
            if inv_open {
                if inventory_showing(host) {
                    host.close_screen();
                }
                with(|s| s.inv_open = false);
            }
        }
    }
}

// ============================================================================ tasti con il telefono in mano

/// W e S scorrono la lista (tenendo premuto continua a scorrere); intanto non si cammina.
pub fn movement(host: &dyn ClientHost, ev: &mut MovementInputEvent) {
    if !in_hand() {
        return;
    }
    let now = host.millis();
    let dir = i8::from(ev.backward_key) - i8::from(ev.forward_key);
    with(|s| {
        let (old, since, last) = s.nav;
        let step = if dir == 0 {
            s.nav = (0, 0, 0);
            false
        } else if dir != old {
            s.nav = (dir, now, now);
            true
        } else if now.saturating_sub(since) > 350 && now.saturating_sub(last) > 110 {
            s.nav = (dir, since, now);
            true
        } else {
            false
        };
        if step && s.page == Page::List && !s.contacts.is_empty() {
            let n = s.contacts.len() as i32;
            s.selected = ((s.selected as i32 + i32::from(dir)).rem_euclid(n)) as usize;
        }
    });
    ev.forward = 0.0;
    ev.strafe = 0.0;
    ev.jump = false;
    ev.sprint = false;
    ev.forward_key = false;
    ev.backward_key = false;
    ev.left_key = false;
    ev.right_key = false;
}

/// Invio o Spazio con il telefono in mano: sceglie il giocatore.
pub fn key(host: &mut dyn ClientHost, ev: &InputKeyEvent<'_>) {
    if ev.action != KeyAction::Press || page() != Page::List || !in_hand() {
        return;
    }
    let enter = matches!(ev.key, "key.keyboard.enter" | "key.keyboard.keypad.enter");
    if host.observed_screen_id().is_some() {
        // In Horizon INVIO apre la chat, e il gioco lo gestisce PRIMA di noi: con il telefono
        // in mano non c'era nessuna schermata, quindi quella appena aperta va richiusa.
        if !enter || host.mod_screen().is_some() {
            return;
        }
        host.close_screen();
    }
    if enter || ev.key == "key.keyboard.space" {
        select(host);
    }
}

/// Clic sinistro con il telefono in mano: sceglie. Nessun clic arriva al mondo (niente colpi,
/// niente blocchi rotti o usati).
pub fn interaction(host: &mut dyn ClientHost, ev: &InteractionKeyMappingTriggeredEvent) -> Flow {
    if !in_hand() {
        return Flow::Continue;
    }
    if ev.key == InteractionKey::Attack && ev.attempt == InteractionAttempt::Press && page() == Page::List {
        select(host);
    }
    Flow::Cancel
}

fn select(host: &mut dyn ClientHost) {
    let now = host.millis();
    let chosen = with(|s| {
        let c = s.contacts.get(s.selected)?.clone();
        Some((hogdrop::join(c.hi, c.lo), c.name.clone(), s.wait_left(&c, now)))
    })
    .flatten();
    let Some((uuid, name, wait)) = chosen else { return };
    if wait > 0 {
        deny(host);
        return;
    }
    sound(host, DRAWER);
    with(|s| s.target = Some((uuid, name)));
    go(Page::Menu, now);
}

// ============================================================================ azioni (dalle schermate)

pub fn send_items() {
    with(|s| s.actions.push(Action::SendItems));
}

pub fn send_xp() {
    with(|s| s.actions.push(Action::SendXp));
}

pub fn answer(id: i32, accept: bool) {
    with(|s| s.actions.push(Action::Answer(id, accept)));
}

/// Fa le azioni in coda (dal tick e da ogni fotogramma).
pub fn flush(host: &mut dyn ClientHost) {
    let actions = with(|s| std::mem::take(&mut s.actions)).unwrap_or_default();
    let now = host.millis();
    for action in actions {
        match action {
            Action::SendItems => {
                let built = with(|s| {
                    let (to, _) = s.target.clone()?;
                    let items: Vec<(u32, u32, ItemStack)> = s.picks.iter().map(|p| (p.slot, p.count, p.stack.clone())).collect();
                    Some((to, items))
                })
                .flatten();
                let Some((to, items)) = built else { continue };
                if items.is_empty() {
                    continue;
                }
                let (to_hi, to_lo) = hogdrop::split(to);
                let items = items
                    .into_iter()
                    .map(|(slot, count, stack)| Entry { slot: slot as u8, count: count.min(255) as u8, item: stack.item().id(&*host) })
                    .collect();
                hogdrop::send(host, &SendDrop { to_hi, to_lo, items, levels: 0 });
                go(Page::Sent, now);
            }
            Action::SendXp => {
                let built = with(|s| Some((s.target.clone()?.0, s.levels))).flatten();
                let Some((to, levels)) = built else { continue };
                if levels <= 0 {
                    continue;
                }
                let (to_hi, to_lo) = hogdrop::split(to);
                hogdrop::send(host, &SendDrop { to_hi, to_lo, items: Vec::new(), levels });
                go(Page::Sent, now);
            }
            Action::Answer(id, accept) => {
                hogdrop::answer(host, id, accept);
                let more = with(|s| {
                    s.incoming.retain(|r| r.id != id);
                    !s.incoming.is_empty()
                })
                .unwrap_or(false);
                if more {
                    go(Page::Incoming, now);
                } else {
                    go(Page::Off, now);
                }
            }
        }
    }
}

// ============================================================================ pacchetti dal server

pub fn on_contacts(v: Contacts, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let now = cx.client_host().map(|h| h.millis()).unwrap_or(0);
    with(|s| {
        // La lista resta nello stesso ordine: teniamo scelto lo stesso giocatore.
        let chosen = s.contacts.get(s.selected).map(|c| (c.hi, c.lo));
        s.you = hogdrop::join(v.you_hi, v.you_lo);
        s.level = v.level;
        s.contacts = v.players;
        s.contacts_at = now;
        s.answered = true;
        s.selected = chosen
            .and_then(|(hi, lo)| s.contacts.iter().position(|c| c.hi == hi && c.lo == lo))
            .unwrap_or(s.selected.min(s.contacts.len().saturating_sub(1)));
    });
    Ok(())
}

pub fn on_incoming(v: Incoming, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(host) = cx.client_host() else { return Ok(()) };
    let items: Vec<ItemStack> = v
        .items
        .iter()
        .filter_map(|bytes| match Tag::from_network_bytes(bytes, None) {
            Ok((Tag::Compound(c), _)) => ItemStack::from_nbt(&*host, &c),
            _ => None,
        })
        .collect();
    let fresh = with(|s| {
        if s.incoming.iter().any(|r| r.id == v.drop) {
            return false;
        }
        s.incoming.push(Received { id: v.drop, from: v.from.clone(), items: items.clone(), levels: v.levels });
        true
    })
    .unwrap_or(false);
    if fresh {
        if !items.is_empty() {
            sound(&*host, RECEIVED);
        }
        if v.levels > 0 {
            sound(&*host, EXPERIENCE);
        }
    }
    Ok(())
}

pub fn on_gone(v: Gone, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let now = cx.client_host().map(|h| h.millis()).unwrap_or(0);
    let empty = with(|s| {
        s.incoming.retain(|r| r.id != v.drop);
        s.incoming.is_empty() && s.page == Page::Incoming
    })
    .unwrap_or(false);
    if empty {
        go(Page::Off, now);
    }
    Ok(())
}

pub fn on_sent(v: Sent, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    // Un invio non riuscito (attesa, giocatore uscito...): il server lo scrive sopra la barra.
    // Qui aggiorniamo solo la lista, se il telefono e' in mano.
    if v.code == Outcome::Cooldown as u8 && page() == Page::List {
        if let Ok(host) = cx.client_host() {
            hogdrop::ask(host);
        }
    }
    Ok(())
}

/// Uscendo dal mondo il telefono torna in tasca e si scorda tutto.
pub fn reset() {
    with(|s| *s = State::new());
}
