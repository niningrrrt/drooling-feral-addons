//! **AppleSkin** (rifatta da quella di squeek502, licenza Unlicense: texture comprese).
//!
//! Sulla barra della fame mostra quello che il gioco tiene nascosto:
//! - la **saturazione**: un contorno dorato sopra i cosciotti (1/4, 1/2, 3/4 o pieno per cosciotto);
//! - l'**esaurimento**: una barra a scacchi DIETRO i cosciotti, da destra; a 4 il gioco toglie un
//!   punto di saturazione (o di fame se la saturazione e' finita) e la barra ricomincia;
//! - con del cibo in mano, l'**anteprima** che lampeggia: i cosciotti e la saturazione che ti darebbe,
//!   e i cuori che ti farebbe recuperare (solo se poi la fame arriva a 18 o piu', come nel gioco).
//!
//! Il client sa la fame, ma la saturazione la riceve solo ogni tanto e l'esaurimento MAI: li manda il
//! server con un nostro pacchetto (`FoodSync`), solo a chi ha salutato (`FoodHello`). Il pacchetto e'
//! facoltativo: su un server senza Addons si vedono solo i valori che il client ha.
//!
//! Le icone sono sprite `hud/appleskin/*` del pack interno `dfh_addons_ui`: l'Hotbar Editor le puo'
//! ridisegnare come i cosciotti.

use std::sync::{Mutex, OnceLock};

use mod_api::client::hud_layout::{Blend, HealthInputs as GameInputs, HeartKind};
use mod_api::*;

use crate::MOD_ID;

// ============================================================================ i pacchetti

/// Client -> server: "ho AppleSkin, mandami saturazione ed esaurimento".
#[derive(PayloadCodec, Clone, Debug)]
pub struct FoodHello {
    pub version: u8,
}

/// Server -> client: i valori veri della fame che il client non ha.
#[derive(PayloadCodec, Clone, Debug)]
pub struct FoodSync {
    pub saturation: f32,
    pub exhaustion: f32,
    /// La regola `natural_health_regeneration` (senza, mangiare non ridà cuori).
    pub regen: bool,
    /// In pacifico la vita torna da sola: l'anteprima dei cuori non serve.
    pub peaceful: bool,
}

static HELLO: OnceLock<ToServer<FoodHello>> = OnceLock::new();
static SYNC: OnceLock<ToClient<FoodSync>> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let base = payloads.registrar("1");
    let mut view = base.optional();
    let id = |name: &str| PayloadId(format!("{MOD_ID}:appleskin_{name}"));
    let _ = HELLO.set(view.play_to_server_typed::<FoodHello>(id("hello"), on_hello));
    let _ = SYNC.set(view.play_to_client_typed::<FoodSync>(id("sync"), on_sync));
}

// ============================================================================ lato server

/// Chi ha salutato e gli ultimi valori mandati (per spedire solo quando cambiano).
struct Watched {
    uuid: u128,
    sent: Option<FoodSync>,
}

static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());

fn on_hello(_v: FoodHello, cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(me) = cx.player() else { return Ok(()) };
    if let Ok(mut list) = WATCHED.lock() {
        // Se saluta di nuovo (nuovo mondo, rientro) si rimanda tutto.
        list.retain(|w| w.uuid != me.uuid());
        list.push(Watched { uuid: me.uuid(), sent: None });
    }
    Ok(())
}

/// Esce un giocatore (o rientra): lo si scorda finche' il suo gioco non saluta di nuovo.
pub fn forget(uuid: u128) {
    if let Ok(mut list) = WATCHED.lock() {
        list.retain(|w| w.uuid != uuid);
    }
}

/// A ogni tick del server: a chi ha salutato, i valori se sono cambiati (come AppleSkin: la
/// saturazione a ogni cambio, l'esaurimento se si e' mosso di almeno 0,01).
pub fn server_tick(host: &mut dyn ServerHost) {
    let uuids: Vec<u128> = match WATCHED.lock() {
        Ok(list) if !list.is_empty() => list.iter().map(|w| w.uuid).collect(),
        _ => return,
    };
    let players = host.players().server_players();
    for uuid in uuids {
        let Some(player) = players.iter().find(|p| p.uuid() == uuid).copied() else { continue };
        let Some(food) = player.food(host) else { continue };
        let level = player.entity().level(host);
        let peaceful = level.and_then(|l| l.difficulty(host)) == Some("peaceful");
        let regen = match level.map(|l| l.game_rule(host, "natural_health_regeneration")) {
            Some(Ok(Some(GameRuleValue::Bool(on)))) => on,
            _ => true,
        };
        let now = FoodSync { saturation: food.saturation, exhaustion: food.exhaustion, regen, peaceful };
        let changed = WATCHED
            .lock()
            .ok()
            .and_then(|mut list| {
                let w = list.iter_mut().find(|w| w.uuid == uuid)?;
                let changed = match &w.sent {
                    None => true,
                    Some(old) => {
                        old.saturation != now.saturation
                            || (old.exhaustion - now.exhaustion).abs() >= 0.01
                            || old.regen != now.regen
                            || old.peaceful != now.peaceful
                    }
                };
                if changed {
                    w.sent = Some(now.clone());
                }
                Some(changed)
            })
            .unwrap_or(false);
        if changed {
            if let Some(t) = SYNC.get() {
                let _ = t.send(host, player, &now);
            }
        }
    }
}

// ============================================================================ lato client

struct Client {
    /// L'ultimo saluto (millisecondi; 0 = mai in questo mondo).
    hello_at: u64,
    /// Quello che il server ci ha detto (None = server senza AppleSkin: si usa quello del client).
    synced: Option<FoodSync>,
    /// L'ultimo `HealthInputs` della barra vanilla e quando l'abbiamo visto.
    inputs: Option<(HealthInputs, u64, i32, i32)>,
    /// Il lampeggio dell'anteprima: va su e giu' tra -0,5 e 1,5 (fuori da 0..1 resta fermo).
    flash: f32,
    flash_dir: f32,
}

static CLIENT: Mutex<Client> =
    Mutex::new(Client { hello_at: 0, synced: None, inputs: None, flash: 0.0, flash_dir: 1.0 });

fn on_sync(v: FoodSync, _cx: &mut dyn IPayloadContext) -> Result<(), String> {
    if let Ok(mut c) = CLIENT.lock() {
        c.synced = Some(v);
    }
    Ok(())
}

/// Si esce dal mondo: si ricomincia da capo.
pub fn reset() {
    if let Ok(mut c) = CLIENT.lock() {
        c.hello_at = 0;
        c.synced = None;
        c.inputs = None;
    }
}

/// Opacita' massima del lampeggio (quella di AppleSkin).
const MAX_FLASH: f32 = 0.65;

/// A ogni tick del client: il saluto (finche' il server non risponde) e il lampeggio.
pub fn client_tick(host: &mut dyn ClientHost) {
    let now = host.millis();
    let (hello_at, synced) = CLIENT.lock().map(|c| (c.hello_at, c.synced.is_some())).unwrap_or((0, true));
    if !synced && (hello_at == 0 || now.saturating_sub(hello_at) > 5_000) {
        let sent = HELLO.get().is_some_and(|t| t.send(host, &FoodHello { version: 1 }).is_ok());
        if let Ok(mut c) = CLIENT.lock() {
            // Fuori da un mondo l'invio fallisce: si riprova al tick dopo.
            if sent {
                c.hello_at = now.max(1);
            }
        }
    }
    if let Ok(mut c) = CLIENT.lock() {
        c.flash += c.flash_dir * 0.125;
        if c.flash >= 1.5 {
            c.flash_dir = -1.0;
        } else if c.flash <= -0.5 {
            c.flash_dir = 1.0;
        }
    }
}

fn reset_flash() {
    if let Ok(mut c) = CLIENT.lock() {
        c.flash = 0.0;
        c.flash_dir = 1.0;
    }
}

/// Ogni fotogramma il gioco ci fa vedere cosa sta per disegnare (vita, fame, saturazione, tick):
/// ce lo segniamo e lasciamo disegnare il gioco (`None`).
pub fn health_hud(host: &dyn ClientHost, event: &HealthHudEvent<'_>) {
    if let Ok(mut c) = CLIENT.lock() {
        c.inputs = Some((HealthInputs::copy(event.inputs), host.millis(), event.wi, event.hi));
    }
}

/// Prima della barra della vita e della fame: l'esaurimento, che sta DIETRO i cosciotti.
pub fn layer_pre(host: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) {
    if event.layer != "minecraft:player_health" {
        return;
    }
    let Some(frame) = frame(host) else { return };
    let Some(exhaustion) = frame.synced.as_ref().map(|s| s.exhaustion) else { return };
    // A 4 il gioco toglie un punto: la barra va da 0 a 81 pixel (la larghezza della fame).
    let width = ((exhaustion / 4.0).clamp(0.0, 1.0) * 81.0) as i32;
    if width <= 0 {
        return;
    }
    let _ = event.draw.gui_paint(&[GuiDraw::Sprite {
        sprite: "hud/appleskin/exhaustion".into(),
        x: frame.right - width,
        y: frame.top,
        w: width,
        h: 9,
        // La parte destra della barra (81 x 9): come AppleSkin, cresce verso sinistra.
        region: Some([81, 9, 81 - width, 0]),
        color: argb(0.75),
        blend: Blend::Textured,
    }]);
}

/// Dopo la barra: saturazione, anteprima del cibo in mano e cuori che recupereresti.
pub fn layer_post(host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
    if event.layer != "minecraft:player_health" {
        return;
    }
    let Some(frame) = frame(host) else { return };
    let i = &frame.inputs;
    let saturation = frame.synced.as_ref().map(|s| s.saturation).unwrap_or(i.saturation);
    let mut out = Vec::new();
    saturation_icons(&mut out, &frame, 0.0, saturation, 1.0);
    match held_food(host) {
        Some(food) => {
            let alpha = frame.flash;
            // I cosciotti che daresti (sopra quelli che hai, con lo sfondo appena accennato).
            hunger_icons(&mut out, &frame, food.nutrition, alpha, food.rotten);
            // La saturazione che guadagneresti (mai piu' della fame che avrai).
            let new_food = i.food + food.nutrition;
            let new_sat = saturation + food.saturation;
            let gained = if new_sat > new_food as f32 { new_food as f32 - saturation } else { food.saturation };
            saturation_icons(&mut out, &frame, gained, saturation, alpha);
            // I cuori.
            if let Some(health) = estimated_health(&frame, saturation, &food) {
                health_icons(&mut out, &frame, health, alpha);
            }
        }
        None => reset_flash(),
    }
    if !out.is_empty() {
        let _ = event.draw.gui_paint(&out);
    }
}

/// Quello che serve per disegnare in questo fotogramma.
struct Frame {
    inputs: HealthInputs,
    synced: Option<FoodSync>,
    flash: f32,
    /// Il bordo destro della fame, il bordo sinistro dei cuori e la riga in basso dei cuori/fame.
    right: i32,
    left: i32,
    top: i32,
    /// Lo spostamento verticale di ogni cosciotto (il tremolio vanilla) e di ogni cuore.
    food_shake: [i32; 10],
    hearts: Vec<(i32, i32)>,
}

fn frame(host: &dyn ClientHost) -> Option<Frame> {
    let (inputs, synced, flash) = {
        let c = CLIENT.lock().ok()?;
        let (inputs, seen, w, h) = c.inputs.clone()?;
        // Barra non disegnata di recente (creativo, F1, menu che la copre): niente.
        if host.millis().saturating_sub(seen) > 250 {
            return None;
        }
        ((inputs, w, h), c.synced.clone(), c.flash.clamp(0.0, 1.0) * MAX_FLASH)
    };
    let (inputs, w, h) = inputs;
    // Sopra una cavalcatura il gioco mostra la sua vita al posto della fame.
    if inputs.vehicle_hearts > 0 {
        return None;
    }
    let (hearts, food_shake) = offsets(&inputs);
    Some(Frame { right: w / 2 + 91, left: w / 2 - 91, top: h - 39, hearts, food_shake, inputs, synced, flash })
}

fn argb(alpha: f32) -> u32 {
    ((alpha.clamp(0.0, 1.0) * 255.0) as u32) << 24 | 0x00FF_FFFF
}

fn icon(sprite: &'static str, x: i32, y: i32, color: u32) -> GuiDraw {
    GuiDraw::Sprite { sprite: sprite.into(), x, y, w: 9, h: 9, region: None, color, blend: Blend::Textured }
}

/// Il contorno dorato: da `level` (+ `gained` per l'anteprima) diviso in 10 cosciotti da 2 punti.
fn saturation_icons(out: &mut Vec<GuiDraw>, f: &Frame, gained: f32, level: f32, alpha: f32) {
    if level + gained < 0.0 || alpha <= 0.0 {
        return;
    }
    let total = (level + gained).clamp(0.0, 20.0);
    let end = (total / 2.0).ceil() as i32;
    // L'anteprima parte da dove finisce la saturazione che hai gia'.
    let start = if gained != 0.0 { (level / 2.0).max(0.0) as i32 } else { 0 };
    for n in start..end.min(10) {
        let part = total / 2.0 - n as f32;
        let sprite = if part >= 1.0 {
            "hud/appleskin/saturation_full"
        } else if part > 0.5 {
            "hud/appleskin/saturation_three_quarters"
        } else if part > 0.25 {
            "hud/appleskin/saturation_half"
        } else {
            "hud/appleskin/saturation_quarter"
        };
        let x = f.right - n * 8 - 9;
        out.push(icon(sprite, x, f.top + f.food_shake[n as usize], argb(alpha)));
    }
}

/// I cosciotti che il cibo in mano aggiungerebbe.
fn hunger_icons(out: &mut Vec<GuiDraw>, f: &Frame, nutrition: i32, alpha: f32, rotten: bool) {
    let food = f.inputs.food;
    if nutrition <= 0 || alpha <= 0.0 {
        return;
    }
    let after = (food + nutrition).clamp(0, 20);
    let (empty, half, full) = if rotten {
        ("hud/food_empty_hunger", "hud/food_half_hunger", "hud/food_full_hunger")
    } else {
        ("hud/food_empty", "hud/food_half", "hud/food_full")
    };
    for n in (food / 2).max(0)..((after + 1) / 2).min(10) {
        let (x, y) = (f.right - n * 8 - 9, f.top + f.food_shake[n as usize]);
        out.push(icon(empty, x, y, argb(alpha * 0.25)));
        out.push(icon(if n * 2 + 1 == after { half } else { full }, x, y, argb(alpha)));
    }
}

/// I cuori che recupereresti (da quelli che hai a `health`).
fn health_icons(out: &mut Vec<GuiDraw>, f: &Frame, health: f32, alpha: f32) {
    let now = f.inputs.health;
    if health <= now || alpha <= 0.0 {
        return;
    }
    let hardcore = f.inputs.hardcore;
    let whole = health.ceil() as i32;
    let start = (now.ceil() / 2.0).max(0.0) as i32;
    let end = (health / 2.0).ceil().max(0.0) as i32;
    let (container, half, full) = if hardcore {
        ("hud/heart/container_hardcore", "hud/heart/hardcore_half", "hud/heart/hardcore_full")
    } else {
        ("hud/heart/container", "hud/heart/half", "hud/heart/full")
    };
    for c in start..end {
        let Some(&(dx, dy)) = f.hearts.get(c as usize) else { continue };
        let (x, y) = (f.left + dx, f.top + dy);
        out.push(icon(container, x, y, argb(alpha * 0.25)));
        out.push(icon(if c * 2 + 1 == whole { half } else { full }, x, y, argb(alpha)));
    }
}

// ============================================================================ i numeri della barra

/// La nostra copia dei numeri della barra vanilla (quella del gioco non si puo' copiare).
#[derive(Clone, Copy)]
struct HealthInputs {
    tick: i32,
    health: f32,
    max_health: f32,
    absorption: f32,
    food: i32,
    saturation: f32,
    poisoned_or_withered: bool,
    regeneration: bool,
    hardcore: bool,
    vehicle_hearts: i32,
}

impl HealthInputs {
    fn copy(i: &GameInputs) -> Self {
        HealthInputs {
            tick: i.tick,
            health: i.health,
            max_health: i.max_health,
            absorption: i.absorption,
            food: i.food,
            saturation: i.saturation,
            poisoned_or_withered: matches!(i.kind, HeartKind::Poisoned | HeartKind::Withered),
            regeneration: i.regeneration,
            hardcore: i.hardcore,
            vehicle_hearts: i.vehicle_hearts,
        }
    }
}

// ============================================================================ il tremolio vanilla

/// `java.util.Random`, quello che il gioco usa per far tremare cuori e cosciotti: con lo stesso
/// seme da' gli stessi numeri, cosi' le nostre icone tremano INSIEME alle sue.
struct JavaRandom(i64);

impl JavaRandom {
    const MUL: i64 = 0x5DEE_CE66D;
    const MASK: i64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        JavaRandom((seed ^ Self::MUL) & Self::MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MUL).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

/// Dove il gioco mette ogni cuore (dal bordo sinistro, riga in basso = 0) e quanto si sposta ogni
/// cosciotto, rifacendo i suoi conti nello stesso ordine (prima i cuori, poi la fame).
fn offsets(i: &HealthInputs) -> (Vec<(i32, i32)>, [i32; 10]) {
    let mut random = JavaRandom::new(i64::from(i.tick.wrapping_mul(312_871)));
    let current = i.health.ceil() as i32;
    let max_health = i.max_health.max(current as f32);
    let absorption = i.absorption.ceil() as i32;
    let rows = ((max_health + absorption as f32) / 2.0 / 10.0).ceil() as i32;
    let row_height = (10 - (rows - 2)).max(3);
    let containers = (max_health / 2.0).ceil() as i32;
    let total = (containers + (absorption as f32 / 2.0).ceil() as i32).clamp(0, 1000);
    let regen_index = if i.regeneration { i.tick % ((max_health + 5.0).ceil() as i32).max(1) } else { -1 };
    let mut hearts = vec![(0, 0); total as usize];
    for c in (0..total).rev() {
        let (row, column) = (c / 10, c % 10);
        let mut y = -row * row_height;
        if current + absorption <= 4 {
            y += random.next_int(2);
        }
        if c < containers && c == regen_index {
            y -= 2;
        }
        hearts[c as usize] = (column * 8, y);
    }
    let mut food = [0; 10];
    for shake in food.iter_mut() {
        if i.saturation <= 0.0 && i.tick % (i.food * 3 + 1) == 0 {
            *shake = random.next_int(3) - 1;
        }
    }
    (hearts, food)
}

// ============================================================================ il cibo in mano

struct Food {
    nutrition: i32,
    saturation: f32,
    can_always_eat: bool,
    /// Ha effetti cattivi (carne marcia, ragno...): icone verdi della Fame.
    rotten: bool,
    /// Rigenerazione (mela d'oro): (livello, durata in tick).
    regeneration: Option<(i32, i32)>,
}

/// Il cibo nella mano principale (o nell'altra, se la prima non si puo' mangiare), se si puo' mangiare ora.
fn held_food(host: &dyn ClientHost) -> Option<Food> {
    let player = host.local_player()?;
    let living = host.living(player.entity())?;
    for hand in [Hand::Main, Hand::Off] {
        let Some(stack) = living.hand_item(host, hand) else { continue };
        let Some(food) = food_of(host, &stack) else { continue };
        if player.can_eat(host, food.can_always_eat).unwrap_or(false) {
            return Some(food);
        }
    }
    None
}

/// Un componente dell'oggetto: quello cambiato sulla pila, se no quello dell'oggetto.
fn component(host: &dyn ClientHost, stack: &ItemStack, id: &str) -> Option<Tag> {
    if let Some(patch) = stack.components().map(|c| c.as_nbt()) {
        if patch.get(&format!("!{id}").as_str().into()).is_some() {
            return None;
        }
        if let Some(tag) = patch.get(&id.into()) {
            return Some(tag.clone());
        }
    }
    host.item_default_component(stack.item(), id)
}

/// Un numero NBT qualsiasi (il JSON dell'oggetto da' Int o Double, la pila Float).
fn number(tag: Option<&Tag>) -> Option<f32> {
    Some(match tag? {
        Tag::Byte(v) => f32::from(*v),
        Tag::Short(v) => f32::from(*v),
        Tag::Int(v) => *v as f32,
        Tag::Long(v) => *v as f32,
        // CONCETTO RUST - `from_bits`: il Float dell'NBT arriva come i suoi bit grezzi.
        Tag::Float(bits) => f32::from_bits(*bits),
        Tag::Double(bits) => f64::from_bits(*bits) as f32,
        _ => return None,
    })
}

fn text(tag: Option<&Tag>) -> Option<String> {
    match tag? {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

/// Gli effetti "cattivi" (MobEffectCategory.HARMFUL) che un cibo puo' dare.
const HARMFUL: &[&str] = &[
    "hunger", "poison", "nausea", "wither", "weakness", "slowness", "mining_fatigue", "blindness",
    "instant_damage", "levitation", "unluck", "bad_omen", "darkness", "infested", "oozing", "weaving",
    "wind_charged", "raid_omen", "trial_omen",
];

fn food_of(host: &dyn ClientHost, stack: &ItemStack) -> Option<Food> {
    let food = component(host, stack, "minecraft:food")?;
    // Come AppleSkin: e' cibo solo se ha anche `consumable` (si mangia davvero).
    let consumable = component(host, stack, "minecraft:consumable")?;
    let nutrition = number(food.get("nutrition")).unwrap_or(0.0) as i32;
    let saturation = number(food.get("saturation")).unwrap_or(0.0);
    let can_always_eat = number(food.get("can_always_eat")).unwrap_or(0.0) != 0.0;
    let mut rotten = false;
    let mut regeneration = None;
    if let Some(Tag::List(effects)) = consumable.get("on_consume_effects") {
        for effect in effects {
            if text(effect.get("type")).as_deref() != Some("minecraft:apply_effects") {
                continue;
            }
            let Some(Tag::List(list)) = effect.get("effects") else { continue };
            for e in list {
                let id = text(e.get("id")).unwrap_or_default();
                let name = id.trim_start_matches("minecraft:");
                if HARMFUL.contains(&name) {
                    rotten = true;
                }
                if name == "regeneration" && regeneration.is_none() {
                    let amplifier = number(e.get("amplifier")).unwrap_or(0.0) as i32;
                    let duration = number(e.get("duration")).unwrap_or(0.0) as i32;
                    regeneration = Some((amplifier, duration));
                }
            }
        }
    }
    Some(Food { nutrition, saturation, can_always_eat, rotten, regeneration })
}

// ============================================================================ la vita stimata

/// La vita che avresti dopo aver mangiato (None = non si mostra), come `FoodHelper` di AppleSkin.
fn estimated_health(f: &Frame, saturation: f32, food: &Food) -> Option<f32> {
    let i = &f.inputs;
    let synced = f.synced.as_ref();
    // In pacifico, con fame gia' a 18+ o con veleno/avvizzimento/rigenerazione non si capirebbe.
    if synced.is_some_and(|s| s.peaceful) || i.food >= 18 || i.regeneration {
        return None;
    }
    if i.poisoned_or_withered || i.health >= i.max_health {
        return None;
    }
    let food_level = (i.food + food.nutrition).min(20);
    let mut gained = 0.0;
    if food_level >= 18 && synced.is_none_or(|s| s.regen) {
        let sat = (saturation + food.saturation).min(food_level as f32);
        let exhaustion = synced.map(|s| s.exhaustion).unwrap_or(0.0);
        gained = regen_health(food_level, sat, exhaustion);
    }
    if let Some((amplifier, duration)) = food.regeneration {
        gained += (duration / (50 >> amplifier.clamp(0, 31)).max(1)) as f32;
    }
    let health = (i.health + gained).min(i.max_health);
    (health > i.health).then_some(health)
}

/// Quanta vita ridà la rigenerazione naturale finche' la fame resta a 18 o piu'.
fn regen_health(mut food: i32, mut saturation: f32, mut exhaustion: f32) -> f32 {
    const REGEN_COST: f32 = 6.0;
    const MAX_EXHAUSTION: f32 = 4.0;
    let mut health = 0.0;
    if !exhaustion.is_finite() || !saturation.is_finite() {
        return 0.0;
    }
    // Un tetto alle ripetizioni: il conto converge in poche decine di giri.
    for _ in 0..10_000 {
        if food < 18 {
            break;
        }
        while exhaustion > MAX_EXHAUSTION {
            exhaustion -= MAX_EXHAUSTION;
            if saturation > 0.0 {
                saturation = (saturation - 1.0).max(0.0);
            } else {
                food -= 1;
            }
        }
        if food >= 20 && saturation > f32::MIN_POSITIVE {
            // Rigenerazione veloce: tanti giri uguali fatti in un colpo solo.
            let limited = saturation.min(REGEN_COST);
            let until = f32::from_bits(MAX_EXHAUSTION.to_bits() + 1) - exhaustion;
            let steps = (until / limited).ceil().max(1.0);
            health += limited / REGEN_COST * steps;
            exhaustion += limited * steps;
        } else if food >= 18 {
            health += 1.0;
            exhaustion += REGEN_COST;
        }
    }
    health
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_come_java() {
        // new Random(42).nextInt(10) == 0, poi 3; new Random(0).nextInt(2) == 0 (valori di Java).
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(10), 0);
        assert_eq!(r.next_int(10), 3);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(100), 60);
    }

    #[test]
    fn rigenerazione() {
        // Fame 18, niente saturazione: si recupera finche' l'esaurimento non toglie la fame sotto 18.
        assert!(regen_health(18, 0.0, 0.0) >= 1.0);
        // Sotto 18 niente.
        assert_eq!(regen_health(17, 5.0, 0.0), 0.0);
        // Fame piena e saturazione: rigenerazione veloce, finisce in fretta.
        let h = regen_health(20, 5.0, 0.0);
        assert!(h > 1.0 && h < 20.0, "{h}");
    }
}
