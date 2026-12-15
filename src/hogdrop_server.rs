//! HogDrop, parte del SERVER (anche quella dentro il giocatore singolo).
//!
//! Quando qualcuno manda un HogDrop, il server toglie SUBITO oggetti/livelli a chi manda e li tiene
//! "in viaggio" finche' chi riceve risponde. Cosi' nessuno puo' duplicare niente, e se chi riceve
//! rifiuta (o non risponde entro 10 minuti) tutto torna indietro. Se chi deve riavere le cose non e'
//! collegato, le riceve appena rientra.
//!
//! Tutto questo sta anche in un file nella cartella del mondo
//! (`world/dfh_drooling_feral_addons/hogdrop.dat`): un riavvio del server non perde niente.
//! Il file si riscrive solo quando cambia qualcosa (un invio, una risposta): mai a ogni tick.

use std::path::PathBuf;
use std::sync::Mutex;

use mod_api::*;

use mod_api::text::TextStyle;

use crate::hogdrop::{self, Answer, Ask, Contact, Contacts, Incoming, Outcome, SendDrop};

/// Un HogDrop in viaggio.
struct Drop {
    id: i32,
    from: u128,
    from_name: String,
    to: u128,
    items: Vec<ItemStack>,
    levels: i32,
    points: i32,
    born: u64,
}

/// Cose da restituire a qualcuno che non era collegato.
struct Back {
    owner: u128,
    items: Vec<ItemStack>,
    /// I livelli da ridare: tornano come livelli (esatti), non come punti, cosi' chi li
    /// riprende torna proprio dov'era (con i punti il gioco arrotonda e puo' mancarne uno).
    levels: i32,
}

#[derive(Default)]
struct State {
    loaded: bool,
    file: Option<PathBuf>,
    next: i32,
    drops: Vec<Drop>,
    backs: Vec<Back>,
    /// (chi manda, a chi, fino a quando non puo').
    cooldowns: Vec<(u128, u128, u64)>,
    /// Chi ha HogDrop (ha salutato da quando e' entrato): solo loro sono nella lista.
    /// La mod e' facoltativa: senza, nessuno potrebbe accettare.
    have: Vec<u128>,
    ticks: u32,
}

// `Mutex`: una scatola con un lucchetto. Per toccare lo stato bisogna aprirla (`lock()`), cosi' due
// parti del programma non lo cambiano insieme. Il lucchetto si richiude da solo a fine blocco.
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Apre la scatola e passa lo stato a `f`, caricandolo dal file la prima volta.
fn with<R>(host: &dyn ServerHost, f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut guard = STATE.lock().ok()?;
    let state = guard.get_or_insert_with(State::default);
    if !state.loaded {
        load(host, state);
    }
    Some(f(state))
}

// ============================================================================ hook del server

/// Il server parte (o si apre un mondo in giocatore singolo): si rilegge il file di QUEL mondo.
pub fn started(host: &mut dyn ServerHost) {
    if let Ok(mut guard) = STATE.lock() {
        *guard = None;
    }
    let _ = with(host, |_| ());
}

/// Il server si ferma: si scorda tutto (e' gia' nel file).
pub fn stopped() {
    if let Ok(mut guard) = STATE.lock() {
        *guard = None;
    }
}

/// Una volta al secondo: gli HogDrop scaduti tornano indietro, le attese finite si cancellano.
pub fn tick(host: &mut dyn ServerHost) {
    let expired: Vec<Drop> = with(host, |s| {
        s.ticks += 1;
        if s.ticks % 20 != 0 {
            return Vec::new();
        }
        let now = hogdrop::now_ms();
        s.cooldowns.retain(|c| c.2 > now);
        let (old, keep): (Vec<Drop>, Vec<Drop>) = s.drops.drain(..).partition(|d| now.saturating_sub(d.born) > hogdrop::EXPIRE_MS);
        s.drops = keep;
        old
    })
    .unwrap_or_default();
    if expired.is_empty() {
        return;
    }
    for drop in expired {
        if let Some(target) = online(host, drop.to) {
            hogdrop::to_gone(host, target, drop.id);
        }
        give_back(host, drop.from, drop.items, drop.levels, true);
    }
    save(host);
}

/// Qualcuno entra: gli ridiamo quello che era tornato indietro mentre era fuori.
pub fn logged_in(host: &mut dyn ServerHost, uuid: u128) {
    let mine: Vec<Back> = with(host, |s| {
        // Finche' il suo gioco non saluta, non sappiamo se ha HogDrop.
        s.have.retain(|u| *u != uuid);
        let (mine, rest): (Vec<Back>, Vec<Back>) = s.backs.drain(..).partition(|b| b.owner == uuid);
        s.backs = rest;
        mine
    })
    .unwrap_or_default();
    if mine.is_empty() {
        return;
    }
    for back in mine {
        give_back(host, back.owner, back.items, back.levels, true);
    }
    save(host);
}

// ============================================================================ i pacchetti dal client

/// "Dammi la lista": tutti i giocatori collegati tranne te, con l'attesa di ognuno. Poi gli
/// HogDrop che ti aspettano (se il tuo gioco se li era persi, es. eri appena entrato).
pub fn on_ask(v: Ask, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    let Ok(host) = cx.server_host() else { return Ok(()) };
    let now = hogdrop::now_ms();
    let have = with(host, |s| {
        if !s.have.contains(&me.uuid()) {
            s.have.push(me.uuid());
        }
        s.have.clone()
    })
    .unwrap_or_default();
    if v.what == hogdrop::ASK_HELLO {
        // Il saluto all'ingresso: solo gli HogDrop che ti aspettano.
        let pending: Vec<i32> = with(host, |s| s.drops.iter().filter(|d| d.to == me.uuid()).map(|d| d.id).collect()).unwrap_or_default();
        for id in pending {
            notify(host, id);
        }
        return Ok(());
    }
    let level = me.experience(host).map(|x| x.level).unwrap_or(0);
    let players: Vec<(u128, String)> = host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| p.uuid() != me.uuid() && have.contains(&p.uuid()) && !p.is_fake(host).unwrap_or(false))
        .map(|p| (p.uuid(), p.name(host).unwrap_or_default()))
        .collect();
    let (waits, pending) = with(host, |s| {
        let waits: Vec<i32> = players
            .iter()
            .map(|(uuid, _)| {
                s.cooldowns
                    .iter()
                    .find(|c| c.0 == me.uuid() && c.1 == *uuid)
                    .map(|c| (c.2.saturating_sub(now) / 1000) as i32 + 1)
                    .unwrap_or(0)
            })
            .collect();
        let pending: Vec<i32> = s.drops.iter().filter(|d| d.to == me.uuid()).map(|d| d.id).collect();
        (waits, pending)
    })
    .unwrap_or_default();
    let (you_hi, you_lo) = hogdrop::split(me.uuid());
    let mut contacts = Contacts { you_hi, you_lo, level, players: Vec::new() };
    for ((uuid, name), wait) in players.into_iter().zip(waits) {
        let (hi, lo) = hogdrop::split(uuid);
        contacts.players.push(Contact { hi, lo, name, wait });
    }
    hogdrop::to_contacts(host, me, &contacts);
    for id in pending {
        notify(host, id);
    }
    Ok(())
}

/// "Manda questo": controlli, poi gli oggetti passano dall'inventario di chi manda al "viaggio".
pub fn on_send(v: SendDrop, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    let Ok(host) = cx.server_host() else { return Ok(()) };
    let outcome = try_send(host, me, &v);
    hogdrop::to_sent(host, me, outcome);
    let line = match outcome {
        Outcome::Cooldown => {
            let to = hogdrop::join(v.to_hi, v.to_lo);
            let left = with(host, |s| {
                s.cooldowns.iter().find(|c| c.0 == me.uuid() && c.1 == to).map(|c| c.2.saturating_sub(hogdrop::now_ms()))
            })
            .flatten()
            .unwrap_or(0)
                / 1000;
            Some(format!("HogDrop: {}:{:02}", left / 60, left % 60))
        }
        Outcome::Offline => Some("HogDrop: offline".to_string()),
        Outcome::Changed | Outcome::Invalid => Some("HogDrop failed".to_string()),
        _ => None,
    };
    if let Some(line) = line {
        let _ = me.action_bar(host, styled(&line, "red"));
    }
    Ok(())
}

fn try_send(host: &mut dyn ServerHost, me: PlayerRef, v: &SendDrop) -> Outcome {
    let to = hogdrop::join(v.to_hi, v.to_lo);
    if to == me.uuid() || v.items.len() > hogdrop::MAX_STACKS || !(0..=hogdrop::MAX_LEVELS).contains(&v.levels) {
        return Outcome::Invalid;
    }
    if v.items.is_empty() && v.levels == 0 {
        return Outcome::Invalid;
    }
    let Some(target) = online(host, to) else { return Outcome::Offline };
    if !with(host, |s| s.have.contains(&to)).unwrap_or(false) {
        return Outcome::Offline;
    }
    let now = hogdrop::now_ms();
    let blocked = with(host, |s| s.cooldowns.iter().any(|c| c.0 == me.uuid() && c.1 == to && c.2 > now)).unwrap_or(true);
    if blocked {
        return Outcome::Cooldown;
    }
    // Le pile: casella giusta, stesso oggetto di quando hai cliccato, abbastanza pezzi.
    let mut plan: Vec<(u32, ItemStack, u32)> = Vec::new();
    for entry in &v.items {
        let slot = u32::from(entry.slot);
        if slot >= 36 || entry.count == 0 || plan.iter().any(|p| p.0 == slot) {
            return Outcome::Invalid;
        }
        let Some(stack) = me.inventory_slots(host).and_then(|all| all.into_iter().find(|(i, _)| *i == slot)).map(|(_, s)| s) else { return Outcome::Changed };
        if stack.item().id(host) != entry.item || stack.count() < u32::from(entry.count) {
            return Outcome::Changed;
        }
        plan.push((slot, stack, u32::from(entry.count)));
    }
    let level = me.experience(host).map(|x| x.level).unwrap_or(0);
    if v.levels > level {
        return Outcome::Changed;
    }
    // Si toglie davvero.
    let mut items = Vec::new();
    for (slot, stack, count) in plan {
        let left = stack.count() - count;
        let rest = if left == 0 {
            None
        } else {
            let mut rest = stack.clone();
            if rest.set_count(left).is_err() {
                return Outcome::Invalid;
            }
            Some(rest)
        };
        let mut taken = stack;
        if taken.set_count(count).is_err() || me.set_inventory_slot(host, slot, rest).is_err() {
            // Le pile gia' tolte tornano: niente va perso.
            give_back(host, me.uuid(), items, 0, false);
            return Outcome::Changed;
        }
        items.push(taken);
    }
    let points = hogdrop::points_of_levels(level, v.levels);
    if v.levels > 0 {
        let _ = me.give_levels(host, -v.levels);
    }
    let from_name = me.name(host).unwrap_or_default();
    let id = with(host, |s| {
        s.next = s.next.wrapping_add(1).max(1);
        let id = s.next;
        s.drops.push(Drop { id, from: me.uuid(), from_name, to, items, levels: v.levels, points, born: now });
        s.cooldowns.retain(|c| !(c.0 == me.uuid() && c.1 == to));
        s.cooldowns.push((me.uuid(), to, now + hogdrop::COOLDOWN_MS));
        id
    })
    .unwrap_or(0);
    save(host);
    let _ = target;
    notify(host, id);
    Outcome::Sent
}

/// La risposta di chi riceve.
pub fn on_answer(v: Answer, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    let Ok(host) = cx.server_host() else { return Ok(()) };
    let drop = with(host, |s| {
        let at = s.drops.iter().position(|d| d.id == v.drop && d.to == me.uuid())?;
        Some(s.drops.remove(at))
    })
    .flatten();
    let Some(drop) = drop else {
        hogdrop::to_gone(host, me, v.drop);
        return Ok(());
    };
    if v.accept {
        let mut given = true;
        for stack in &drop.items {
            given &= me.give_stack(host, stack.clone()).is_ok();
        }
        if drop.points > 0 {
            given &= me.give_experience_points(host, drop.points as u32);
        }
        if !given {
            // Non doveva succedere (es. sei morto proprio adesso): quello che manca torna a chi
            // l'ha mandato, cosi' almeno non sparisce.
            let _ = drop.id;
        }
        if let Some(sender) = online(host, drop.from) {
            let _ = sender.action_bar(host, styled("HogDrop accepted", "green"));
            hogdrop::to_sent(host, sender, Outcome::Accepted);
        }
    } else {
        give_back(host, drop.from, drop.items, drop.levels, true);
    }
    save(host);
    Ok(())
}

// ============================================================================ aiutanti

/// Il giocatore collegato con quell'UUID.
fn online(host: &dyn ServerHost, uuid: u128) -> Option<PlayerRef> {
    host.players().server_players().into_iter().find(|p| p.uuid() == uuid)
}

/// Manda a chi riceve il pacchetto "ti e' arrivato un HogDrop" (per disegnare gli oggetti).
fn notify(host: &mut dyn ServerHost, id: i32) {
    let found = with(host, |s| {
        s.drops.iter().find(|d| d.id == id).map(|d| (d.to, d.from, d.from_name.clone(), d.items.clone(), d.levels))
    })
    .flatten();
    let Some((to, from, from_name, items, levels)) = found else { return };
    let Some(target) = online(host, to) else { return };
    let items = items
        .iter()
        .filter_map(|stack| stack.to_nbt(host))
        .filter_map(|nbt| Tag::Compound(nbt).to_network_bytes().ok())
        .collect();
    let (from_hi, from_lo) = hogdrop::split(from);
    hogdrop::to_incoming(host, target, &Incoming { drop: id, from: from_name, from_hi, from_lo, items, levels });
}

/// Restituisce oggetti e punti a `owner`: subito se e' collegato (e vivo), altrimenti al suo rientro.
/// `refused` = dirgli "HogDrop refused".
fn give_back(host: &mut dyn ServerHost, owner: u128, items: Vec<ItemStack>, levels: i32, refused: bool) {
    if items.is_empty() && levels <= 0 {
        return;
    }
    if let Some(player) = online(host, owner) {
        let alive = host.living(player.entity()).and_then(|l| l.alive(host)).unwrap_or(false);
        if alive {
            let mut left = Vec::new();
            for stack in items {
                if player.give_stack(host, stack.clone()).is_err() {
                    left.push(stack);
                }
            }
            let levels = if levels > 0 && !player.give_levels(host, levels) { levels } else { 0 };
            if refused {
                let _ = player.action_bar(host, styled("HogDrop refused", "red"));
                hogdrop::to_sent(host, player, Outcome::Refused);
            }
            if left.is_empty() && levels == 0 {
                return;
            }
            let _ = with(host, |s| s.backs.push(Back { owner, items: left, levels }));
            return;
        }
    }
    let _ = with(host, |s| s.backs.push(Back { owner, items, levels }));
}

fn styled(line: &str, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    Text::literal(line).with_style(style)
}

// ============================================================================ il file

fn path(host: &dyn ServerHost) -> Option<PathBuf> {
    Some(host.world_dir()?.join(crate::MOD_ID).join("hogdrop.dat"))
}

fn uuid_tag(uuid: u128) -> Tag {
    let (hi, lo) = hogdrop::split(uuid);
    Tag::LongArray(vec![hi, lo])
}

fn tag_uuid(tag: Option<&Tag>) -> Option<u128> {
    match tag? {
        Tag::LongArray(v) if v.len() == 2 => Some(hogdrop::join(v[0], v[1])),
        _ => None,
    }
}

fn int(tag: Option<&Tag>) -> i32 {
    match tag {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

fn long(tag: Option<&Tag>) -> u64 {
    match tag {
        Some(Tag::Long(v)) => *v as u64,
        _ => 0,
    }
}

fn items_tag(host: &dyn ServerHost, items: &[ItemStack]) -> Tag {
    Tag::List(items.iter().filter_map(|s| s.to_nbt(host)).map(Tag::Compound).collect())
}

fn tag_items(host: &dyn ServerHost, tag: Option<&Tag>) -> Vec<ItemStack> {
    match tag {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                Tag::Compound(c) => ItemStack::from_nbt(host, c),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Scrive tutto nel file del mondo.
fn save(host: &dyn ServerHost) {
    let built = with(host, |s| {
        let file = s.file.clone()?;
        let mut root = Compound::new();
        root.insert("Next".into(), Tag::Int(s.next));
        let drops = s
            .drops
            .iter()
            .map(|d| {
                let mut c = Compound::new();
                c.insert("Id".into(), Tag::Int(d.id));
                c.insert("From".into(), uuid_tag(d.from));
                c.insert("FromName".into(), Tag::String(d.from_name.as_str().into()));
                c.insert("To".into(), uuid_tag(d.to));
                c.insert("Items".into(), items_tag(host, &d.items));
                c.insert("Levels".into(), Tag::Int(d.levels));
                c.insert("Points".into(), Tag::Int(d.points));
                c.insert("Born".into(), Tag::Long(d.born as i64));
                Tag::Compound(c)
            })
            .collect();
        root.insert("Drops".into(), Tag::List(drops));
        let backs = s
            .backs
            .iter()
            .map(|b| {
                let mut c = Compound::new();
                c.insert("Owner".into(), uuid_tag(b.owner));
                c.insert("Items".into(), items_tag(host, &b.items));
                c.insert("Levels".into(), Tag::Int(b.levels));
                Tag::Compound(c)
            })
            .collect();
        root.insert("Backs".into(), Tag::List(backs));
        let cooldowns = s
            .cooldowns
            .iter()
            .map(|(from, to, until)| {
                let mut c = Compound::new();
                c.insert("From".into(), uuid_tag(*from));
                c.insert("To".into(), uuid_tag(*to));
                c.insert("Until".into(), Tag::Long(*until as i64));
                Tag::Compound(c)
            })
            .collect();
        root.insert("Cooldowns".into(), Tag::List(cooldowns));
        Some((file, Tag::Compound(root)))
    })
    .flatten();
    let Some((file, root)) = built else { return };
    let Ok(bytes) = root.to_network_bytes() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Prima un file di appoggio, poi lo scambio: se il server si spegne a meta', il vecchio file resta buono.
    let temp = file.with_extension("tmp");
    if std::fs::write(&temp, bytes).is_ok() {
        let _ = std::fs::rename(&temp, &file);
    }
}

/// Legge il file del mondo (se c'e').
fn load(host: &dyn ServerHost, s: &mut State) {
    s.loaded = true;
    s.file = path(host);
    let Some(file) = s.file.clone() else { return };
    let Ok(bytes) = std::fs::read(&file) else { return };
    let Ok((Tag::Compound(root), _)) = Tag::from_network_bytes(&bytes, None) else {

        return;
    };
    s.next = int(root.get(&"Next".into()));
    if let Some(Tag::List(list)) = root.get(&"Drops".into()) {
        for t in list {
            let Tag::Compound(c) = t else { continue };
            let (Some(from), Some(to)) = (tag_uuid(c.get(&"From".into())), tag_uuid(c.get(&"To".into()))) else { continue };
            let from_name = match c.get(&"FromName".into()) {
                Some(Tag::String(n)) => n.to_string_lossy(),
                _ => String::new(),
            };
            s.drops.push(Drop {
                id: int(c.get(&"Id".into())),
                from,
                from_name,
                to,
                items: tag_items(host, c.get(&"Items".into())),
                levels: int(c.get(&"Levels".into())),
                points: int(c.get(&"Points".into())),
                born: long(c.get(&"Born".into())),
            });
        }
    }
    if let Some(Tag::List(list)) = root.get(&"Backs".into()) {
        for t in list {
            let Tag::Compound(c) = t else { continue };
            let Some(owner) = tag_uuid(c.get(&"Owner".into())) else { continue };
            s.backs.push(Back { owner, items: tag_items(host, c.get(&"Items".into())), levels: int(c.get(&"Levels".into())) });
        }
    }
    if let Some(Tag::List(list)) = root.get(&"Cooldowns".into()) {
        for t in list {
            let Tag::Compound(c) = t else { continue };
            let (Some(from), Some(to)) = (tag_uuid(c.get(&"From".into())), tag_uuid(c.get(&"To".into()))) else { continue };
            s.cooldowns.push((from, to, long(c.get(&"Until".into()))));
        }
    }
}
