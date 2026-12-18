//! Elytra personalizzate, parte CLIENT: i disegni ricevuti dal server e il disegno sui giocatori.
//!
//! Come si incastrano i pezzi in un fotogramma:
//! 1. Il gioco sta per disegnare le elytra vanilla di un giocatore: il mixin `elytra_wings`
//!    (`player_elytra_geometry`) chiama [`wings_frame`] con l'id del giocatore, il suo UUID e gli
//!    angoli delle ali di QUESTO fotogramma (gli stessi di vanilla: aperte in volo, chiuse a terra).
//!    Se quel giocatore ha un disegno rispondiamo "salta" e le ali vanilla non si disegnano.
//! 2. Subito dopo il gioco chiama i layer delle mod sul giocatore: il nostro [`WingsLayer`] trova
//!    gli angoli salvati al punto 1 e disegna le due ali, texel per texel (a strisce).
//! Cosi' le ali si muovono esattamente come quelle vanilla, senza rifare i conti.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use mod_api::*;

use crate::elytra::{self, Design, OneDesign, Quad};

/// I disegni di tutti (dal server): (UUID, disegno).
static DESIGNS: Mutex<Vec<(u128, Arc<Design>)>> = Mutex::new(Vec::new());
/// Il giocatore di questa finestra: (id dell'entita', UUID).
static LOCAL: Mutex<Option<(u32, u128)>> = Mutex::new(None);
/// L'editor aperto: il disegno che stai facendo (lo vedi addosso nell'anteprima) e gli angoli.
static DRAFT: Mutex<Option<(Arc<Design>, [f32; 3])>> = Mutex::new(None);
/// Gli angoli delle ali di ogni giocatore in questo fotogramma (dal mixin).
static FRAMES: Mutex<Vec<Wings>> = Mutex::new(Vec::new());
/// Il numero del fotogramma: gli angoli valgono solo per quello in cui sono arrivati.
static FRAME: AtomicU64 = AtomicU64::new(0);
/// L'impostazione `custom_elytra` (letta a ogni tick: il mixin e il layer non hanno `host`).
static ENABLED: AtomicBool = AtomicBool::new(true);
/// Ultimo saluto al server (millisecondi).
static HELLO_AT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Wings {
    id: u32,
    angles: [f32; 3],
    crouching: bool,
    /// La velocita' (per l'inclinazione in virata, come vanilla).
    velocity: [f64; 3],
    frame: u64,
}

/// Quando ogni giocatore ha iniziato a planare (in tick, `entity.age`): vanilla piega il corpo
/// in avanti poco alla volta (`ticks^2 / 100`, tutto piegato dopo 10 tick).
static GLIDE_START: Mutex<Vec<(u32, f32)>> = Mutex::new(Vec::new());

/// Prova di confronto (`DFH_ELYTRA_DEBUG=1`): le ali vanilla restano e le nostre sono solo contorni rossi.
fn debug_mode() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("DFH_ELYTRA_DEBUG").is_ok_and(|v| v == "1"))
}

fn debug_design() -> Arc<Design> {
    static D: std::sync::OnceLock<Arc<Design>> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let mut px = vec![0u32; elytra::TEXELS];
        for (r, _, _) in elytra::NET_FACES {
            for y in r[1]..r[1] + r[3] {
                for x in r[0]..r[0] + r[2] {
                    if x == r[0] || y == r[1] || x + 1 == r[0] + r[2] || y + 1 == r[1] + r[3] {
                        px[y * elytra::NET_W + x] = 0xFFFF_0000;
                    }
                }
            }
        }
        Arc::new(Design::new(px))
    })
    .clone()
}

// ============================================================================ dal mixin

/// Per il mixin `elytra_wings`: il gioco sta per disegnare le elytra del giocatore `id`. Vero =
/// "non disegnarle, ci pensiamo noi".
pub fn wings_frame(id: u32, uuid: Option<u128>, angles: [f32; 3], crouching: bool, velocity: [f64; 3]) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    // Il tuo corpo il gioco lo disegna con l'id 0 (e senza UUID): lo riportiamo al tuo id vero.
    let id = real_id(id);
    let uuid = uuid.or_else(|| LOCAL.lock().ok().and_then(|l| *l).filter(|(local, _)| *local == id).map(|(_, u)| u));
    let Some(uuid) = uuid else { return false };
    let debug = debug_mode();
    if !debug && design_of(id, uuid).is_none() {
        return false;
    }
    let frame = FRAME.load(Ordering::Relaxed);
    if let Ok(mut frames) = FRAMES.lock() {
        frames.retain(|w| w.id != id && w.frame + 2 >= frame);
        frames.push(Wings { id, angles, crouching, velocity, frame });
    }
    // Ci serve anche al layer: ricordiamo chi e' `id`.
    remember(id, uuid);
    !debug
}

/// id -> UUID dei giocatori visti dal mixin (il layer conosce solo l'id).
static IDS: Mutex<Vec<(u32, u128)>> = Mutex::new(Vec::new());

fn remember(id: u32, uuid: u128) {
    if let Ok(mut ids) = IDS.lock() {
        if !ids.iter().any(|&(i, u)| i == id && u == uuid) {
            ids.retain(|&(i, _)| i != id);
            ids.push((id, uuid));
            if ids.len() > 256 {
                ids.remove(0);
            }
        }
    }
}

/// Il gioco disegna il TUO giocatore con l'id 0 (nel mondo in terza persona e nelle schermate):
/// per noi e' il tuo id vero, quello che conoscono il layer e il server.
fn real_id(id: u32) -> u32 {
    if id != 0 {
        return id;
    }
    LOCAL.lock().ok().and_then(|l| *l).map_or(0, |(local, _)| local)
}

fn uuid_of(id: u32) -> Option<u128> {
    if let Some((local, uuid)) = LOCAL.lock().ok().and_then(|l| *l) {
        if local == id {
            return Some(uuid);
        }
    }
    IDS.lock().ok()?.iter().find(|(i, _)| *i == id).map(|(_, u)| *u)
}

/// Il disegno da usare per il giocatore: per te, con l'editor aperto, quello che stai facendo.
fn design_of(id: u32, uuid: u128) -> Option<Arc<Design>> {
    let local = LOCAL.lock().ok().and_then(|l| *l);
    if local.is_some_and(|(i, _)| i == id) {
        if let Some((draft, _)) = DRAFT.lock().ok().and_then(|d| d.clone()) {
            return Some(draft);
        }
    }
    DESIGNS.lock().ok()?.iter().find(|(u, _)| *u == uuid).map(|(_, d)| d.clone())
}

// ============================================================================ il layer

/// Il layer sul modello del giocatore che disegna le ali.
pub struct WingsLayer;

impl EntityRenderLayer for WingsLayer {
    fn submit(&self, entity: &EntityRenderState, _parts: Option<&PosedParts>, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        if !ENABLED.load(Ordering::Relaxed) {
            return Ok(());
        }
        let id = real_id(entity.id);
        let frame = FRAME.load(Ordering::Relaxed);
        let local = LOCAL.lock().ok().and_then(|l| *l);
        let draft = DRAFT.lock().ok().and_then(|d| d.clone());
        // Con l'editor aperto, sul tuo personaggio: il disegno nuovo con gli angoli dell'anteprima.
        let (design, angles, crouching, velocity) = match (draft, local) {
            (Some((design, angles)), Some((local_id, _))) if local_id == id => (design, angles, false, [0.0; 3]),
            _ => {
                let Some(wings) = FRAMES.lock().ok().and_then(|f| f.iter().find(|w| w.id == id && w.frame == frame).copied()) else {
                    return Ok(());
                };
                let design = if debug_mode() { Some(debug_design()) } else { uuid_of(id).and_then(|u| design_of(id, u)) };
                let Some(design) = design else { return Ok(()) };
                (design, wings.angles, wings.crouching, wings.velocity)
            }
        };
        let time = entity.age;
        // In volo (e a nuoto o strisciando) il gioco ruota TUTTO il corpo (`setupRotations` di vanilla),
        // ma il sistema che riceve il layer non ha questa rotazione: la rifacciamo noi.
        // Qui davanti e' +z (vanilla ha il giocatore girato di 180 gradi), quindi l'angolo cambia segno.
        draw.push();
        if let Some(living) = &entity.living {
            match living.pose {
                Pose::FallFlying => {
                    // `AvatarRenderer.setupRotations`: piegato in avanti poco alla volta, poi la virata.
                    let ticks = glide_ticks(id, entity.age, true);
                    let k = (ticks * ticks / 100.0).clamp(0.0, 1.0);
                    draw.rotate_about([1.0, 0.0, 0.0], k * (90.0 + living.x_rot), [0.0; 3]);
                    if let Some(roll) = flying_roll(entity.yaw, living.x_rot, velocity) {
                        draw.rotate_about([0.0, 1.0, 0.0], roll.to_degrees(), [0.0; 3]);
                    }
                }
                Pose::Swimming => {
                    let tilt = if living.is_in_water { 90.0 + living.x_rot } else { 90.0 };
                    draw.rotate_about([1.0, 0.0, 0.0], tilt, [0.0; 3]);
                    draw.translate([0.0, -1.0, -0.3]);
                }
                _ => {
                    glide_ticks(id, entity.age, false);
                }
            }
        }
        paint(draw, &design, angles, crouching, time);
        draw.pop();
        Ok(())
    }
}

/// Disegna le due ali nel sistema del giocatore (piedi, girato col corpo).
/// Quanto piu' in basso di vanilla stanno le ali (texel).
const DROP: f32 = 2.0;
/// Quanto piu' vicine alla schiena di vanilla (texel).
const CLOSER: f32 = 1.0;

pub fn paint(draw: &mut dyn BlockEntityDrawContext, design: &Design, angles: [f32; 3], crouching: bool, time: f32) {
    let mut quads: Vec<Quad> = Vec::with_capacity(400);
    draw.push();
    // Nel sistema del modello di Minecraft (+y in giu', davanti verso -z, 16 texel per blocco),
    // come `LivingEntityRenderer`; poi `WingsLayer` sposta le ali di 2 texel indietro.
    draw.scale([1.0, -1.0, -1.0]);
    draw.translate([0.0, -1.501, 0.0]);
    // Vanilla le sposta 2 texel indietro (0,125); su richiesta le teniamo piu' basse (all'altezza
    // delle spalle) e piu' vicine alla schiena.
    draw.translate([0.0, DROP / 16.0, (2.0 - CLOSER) / 16.0]);
    if design.glow {
        draw.set_light(0x00F0_00F0);
    }
    for right in [false, true] {
        let invert = if right { -1.0 } else { 1.0 };
        draw.push();
        // `ModelPart.translateAndRotate`: perno a (+-5, 0 o 3 accovacciato, 0), poi Z, Y, X.
        let y = if crouching { 3.0 } else { 0.0 };
        draw.translate([5.0 * invert / 16.0, y / 16.0, 0.0]);
        draw.rotate_about([0.0, 0.0, 1.0], (invert * angles[2]).to_degrees(), [0.0; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], (invert * angles[1]).to_degrees(), [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], angles[0].to_degrees(), [0.0; 3]);
        draw.scale([1.0 / 16.0; 3]);
        quads.clear();
        elytra::wing_quads(design.wing(right), right, design.effect, time, &mut quads);
        // Da tutti e due i lati, come vanilla (le elytra si disegnano senza togliere il retro: la
        // faccia esterna si vede anche da dentro, dove la texture vanilla e' trasparente).
        for (corners, color) in &quads {
            draw.quad("horizon/white", *corners, [0.0, 0.0, 16.0, 16.0], *color);
            // La copia del retro sta un soffio piu' dentro l'ala: nello stesso punto le due copie
            // (ombreggiate in modo diverso) si contenderebbero i pixel e sfarfallerebbero (z-fighting).
            let back = inward(*corners, right);
            let [a, b, c, d] = back;
            draw.quad("horizon/white", [d, c, b, a], [0.0, 0.0, 16.0, 16.0], *color);
        }
        draw.pop();
    }
    draw.pop();
}

// ============================================================================ hook

pub fn register_layers(event: &mut RegisterEntityLayersEvent<'_>) {
    let layer = Arc::new(WingsLayer);
    for target in [LayerTarget::Player(PlayerModel::Wide), LayerTarget::Player(PlayerModel::Slim)] {
        let _ = event.layers.add(target, layer.clone());
    }
}

/// A ogni fotogramma, prima di disegnarlo.
pub fn new_frame() {
    FRAME.fetch_add(1, Ordering::Relaxed);
}

/// A ogni tick: chi sei, l'impostazione, il saluto al server (all'ingresso, poi ogni minuto).
pub fn tick(host: &mut dyn ClientHost) {
    ENABLED.store(crate::enabled(host, "custom_elytra"), Ordering::Relaxed);
    let local = host.local_player().map(|p| (p.entity().id(), p.uuid()));
    if let Ok(mut l) = LOCAL.lock() {
        *l = local;
    }
    if local.is_none() {
        return;
    }
    let now = host.millis();
    let last = HELLO_AT.load(Ordering::Relaxed);
    if (last == 0 || now.saturating_sub(last) > 60_000) && elytra::hello(host) {
        HELLO_AT.store(now.max(1), Ordering::Relaxed);
    }
}

/// Uscendo dal mondo: si scorda tutto (rientrando il server li rimanda).
pub fn reset() {
    if let Ok(mut d) = DESIGNS.lock() {
        d.clear();
    }
    if let Ok(mut f) = FRAMES.lock() {
        f.clear();
    }
    if let Ok(mut i) = IDS.lock() {
        i.clear();
    }
    HELLO_AT.store(0, Ordering::Relaxed);
}

/// Dal server: il disegno di un giocatore (vuoto = torna vanilla).
pub fn on_design(v: OneDesign, _cx: &mut dyn IPayloadContext) -> Result<(), String> {
    let uuid = crate::hogdrop::join(v.hi, v.lo);
    let design = if v.data.is_empty() { None } else { Design::decode(&v.data) };
    if let Ok(mut designs) = DESIGNS.lock() {
        designs.retain(|(u, _)| *u != uuid);
        if let Some(d) = design {
            designs.push((uuid, Arc::new(d)));
        }
    }
    Ok(())
}

/// Il tuo disegno come lo conosce il server (per l'editor).
pub fn own_design() -> Option<Design> {
    let (_, uuid) = LOCAL.lock().ok().and_then(|l| *l)?;
    DESIGNS.lock().ok()?.iter().find(|(u, _)| *u == uuid).map(|(_, d)| (**d).clone())
}

/// Per l'editor: il disegno da mostrarti addosso (None = editor chiuso) e gli angoli delle ali.
pub fn set_draft(draft: Option<(Design, [f32; 3])>) {
    if let Ok(mut d) = DRAFT.lock() {
        *d = draft.map(|(design, angles)| (Arc::new(design), angles));
    }
}

/// Per l'editor: aggiorna solo gli angoli (a ogni fotogramma), senza copiare il disegno.
pub fn set_draft_angles(angles: [f32; 3]) {
    if let Ok(mut d) = DRAFT.lock() {
        if let Some((_, a)) = d.as_mut() {
            *a = angles;
        }
    }
}

/// Dopo "Applica": il tuo disegno vale subito anche qui (anche se il server non ha la mod).
pub fn set_own(design: Option<Design>) {
    let Some((_, uuid)) = LOCAL.lock().ok().and_then(|l| *l) else { return };
    if let Ok(mut designs) = DESIGNS.lock() {
        designs.retain(|(u, _)| *u != uuid);
        if let Some(d) = design {
            designs.push((uuid, Arc::new(d)));
        }
    }
}


/// Gli angoli di un rettangolo spostati di 0,05 texel verso l'interno del cubo dell'ala (il centro
/// del cubo e' a x = -5 per l'ala sinistra, +5 per la destra, y = 10, z = 1).
fn inward(corners: [[f32; 3]; 4], right: bool) -> [[f32; 3]; 4] {
    let center = [if right { 5.0 } else { -5.0 }, 10.0, 1.0];
    let [a, b, _, d] = corners;
    let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [d[0] - a[0], d[1] - a[1], d[2] - a[2]]);
    let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len == 0.0 {
        return corners;
    }
    // Verso il centro: se la normale punta fuori la giriamo.
    let to_center = [center[0] - a[0], center[1] - a[1], center[2] - a[2]];
    let sign = if n[0] * to_center[0] + n[1] * to_center[1] + n[2] * to_center[2] < 0.0 { -1.0 } else { 1.0 };
    for k in &mut n {
        *k *= sign * 0.05 / len;
    }
    corners.map(|p| [p[0] + n[0], p[1] + n[1], p[2] + n[2]])
}

/// Da quanti tick il giocatore `id` sta planando (0 al primo fotogramma). `flying` falso = ha smesso.
fn glide_ticks(id: u32, age: f32, flying: bool) -> f32 {
    let Ok(mut starts) = GLIDE_START.lock() else { return 10.0 };
    if !flying {
        starts.retain(|(i, _)| *i != id);
        return 0.0;
    }
    match starts.iter().find(|(i, _)| *i == id) {
        // L'eta' ricomincia (rientro nel mondo): si riparte da adesso.
        Some(&(_, start)) if start <= age => age - start,
        _ => {
            starts.retain(|(i, _)| *i != id);
            starts.push((id, age));
            if starts.len() > 256 {
                starts.remove(0);
            }
            0.0
        }
    }
}

/// L'inclinazione in virata di vanilla (`flyingYRot`): l'angolo con segno tra dove guardi e dove
/// vai, sul piano orizzontale. `None` da fermo.
fn flying_roll(yaw: f32, pitch: f32, velocity: [f64; 3]) -> Option<f32> {
    let (yaw, pitch) = ((yaw as f64).to_radians(), (pitch as f64).to_radians());
    // `getViewVector` sul piano orizzontale: (x, z).
    let view = [-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos()];
    let d0 = velocity[0] * velocity[0] + velocity[2] * velocity[2];
    let d1 = view[0] * view[0] + view[1] * view[1];
    if d0 <= 0.0 || d1 <= 0.0 {
        return None;
    }
    let cos = ((velocity[0] * view[0] + velocity[2] * view[1]) / (d0 * d1).sqrt()).clamp(-1.0, 1.0);
    let cross = velocity[0] * view[1] - velocity[2] * view[0];
    Some((cross.signum() * cos.acos()) as f32)
}
