//! Due aiuti per la barra veloce (come Quark):
//! - **Contatore**: accanto alla hotbar, quanti oggetti come quello in mano hai in TUTTO
//!   l'inventario (es. la pietra: 347). Solo per gli oggetti che si impilano.
//! - **Rimpiazzo automatico**: quando finisci la pila in mano (piazzando, mangiando, lanciando),
//!   la casella si riempie con una pila uguale presa dall'inventario. Se si rompe un attrezzo
//!   (piccone, ascia, spada...), al suo posto arriva un altro attrezzo dello STESSO tipo.
//!
//! Il rimpiazzo e' un clic normale "scambia con la casella della hotbar" (`MenuClick::Swap`, come
//! premere 1-9 sopra un oggetto nell'inventario), fatto sul menu dell'inventario che il giocatore
//! ha sempre (anche a schermata chiusa): il server vede un clic qualsiasi, va su ogni server.

use std::sync::Mutex;

use mod_api::*;

use crate::{enabled, invmenu};

/// Cosa avevamo in mano al tick prima: la casella della hotbar e la pila (None = vuota).
struct Last {
    slot: usize,
    stack: Option<ItemStack>,
    /// Ultimo rimpiazzo (millisecondi): niente secondo clic mentre il server risponde al primo.
    refilled_at: u64,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);

/// Una pila che "finisce" in un tick: al massimo cosi' tanti oggetti nel tick prima. Se di colpo
/// spariscono 64 blocchi non li hai usati: li hai buttati (Ctrl+Q) o spostati, e non rimpiazziamo.
const USED_UP: u32 = 2;
/// Un attrezzo "si e' rotto" se nel tick prima gli restavano al massimo tanti usi
/// (alcuni colpi ne consumano 2, es. il piccone usato come arma).
const ALMOST_BROKEN: u32 = 3;

/// A ogni tick (client): guarda se la pila in mano e' appena finita e, se si', la rimpiazza.
pub fn tick(host: &mut dyn ClientHost) {
    let Some(now) = held(host) else {
        forget();
        return;
    };
    let millis = host.millis();
    let mut guard = match LAST.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    // CONCETTO RUST - `Option::take`: tira fuori il valore e lascia `None` al suo posto. Qui
    // prendiamo "il tick prima" e alla fine ci rimettiamo "questo tick".
    let before = guard.take();
    let mut refilled_at = before.as_ref().map_or(0, |b| b.refilled_at);
    if let Some(before) = before {
        let same_slot = before.slot == now.slot;
        let recent = millis.saturating_sub(before.refilled_at) < 400;
        if same_slot && now.stack.is_none() && !recent && enabled(host, "auto_refill") {
            if let Some(old) = &before.stack {
                if used_up(host, old) && refill(host, now.slot, old) {
                    refilled_at = millis;
                }
            }
        }
    }
    *guard = Some(Last { slot: now.slot, stack: now.stack, refilled_at });
}

/// Uscendo dal mondo, o in creativa: niente ricordi.
pub fn forget() {
    if let Ok(mut guard) = LAST.lock() {
        *guard = None;
    }
}

/// La casella selezionata e cosa c'e' dentro. `None` quando non si puo' rimpiazzare: schermata
/// aperta (i clic andrebbero sul menu della cassa), creativa, spettatore.
fn held(host: &dyn ClientHost) -> Option<Last> {
    if host.observed_screen_id().is_some() {
        return None;
    }
    let player = host.local_player()?;
    if player.is_creative(host).unwrap_or(false) || player.is_spectator(host).unwrap_or(false) {
        return None;
    }
    let slot = player.selected_slot(host)?;
    let inv = Inventory::read(host)?;
    let stack = inv.stack(host, slot as u32);
    Some(Last { slot, stack, refilled_at: 0 })
}

/// La pila del tick prima e' finita "usandola" (non buttata via tutta insieme)?
fn used_up(host: &dyn ClientHost, old: &ItemStack) -> bool {
    match host.max_damage(old.item()).filter(|&max| max > 0) {
        Some(max) => max.saturating_sub(old.damage()) <= ALMOST_BROKEN,
        None => old.count() <= USED_UP,
    }
}

/// Cerca nell'inventario (non nella hotbar) un rimpiazzo per `old` e lo scambia con la casella
/// `slot` della hotbar. Vero se il clic e' partito.
fn refill(host: &mut dyn ClientHost, slot: usize, old: &ItemStack) -> bool {
    let Some(inv) = Inventory::read(host) else { return false };
    let tool = host.max_damage(old.item()).is_some_and(|max| max > 0);
    let mut best: Option<(u32, usize)> = None;
    for &(player_index, menu_index) in &inv.slots {
        if !(9..36).contains(&player_index) {
            continue;
        }
        let Some(stack) = inv.menu.slot(host, menu_index).flatten() else { continue };
        if !stack.same_item(old) {
            continue;
        }
        // Voto: piu' alto = migliore. Blocchi: prima la pila identica (stessi componenti, es. lo
        // stesso nome), poi la piu' grande. Attrezzi: quello con piu' usi rimasti.
        let score = if tool {
            let max = host.max_damage(stack.item()).unwrap_or(0);
            max.saturating_sub(stack.damage())
        } else {
            let exact = if invmenu::same(&stack, old) { 1_000 } else { 0 };
            exact + stack.count()
        };
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, menu_index));
        }
    }
    let Some((_, from)) = best else { return false };
    let click = MenuClick::Swap { slot: from, with: SwapWith::Hotbar(slot as u8) };
    inv.menu.click(host, &[click])
}

// ============================================================================ il contatore

/// Il contatore accanto alla hotbar: icona dell'oggetto in mano e quanti ne hai in tutto.
/// A destra della barra (a sinistra c'e' gia' la mano secondaria).
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if !enabled(host, "hotbar_counter") || host.observed_screen_id().is_some() {
        return;
    }
    let Some(player) = host.local_player() else { return };
    if player.is_spectator(host).unwrap_or(false) {
        return;
    }
    let Some(entity) = host.camera_entity() else { return };
    let Some(hand) = host.living(entity).and_then(|l| l.equipment(host, EquipmentSlot::MainHand)) else { return };
    // Solo per cio' che si impila (blocchi, cibo, frecce...): per una spada il numero non serve.
    if host.max_stack_size(hand.item()).unwrap_or(1) <= 1 {
        return;
    }
    let total: u32 = player
        .inventory(host)
        .unwrap_or_default()
        .iter()
        .filter(|s| s.same_item(&hand))
        .map(|s| s.count())
        .sum();
    if total == 0 {
        return;
    }
    let [w, h] = draw.size();
    // La hotbar vanilla e' larga 182 e alta 22, centrata in basso.
    let x = (w / 2.0 + 91.0 + 6.0).round();
    let y = h - 19.0;
    draw.item_stack(&hand, [x, y], 16.0);
    let text = total.to_string();
    draw.text(&text, [x + 18.0, y + 4.0], 0xFFFF_FFFF, true);
}

// ============================================================================ l'inventario

/// Il menu del giocatore (a schermata chiusa: quello dell'inventario) e, per ogni casella
/// dell'inventario, il suo numero nel menu.
struct Inventory {
    menu: MenuRef,
    /// (numero nell'inventario del giocatore 0-35, numero nel menu).
    slots: Vec<(u32, usize)>,
}

impl Inventory {
    fn read(host: &dyn ClientHost) -> Option<Inventory> {
        let menu = host.local_player()?.container_menu(host)?;
        // A schermata chiusa il gioco non dice il ruolo delle caselle (`slot_kinds` risponde solo
        // con una schermata aperta), ma il menu e' SEMPRE quello dell'inventario, con la
        // disposizione vanilla di `InventoryMenu`: 9-35 l'inventario, 36-44 la hotbar.
        let slots = match menu.slot_kinds(host) {
            Some(kinds) => kinds
                .iter()
                .enumerate()
                .filter_map(|(menu_index, kind)| match kind {
                    MenuSlotKind::Player(i) if *i < 36 => Some((*i, menu_index)),
                    _ => None,
                })
                .collect(),
            None => (0..36u32).map(|i| (i, if i < 9 { 36 + i as usize } else { i as usize })).collect(),
        };
        Some(Inventory { menu, slots })
    }

    /// La pila nella casella `player_index` dell'inventario (0-8 = hotbar).
    fn stack(&self, host: &dyn ClientHost, player_index: u32) -> Option<ItemStack> {
        let &(_, menu_index) = self.slots.iter().find(|(i, _)| *i == player_index)?;
        self.menu.slot(host, menu_index).flatten()
    }
}
