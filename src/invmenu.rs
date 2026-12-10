//! Il menu aperto (inventario, cassa, forno...) visto dalle nostre meccaniche dell'inventario:
//! dove sono le caselle sullo schermo, di chi sono (inventario o cassa) e cosa contengono.
//! E la CODA delle azioni: gli hook delle schermate possono solo guardare il gioco
//! (`&dyn ClientHost`), i clic veri si fanno nel fotogramma dopo, in `render_frame_pre`, che puo'
//! cambiarlo (`&mut dyn ClientHost`). Il ritardo e' di pochi millisecondi: non si sente.
//!
//! Ogni azione e' fatta di clic normali (`MenuRef::click`, pacchetti `ContainerClick`): il server
//! vede esattamente quello che vedrebbe se cliccassi tu, quindi va su qualsiasi server.

use std::sync::Mutex;

use mod_api::*;

use crate::{enabled, invanim, invbuttons, mousetweaks};

/// Una casella del menu aperto: il suo numero nel menu, il rettangolo `[x, y, w, h]` sullo schermo
/// e il suo ruolo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub index: usize,
    pub rect: [f32; 4],
    pub kind: MenuSlotKind,
}

/// Il menu aperto con le caselle che si vedono.
pub struct Open {
    pub menu: MenuRef,
    pub slots: Vec<Slot>,
}

impl Open {
    /// Le caselle della "cassa" (cassa, barile, shulker, tramoggia, il baule di un mulo...).
    pub fn storage(&self) -> Vec<Slot> {
        self.slots.iter().copied().filter(|s| s.kind == MenuSlotKind::Storage).collect()
    }

    /// Le caselle dell'inventario del giocatore con indice in `range` (0..9 barra veloce,
    /// 9..36 inventario), in ordine di indice del giocatore.
    pub fn player(&self, range: std::ops::Range<u32>) -> Vec<Slot> {
        let mut out: Vec<(u32, Slot)> = self
            .slots
            .iter()
            .filter_map(|s| match s.kind {
                MenuSlotKind::Player(i) if range.contains(&i) => Some((i, *s)),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().map(|(_, s)| s).collect()
    }

    /// La casella sotto il puntatore (come il vanilla: il quadrato di 16 piu' un pixel di bordo).
    pub fn slot_at(&self, p: [f32; 2]) -> Option<Slot> {
        self.slots.iter().copied().find(|s| {
            let [x, y, w, h] = s.rect;
            p[0] >= x - 1.0 && p[0] < x + w + 1.0 && p[1] >= y - 1.0 && p[1] < y + h + 1.0
        })
    }

    pub fn item(&self, host: &dyn ClientHost, index: usize) -> Option<ItemStack> {
        self.menu.slot(host, index).flatten()
    }

    pub fn carried(&self, host: &dyn ClientHost) -> Option<ItemStack> {
        self.menu.carried(host).flatten()
    }

    /// Tutto il menu, casella per casella (per le animazioni).
    pub fn snapshot(&self, host: &dyn ClientHost) -> Vec<Option<ItemStack>> {
        let count = self.menu.slot_count(host).unwrap_or(0);
        (0..count).map(|i| self.item(host, i)).collect()
    }
}

/// Il menu della schermata aperta, se e' uno dove le nostre meccaniche vanno: una schermata con
/// le caselle (non la creativa, dove il gioco non accetta clic dalle mod, e non coperta dal
/// libro delle ricette).
pub fn open(host: &dyn ClientHost) -> Option<Open> {
    let menu = host.local_player()?.container_menu(host)?;
    let boxes = menu.slot_boxes(host)?;
    let kinds = menu.slot_kinds(host)?;
    let slots = boxes
        .iter()
        .zip(kinds.iter())
        .enumerate()
        .filter_map(|(index, (rect, kind))| rect.map(|rect| Slot { index, rect, kind: *kind }))
        .collect();
    Some(Open { menu, slots })
}

/// Vero sulle schermate dei menu dove lavoriamo (`inventory` = ogni contenitore; la creativa no).
pub fn usable_screen(screen: &ScreenView<'_>) -> bool {
    screen.id == "inventory"
}

/// Due pile dello stesso oggetto (componenti compresi): si possono impilare insieme.
pub fn same(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b) && a.same_components(b)
}

/// Quanti ne stanno al massimo in una casella.
pub fn max_stack(host: &dyn ClientHost, stack: &ItemStack) -> u32 {
    host.max_stack_size(stack.item()).unwrap_or(64).max(1)
}

// ============================================================================ la coda

/// Un'azione chiesta da un hook, da fare al prossimo fotogramma.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    /// Un tasto stile Quark (ordina, deposita...).
    Button(invbuttons::Action),
    /// Mouse Tweaks: un'azione del mouse gia' decisa.
    Tweak(mousetweaks::Step),
}

static QUEUE: Mutex<Vec<Intent>> = Mutex::new(Vec::new());

pub fn push(intent: Intent) {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.push(intent);
    }
}

/// A ogni fotogramma: fa le azioni in coda, in ordine. Se la schermata si e' chiusa intanto, le
/// butta (i clic andrebbero su un altro menu).
pub fn flush(host: &mut dyn ClientHost) {
    let intents = match QUEUE.lock() {
        Ok(mut queue) if !queue.is_empty() => std::mem::take(&mut *queue),
        _ => return,
    };
    let Some(open) = open(host) else { return };
    for intent in intents {
        match intent {
            Intent::Button(action) => {
                if enabled(host, "inventory_sorting") {
                    let before = open.snapshot(host);
                    if invbuttons::run(host, &open, action) {
                        invanim::arm(host, before);
                    }
                }
            }
            Intent::Tweak(step) => mousetweaks::run(host, &open, step),
        }
    }
}

/// Fa i clic sul menu (tutti insieme: o vanno tutti o nessuno). Vero se il gioco li ha mandati.
pub fn click(host: &mut dyn ClientHost, open: &Open, clicks: &[MenuClick]) -> bool {
    !clicks.is_empty() && open.menu.click(host, clicks)
}
