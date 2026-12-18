//! **Elytra personalizzate**: ognuno ridisegna (o ricolora) le sue elytra e TUTTI le vedono.
//!
//! Qui c'e' quello che serve a tutte le parti:
//! - il **disegno** (`Design`): l'ala come la "rete" (net) della texture vanilla, 24x22 texel,
//!   0xAARRGGBB (alfa 0 = buco: cosi' si cambia anche la FORMA), l'ala destra uguale (specchio)
//!   o diversa, un effetto animato e la luce propria;
//! - come si impacchetta per la rete (tavolozza + un byte per texel, ~600 byte);
//! - la **geometria** dell'ala vanilla (`ElytraModel`: un cubo 10x20x2 gonfiato di 1), per
//!   disegnare ogni striscia di texel uguali come un rettangolo colorato;
//! - i pacchetti: client -> server "ecco il mio disegno", server -> client "ecco quello di X".
//!
//! Il resto: `elytra_server.rs` (salva e distribuisce), `elytra_render.rs` (le disegna sui
//! giocatori), `elytra_editor.rs` (la schermata dell'editor).

use std::sync::OnceLock;

use mod_api::*;

use crate::{MOD_ID, elytra_render as render, elytra_server as server};

/// La rete dell'ala nella texture vanilla 64x32 parte da (22, 0) ed e' larga 24 e alta 22.
pub const NET_X: usize = 22;
pub const NET_W: usize = 24;
pub const NET_H: usize = 22;
pub const TEXELS: usize = NET_W * NET_H;
const VERSION: u8 = 1;
/// Colori al massimo in un disegno (oltre si arrotondano).
const MAX_COLORS: usize = 200;

/// Gli effetti animati (calcolati da ogni client col suo orologio: niente rete a ogni tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None = 0,
    Rainbow = 1,
    Pulse = 2,
    Sparkle = 3,
    Wave = 4,
}

impl Effect {
    pub const ALL: [Effect; 5] = [Effect::None, Effect::Rainbow, Effect::Pulse, Effect::Sparkle, Effect::Wave];

    fn from_u8(v: u8) -> Effect {
        Effect::ALL.get(v as usize).copied().unwrap_or(Effect::None)
    }

    /// La chiave della traduzione e il nome inglese.
    pub fn name(self) -> (&'static str, &'static str) {
        match self {
            Effect::None => ("elytra.effect.none", "None"),
            Effect::Rainbow => ("elytra.effect.rainbow", "Rainbow"),
            Effect::Pulse => ("elytra.effect.pulse", "Pulse"),
            Effect::Sparkle => ("elytra.effect.sparkle", "Sparkles"),
            Effect::Wave => ("elytra.effect.wave", "Wave"),
        }
    }
}

/// Un disegno di elytra.
#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    /// L'ala sinistra: TEXELS colori 0xAARRGGBB, riga per riga.
    pub left: Vec<u32>,
    /// L'ala destra se e' diversa; `None` = lo specchio della sinistra (come vanilla).
    pub right: Option<Vec<u32>>,
    pub effect: Effect,
    /// Le ali fanno luce propria (si vedono anche al buio).
    pub glow: bool,
}

impl Design {
    pub fn new(left: Vec<u32>) -> Design {
        Design { left, right: None, effect: Effect::None, glow: false }
    }

    /// I texel di un'ala.
    pub fn wing(&self, right: bool) -> &[u32] {
        match (&self.right, right) {
            (Some(r), true) => r,
            _ => &self.left,
        }
    }

    /// In byte, per la rete e per i file: versione, effetto, opzioni, tavolozza, un byte per texel.
    ///
    /// CONCETTO RUST - `Vec<u8>` come "busta": scriviamo i numeri uno dopo l'altro con
    /// `push`/`extend_from_slice`, e `decode` li rilegge nello stesso ordine.
    pub fn encode(&self) -> Vec<u8> {
        let mut palette: Vec<u32> = Vec::new();
        let mut mask = 0xFFFF_FFFFu32;
        // Se ci sono troppi colori li arrotondiamo un po' alla volta (si perde un filo di sfumatura):
        // ogni giro toglie il bit piu' basso di rosso, verde e blu.
        for shift in 0..8 {
            let m = (0xFFu32 << shift) & 0xFF;
            mask = 0xFF00_0000 | m << 16 | m << 8 | m;
            palette.clear();
            let all = self.left.iter().chain(self.right.iter().flatten());
            for &c in all {
                let c = solid(c) & mask;
                if c != 0 && !palette.contains(&c) {
                    palette.push(c);
                }
            }
            if palette.len() <= MAX_COLORS {
                break;
            }
        }
        let index = |c: u32| -> u8 {
            let c = solid(c) & mask;
            if c == 0 { 0 } else { palette.iter().position(|&p| p == c).map_or(0, |i| i as u8 + 1) }
        };
        let mut out = vec![VERSION, self.effect as u8, (self.right.is_some() as u8) | (self.glow as u8) << 1, palette.len() as u8];
        for c in &palette {
            out.extend_from_slice(&c.to_be_bytes());
        }
        out.extend(self.left.iter().map(|&c| index(c)));
        if let Some(right) = &self.right {
            out.extend(right.iter().map(|&c| index(c)));
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Design> {
        let (&version, rest) = bytes.split_first()?;
        if version != VERSION || rest.len() < 3 {
            return None;
        }
        let (effect, flags, count) = (rest[0], rest[1], rest[2] as usize);
        let mut at = 3;
        let mut palette = vec![0u32];
        for _ in 0..count {
            palette.push(u32::from_be_bytes(rest.get(at..at + 4)?.try_into().ok()?));
            at += 4;
        }
        let mut wing = || -> Option<Vec<u32>> {
            let cells = rest.get(at..at + TEXELS)?;
            at += TEXELS;
            cells.iter().map(|&i| palette.get(i as usize).copied()).collect()
        };
        let left = wing()?;
        let right = if flags & 1 != 0 { Some(wing()?) } else { None };
        Some(Design { left, right, effect: Effect::from_u8(effect), glow: flags & 2 != 0 })
    }
}

/// Un texel "pieno" (alfa >= 128) diventa opaco, uno "vuoto" diventa 0 (buco).
pub fn solid(c: u32) -> u32 {
    if c >> 24 >= 0x80 { c | 0xFF00_0000 } else { 0 }
}

// ============================================================================ effetti

/// Il colore di un texel nell'istante `time` (in tick, con i decimali) con l'effetto scelto.
pub fn shade(color: u32, effect: Effect, x: usize, y: usize, time: f32) -> u32 {
    let (r, g, b) = (((color >> 16) & 0xFF) as f32, ((color >> 8) & 0xFF) as f32, (color & 0xFF) as f32);
    let scale = |k: f32| {
        let f = |v: f32| (v * k).clamp(0.0, 255.0) as u32;
        0xFF00_0000 | f(r) << 16 | f(g) << 8 | f(b)
    };
    match effect {
        Effect::None => color,
        Effect::Rainbow => {
            // L'arcobaleno scorre lungo l'ala; la luminosita' resta quella del disegno.
            let light = (0.30 * r + 0.59 * g + 0.11 * b) / 255.0;
            let hue = (time * 4.0 + y as f32 * 9.0 + x as f32 * 3.0).rem_euclid(360.0);
            0xFF00_0000 | crate::crosshair::hsv(hue, 0.75, 0.30 + 0.70 * light) & 0x00FF_FFFF
        }
        Effect::Pulse => scale(0.78 + 0.22 * (time * 0.16).sin() + 0.12),
        Effect::Wave => scale(0.85 + 0.25 * (time * 0.25 - y as f32 * 0.45).sin()),
        Effect::Sparkle => {
            // Ogni 3 tick alcuni texel a caso brillano di bianco.
            let step = (time / 3.0) as u32;
            let h = (x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ step.wrapping_mul(83_492_791);
            if h % 47 == 0 { 0xFFFF_FFFF } else if h % 47 == 1 { scale(1.5) } else { color }
        }
    }
}

// ============================================================================ geometria dell'ala

/// Una faccia del cubo dell'ala: i 4 angoli (in pixel del modello, ala SINISTRA) e il rettangolo
/// della rete che ci va sopra (u1, v1, u2, v2), nell'ordine dei `Polygon` di Minecraft:
/// angolo 0 = (u2, v1), 1 = (u1, v1), 2 = (u1, v2), 3 = (u2, v2).
struct Face {
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
}

/// Le 6 facce dell'ala sinistra vanilla: `addBox(-10, 0, 0, 10, 20, 2)` gonfiato di 1
/// (`CubeDeformation(1)`), texture da (22, 0) (qui contata dall'inizio della rete).
fn faces() -> [Face; 6] {
    let (x0, y0, z0, x1, y1, z1) = (-11.0, -1.0, -1.0, 1.0, 21.0, 3.0);
    let p = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let (d, w, h) = (2.0, 10.0, 20.0);
    let face = |i: [usize; 4], uv: [f32; 4]| Face { corners: i.map(|k| p[k]), uv };
    [
        face([5, 4, 0, 1], [d, 0.0, d + w, d]),                     // sotto (nel modello: y piu' piccolo)
        face([2, 3, 7, 6], [d + w, d, d + w + w, 0.0]),             // sopra
        face([0, 4, 7, 3], [0.0, d, d, d + h]),                     // ovest
        face([1, 0, 3, 2], [d, d, d + w, d + h]),                   // nord (davanti)
        face([5, 1, 2, 6], [d + w, d, d + w + d, d + h]),           // est
        face([4, 5, 6, 7], [d + w + d, d, d + w + d + w, d + h]),   // sud (dietro)
    ]
}

/// Un rettangolo da disegnare: 4 angoli (pixel del modello, nell'ordine che il gioco vuole:
/// in alto a sinistra, in basso a sinistra, in basso a destra, in alto a destra) e il colore.
pub type Quad = ([[f32; 3]; 4], u32);

/// Tutti i rettangoli di un'ala: ogni riga di ogni faccia, con i texel vicini dello stesso colore
/// uniti in una striscia. `mirror` = ala destra (specchio in x). `time` serve agli effetti.
pub fn wing_quads(pixels: &[u32], mirror: bool, effect: Effect, time: f32, out: &mut Vec<Quad>) {
    for face in faces() {
        let [u1, v1, u2, v2] = face.uv;
        let [c0, c1, c2, c3] = face.corners;
        // Il punto della faccia a (s, t), con s da u1 (0) a u2 (1) e t da v1 (0) a v2 (1).
        let at = |s: f32, t: f32| -> [f32; 3] {
            std::array::from_fn(|k| {
                let top = c1[k] + (c0[k] - c1[k]) * s;
                let bottom = c2[k] + (c3[k] - c2[k]) * s;
                top + (bottom - top) * t
            })
        };
        let (umin, umax) = (u1.min(u2) as usize, u1.max(u2) as usize);
        let (vmin, vmax) = (v1.min(v2) as usize, v1.max(v2) as usize);
        let s = |u: f32| (u - u1) / (u2 - u1);
        let t = |v: f32| (v - v1) / (v2 - v1);
        for y in vmin..vmax {
            let mut x = umin;
            while x < umax {
                let color = solid(pixels.get(y * NET_W + x).copied().unwrap_or(0));
                let mut end = x + 1;
                if effect != Effect::Sparkle {
                    while end < umax && solid(pixels[y * NET_W + end]) == color {
                        end += 1;
                    }
                }
                if color != 0 {
                    let (sa, sb) = (s(x as f32), s(end as f32));
                    let (ta, tb) = (t(y as f32), t(y as f32 + 1.0));
                    let (sa, sb) = (sa.min(sb), sa.max(sb));
                    let (ta, tb) = (ta.min(tb), ta.max(tb));
                    let mut corners = [at(sa, ta), at(sa, tb), at(sb, tb), at(sb, ta)];
                    if mirror {
                        for c in &mut corners {
                            c[0] = -c[0];
                        }
                        corners.reverse();
                    }
                    out.push((corners, shade(color, effect, x, y, time) & 0x00FF_FFFF));
                }
                x = end;
            }
        }
    }
}

/// Quali texel della rete stanno su una faccia (gli altri non si vedono mai): per l'editor.
pub fn used(x: usize, y: usize) -> bool {
    // Riga 0-1: solo le due facce sopra/sotto (da 2 a 22); righe 2-21: tutta la larghezza.
    if y < 2 { (2..22).contains(&x) } else { x < NET_W && y < NET_H }
}

/// Le facce della rete per l'editor: (rettangolo x, y, w, h nella rete, chiave, nome inglese).
pub const NET_FACES: [([usize; 4], &str, &str); 6] = [
    ([2, 0, 10, 2], "elytra.face.top", "Top"),
    ([12, 0, 10, 2], "elytra.face.bottom", "Bottom"),
    ([0, 2, 2, 20], "elytra.face.inner_edge", "Edge"),
    ([2, 2, 10, 20], "elytra.face.inside", "Inside"),
    ([12, 2, 2, 20], "elytra.face.outer_edge", "Edge"),
    ([14, 2, 10, 20], "elytra.face.outside", "Outside"),
];

// ============================================================================ i pacchetti

/// Client -> server: "ho le elytra personalizzate, mandami i disegni di tutti".
#[derive(PayloadCodec, Clone, Debug)]
pub struct Hello {
    pub v: u8,
}

/// Client -> server: il mio disegno (vuoto = torno alle elytra vanilla).
#[derive(PayloadCodec, Clone, Debug)]
pub struct SetDesign {
    pub data: Vec<u8>,
}

/// Server -> client: il disegno del giocatore (hi, lo) (vuoto = vanilla).
#[derive(PayloadCodec, Clone, Debug)]
pub struct OneDesign {
    pub hi: i64,
    pub lo: i64,
    pub data: Vec<u8>,
}

static HELLO: OnceLock<ToServer<Hello>> = OnceLock::new();
static SET: OnceLock<ToServer<SetDesign>> = OnceLock::new();
static ONE: OnceLock<ToClient<OneDesign>> = OnceLock::new();

fn id(name: &str) -> PayloadId {
    PayloadId(format!("{MOD_ID}:elytra_{name}"))
}

/// All'avvio: i pacchetti, facoltativi (un server senza la mod non rifiuta nessuno).
pub fn register(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let base = payloads.registrar("1");
    let mut view = base.optional();
    let _ = HELLO.set(view.play_to_server_typed::<Hello>(id("hello"), |v, cx| server::on_hello(v, cx)));
    let _ = SET.set(view.play_to_server_typed::<SetDesign>(id("set"), |v, cx| server::on_set(v, cx)));
    let _ = ONE.set(view.play_to_client_typed::<OneDesign>(id("one"), |v, cx| render::on_design(v, cx)));
}

pub fn hello(host: &mut dyn ClientHost) -> bool {
    HELLO.get().is_some_and(|t| t.send(host, &Hello { v: 1 }).is_ok())
}

pub fn send_design(host: &mut dyn ClientHost, design: Option<&Design>) -> bool {
    let data = design.map(Design::encode).unwrap_or_default();
    SET.get().is_some_and(|t| t.send(host, &SetDesign { data }).is_ok())
}

pub fn to_player(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, data: &[u8]) {
    if let Some(t) = ONE.get() {
        let (hi, lo) = crate::hogdrop::split(uuid);
        let _ = t.send(host, player, &OneDesign { hi, lo, data: data.to_vec() });
    }
}

// ============================================================================ la texture vanilla

/// La rete dell'ala vanilla (o del resource pack attivo), letta dalle risorse del gioco. Se non si
/// trova, un'ala grigia semplice.
pub fn vanilla(host: &dyn ClientHost) -> Vec<u32> {
    let id = Identifier::parse("minecraft:textures/entity/equipment/wings/elytra.png").ok();
    let image = id
        .and_then(|id| host.resource(PackType::ClientResources, &id))
        .and_then(|bytes| crate::pngread::decode(&bytes));
    match image {
        Some(img) if img.w >= 64 && img.h >= 32 => {
            // Un resource pack in alta definizione (128x64...): un texel ogni `k` pixel.
            let k = img.w / 64;
            (0..TEXELS)
                .map(|i| {
                    let (x, y) = (NET_X + i % NET_W, i / NET_W);
                    img.px.get(y * k * img.w + x * k).copied().unwrap_or(0)
                })
                .collect()
        }
        _ => (0..TEXELS)
            .map(|i| {
                let (x, y) = (i % NET_W, i / NET_W);
                if !used(x, y) {
                    return 0;
                }
                let v = 0x60 + ((x * 7 + y * 13) % 5) as u32 * 8;
                0xFF00_0000 | v << 16 | v << 8 | (v + 16)
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Design {
        let left: Vec<u32> = (0..TEXELS).map(|i| if i % 5 == 0 { 0 } else { 0xFF00_0000 | (i as u32 * 977) & 0xFF_FFFF }).collect();
        Design::new(left)
    }

    #[test]
    fn avanti_e_indietro() {
        let mut d = sample();
        d.effect = Effect::Wave;
        d.glow = true;
        let back = Design::decode(&d.encode()).unwrap();
        assert_eq!(back.effect, Effect::Wave);
        assert!(back.glow);
        assert_eq!(back.right, None);
        // Troppi colori: arrotondati, ma i buchi restano buchi.
        for (a, b) in d.left.iter().zip(&back.left) {
            assert_eq!(*a == 0, *b == 0);
        }
        let mut d2 = Design::new(vec![0xFF12_3456; TEXELS]);
        d2.right = Some(vec![0; TEXELS]);
        let back = Design::decode(&d2.encode()).unwrap();
        assert_eq!(back, d2);
        assert!(d2.encode().len() < 2 * TEXELS + 16);
    }

    #[test]
    fn un_ala_piena_fa_sei_facce() {
        let mut out = Vec::new();
        wing_quads(&vec![0xFFFF_FFFF; TEXELS], false, Effect::None, 0.0, &mut out);
        // Una striscia per riga di ogni faccia: 2 + 2 + 20 * 4.
        assert_eq!(out.len(), 84);
        // L'ala sinistra va da x = -11 a 1; lo specchio da -1 a 11.
        let xs = |q: &[Quad]| q.iter().flat_map(|(c, _)| c.iter().map(|p| p[0])).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
        assert_eq!(xs(&out), (-11.0, 1.0));
        let mut mirrored = Vec::new();
        wing_quads(&vec![0xFFFF_FFFF; TEXELS], true, Effect::None, 0.0, &mut mirrored);
        assert_eq!(xs(&mirrored), (-1.0, 11.0));
    }

    #[test]
    fn i_buchi_non_si_disegnano() {
        let mut out = Vec::new();
        wing_quads(&vec![0; TEXELS], false, Effect::Rainbow, 3.0, &mut out);
        assert!(out.is_empty());
    }
}
