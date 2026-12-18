//! Elytra personalizzate, parte SERVER: tiene il disegno di ogni giocatore (anche quando esce),
//! lo salva in `world/dfh_drooling_feral_addons/elytra.dat` e lo manda a tutti i giocatori che
//! hanno la mod (quelli che hanno salutato con `Hello`), anche a chi entra dopo.
//! Chi non ha la mod non riceve niente e vede le elytra normali.

use std::sync::Mutex;

use mod_api::*;

use crate::elytra::{self, Design, Hello, SetDesign};

#[derive(Default)]
struct State {
    /// (giocatore, disegno gia' in byte).
    designs: Vec<(u128, Vec<u8>)>,
    /// Chi ha la mod (ha salutato).
    have: Vec<u128>,
    /// L'ultimo cambio di ognuno (millisecondi): niente spam.
    last_set: Vec<(u128, u64)>,
    loaded: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Il disegno piu' grande accettato (due ali con 200 colori: ~1,9 KB).
const MAX_BYTES: usize = 2 * elytra::TEXELS + 4 + 4 * 256;
/// Tra due cambi dello stesso giocatore.
const COOLDOWN_MS: u64 = 1500;

/// CONCETTO RUST - una funzione che riceve una CHIUSURA (`f`): apre il lucchetto, crea lo stato
/// la prima volta, ci fa lavorare `f` e richiude. Chi la usa non vede mai il lucchetto.
fn with<R>(host: &dyn ServerHost, f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let mut guard = STATE.lock().ok()?;
    let state = guard.get_or_insert_with(State::default);
    if !state.loaded {
        state.loaded = true;
        load(host, state);
    }
    Some(f(state))
}

pub fn started(host: &mut dyn ServerHost) {
    let _ = with(host, |_| ());
}

pub fn stopped() {
    if let Ok(mut guard) = STATE.lock() {
        *guard = None;
    }
}

/// Uscendo, il giocatore non riceve piu' niente finche' non saluta di nuovo.
pub fn logged_out(host: &dyn ServerHost, uuid: u128) {
    let _ = with(host, |s| s.have.retain(|&u| u != uuid));
}

/// "Ho la mod": gli mandiamo i disegni di tutti.
pub fn on_hello(_v: Hello, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    let Ok(host) = cx.server_host() else { return Ok(()) };
    let designs = with(host, |s| {
        if !s.have.contains(&me.uuid()) {
            s.have.push(me.uuid());
        }
        s.designs.clone()
    })
    .unwrap_or_default();
    for (uuid, data) in designs {
        elytra::to_player(host, me, uuid, &data);
    }
    Ok(())
}

/// Un giocatore cambia il suo disegno (vuoto = torna vanilla): lo salviamo e lo diciamo a tutti.
pub fn on_set(v: SetDesign, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    let Ok(host) = cx.server_host() else { return Ok(()) };
    if v.data.len() > MAX_BYTES || (!v.data.is_empty() && Design::decode(&v.data).is_none()) {
        return Ok(());
    }
    let now = crate::hogdrop::now_ms();
    let uuid = me.uuid();
    let ok = with(host, |s| {
        let last = s.last_set.iter().find(|(u, _)| *u == uuid).map_or(0, |(_, t)| *t);
        if now.saturating_sub(last) < COOLDOWN_MS {
            return false;
        }
        s.last_set.retain(|(u, _)| *u != uuid);
        s.last_set.push((uuid, now));
        s.designs.retain(|(u, _)| *u != uuid);
        if !v.data.is_empty() {
            s.designs.push((uuid, v.data.clone()));
        }
        true
    })
    .unwrap_or(false);
    if !ok {
        return Ok(());
    }
    save(host);
    let have = with(host, |s| s.have.clone()).unwrap_or_default();
    for player in host.players().server_players() {
        if have.contains(&player.uuid()) {
            elytra::to_player(host, player, uuid, &v.data);
        }
    }
    Ok(())
}

// ============================================================================ il file

fn file(host: &dyn ServerHost) -> Option<std::path::PathBuf> {
    Some(host.world_dir()?.join(crate::MOD_ID).join("elytra.dat"))
}

/// Formato: per ogni giocatore 16 byte di UUID, 2 byte di lunghezza, il disegno.
fn save(host: &dyn ServerHost) {
    let Some(path) = file(host) else { return };
    let Some(bytes) = with(host, |s| {
        let mut out = Vec::new();
        for (uuid, data) in &s.designs {
            out.extend_from_slice(&uuid.to_be_bytes());
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(data);
        }
        out
    }) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Prima in un file a parte, poi lo scambio: un salvataggio a meta' non rovina quello vecchio.
    let temp = path.with_extension("tmp");
    if std::fs::write(&temp, bytes).is_ok() {
        let _ = std::fs::rename(&temp, &path);
    }
}

fn load(host: &dyn ServerHost, s: &mut State) {
    let Some(path) = file(host) else { return };
    let Ok(bytes) = std::fs::read(path) else { return };
    let mut at = 0;
    while at + 18 <= bytes.len() {
        let uuid = u128::from_be_bytes(bytes[at..at + 16].try_into().unwrap_or([0; 16]));
        let len = u16::from_be_bytes([bytes[at + 16], bytes[at + 17]]) as usize;
        at += 18;
        let Some(data) = bytes.get(at..at + len) else { break };
        at += len;
        if Design::decode(data).is_some() {
            s.designs.push((uuid, data.to_vec()));
        }
    }
}
