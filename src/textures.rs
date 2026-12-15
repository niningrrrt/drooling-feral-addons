//! Le texture dell'HUD scelte dal giocatore (tasto col cuore nel menu di pausa): cuori, fame,
//! armatura, hotbar; per bolle e barra dell'esperienza solo la tonalita'.
//!
//! COME ARRIVANO NEL GIOCO: la mod scrive un resource pack VERO, `resourcepacks/DFH Textures`,
//! con dentro solo le texture cambiate, e chiede al gioco di ricaricare le risorse (come F3+T).
//! Il ricaricamento lo fa il mixin `return_to_pause` (vedi `horizon-mod.toml`): nessuna API lo
//! permette. Il mixin mette anche il pack in cima alla lista, sopra quello della Drooling Feral
//! (che ricolora gli stessi sprite). Cosi' cuori che lampeggiano, hardcore, veleno... restano
//! tutti quelli del gioco: cambia solo il disegno. E il pack si puo' perfino regalare agli amici.
//!
//! I pixel stanno in `config/dfh_drooling_feral_addons/textures.txt` (testo, come il mirino); i
//! preset in `texture_presets/1.txt`, `2.txt`, `3.txt`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use mod_api::*;

use crate::crosshair::{hsv, to_hsv};
use crate::sprite_defaults::{ALPHABET, DEFAULTS};
use crate::{MOD_ID, png};

/// La cartella del pack dentro `resourcepacks/` e il suo id nella lista dei pack del gioco.
pub const PACK_FOLDER: &str = "DFH Textures";
pub const PACK_ID: &str = "file/DFH Textures";
/// Quanti preset si possono salvare.
pub const PRESETS: usize = 3;

// ============================================================================ cosa si puo' cambiare

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Hearts,
    Hunger,
    Armor,
    Hotbar,
    Air,
    Experience,
}

pub const GROUPS: [Group; 6] = [Group::Hearts, Group::Hunger, Group::Armor, Group::Hotbar, Group::Air, Group::Experience];

impl Group {
    /// Per le traduzioni (`tex.group.<key>`) e il testo inglese se manca.
    pub fn key(self) -> (&'static str, &'static str) {
        match self {
            Group::Hearts => ("hearts", "Hearts"),
            Group::Hunger => ("hunger", "Hunger"),
            Group::Armor => ("armor", "Armor"),
            Group::Hotbar => ("hotbar", "Hotbar"),
            Group::Air => ("air", "Air"),
            Group::Experience => ("experience", "Experience"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Si disegna pixel per pixel.
    Pixels,
    /// Si cambia solo il colore (tonalita', saturazione, luminosita') di tutti i `members`.
    Tint,
}

/// Una casella della schermata di scelta.
pub struct Entry {
    /// Il nome nei file: per i `Pixels` e' lo sprite (sotto `gui/sprites/hud/`).
    pub id: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// Per i `Tint`: gli sprite colorati insieme.
    pub members: &'static [&'static str],
    /// Il nome inglese (le traduzioni sono `tex.<id con . al posto di />`).
    pub name: &'static str,
}

const fn px(id: &'static str, group: Group, name: &'static str) -> Entry {
    Entry { id, group, kind: Kind::Pixels, members: &[], name }
}

pub const ENTRIES: &[Entry] = &[
    px("heart/full", Group::Hearts, "Heart"),
    px("heart/half", Group::Hearts, "Half heart"),
    px("heart/container", Group::Hearts, "Empty heart"),
    px("heart/hardcore_full", Group::Hearts, "Hardcore heart"),
    px("heart/hardcore_half", Group::Hearts, "Hardcore half heart"),
    px("heart/container_hardcore", Group::Hearts, "Hardcore empty heart"),
    px("heart/absorbing_full", Group::Hearts, "Absorption heart"),
    px("heart/absorbing_half", Group::Hearts, "Absorption half heart"),
    px("heart/poisoned_full", Group::Hearts, "Poisoned heart"),
    px("heart/poisoned_half", Group::Hearts, "Poisoned half heart"),
    px("heart/withered_full", Group::Hearts, "Withered heart"),
    px("heart/withered_half", Group::Hearts, "Withered half heart"),
    px("heart/frozen_full", Group::Hearts, "Frozen heart"),
    px("heart/frozen_half", Group::Hearts, "Frozen half heart"),
    px("heart/vehicle_full", Group::Hearts, "Mount heart"),
    px("heart/vehicle_half", Group::Hearts, "Mount half heart"),
    px("heart/vehicle_container", Group::Hearts, "Mount empty heart"),
    px("food_full", Group::Hunger, "Food"),
    px("food_half", Group::Hunger, "Half food"),
    px("food_empty", Group::Hunger, "Empty food"),
    px("food_full_hunger", Group::Hunger, "Food (Hunger effect)"),
    px("food_half_hunger", Group::Hunger, "Half food (Hunger effect)"),
    px("food_empty_hunger", Group::Hunger, "Empty food (Hunger effect)"),
    // AppleSkin: il contorno dorato della saturazione sopra i cosciotti.
    px("appleskin/saturation_full", Group::Hunger, "Saturation"),
    px("appleskin/saturation_three_quarters", Group::Hunger, "Saturation (3/4)"),
    px("appleskin/saturation_half", Group::Hunger, "Half saturation"),
    px("appleskin/saturation_quarter", Group::Hunger, "Saturation (1/4)"),
    px("armor_full", Group::Armor, "Armor"),
    px("armor_half", Group::Armor, "Half armor"),
    px("armor_empty", Group::Armor, "Empty armor"),
    px("hotbar", Group::Hotbar, "Hotbar"),
    px("hotbar_selection", Group::Hotbar, "Selected slot"),
    px("hotbar_offhand_left", Group::Hotbar, "Offhand slot (left)"),
    px("hotbar_offhand_right", Group::Hotbar, "Offhand slot (right)"),
    Entry { id: "air", group: Group::Air, kind: Kind::Tint, members: &["air", "air_bursting", "air_empty"], name: "Air bubbles" },
    Entry {
        id: "experience",
        group: Group::Experience,
        kind: Kind::Tint,
        members: &["experience_bar_background", "experience_bar_progress"],
        name: "Experience bar",
    },
];

pub fn entry(id: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// Le texture "figlie" calcolate da una cambiata: i cuori che lampeggiano quando prendi danno.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Derive {
    /// Schiarito verso il bianco, come i cuori pieni vanilla quando lampeggiano.
    Lighten,
    /// Il bordo diventa bianco, come i cuori vuoti vanilla quando lampeggiano.
    Outline,
}

fn derived(name: &str) -> Option<(String, Derive)> {
    if !name.starts_with("heart/") || name.starts_with("heart/vehicle") {
        return None;
    }
    let kind = if name.contains("container") { Derive::Outline } else { Derive::Lighten };
    Some((format!("{name}_blinking"), kind))
}

// ============================================================================ immagini

/// Un'immagine: `px` sono `w * h` colori 0xAARRGGBB, riga dopo riga (0 = trasparente).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Image {
    pub fn get(&self, x: usize, y: usize) -> u32 {
        self.px[y * self.w + x]
    }

    fn derive(&self, how: Derive) -> Image {
        let mut out = self.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                let p = self.get(x, y);
                if p >> 24 == 0 {
                    continue;
                }
                out.px[y * self.w + x] = match how {
                    Derive::Lighten => lerp(p, 0xFFFF_FFFF, 0.55) | (p & 0xFF00_0000),
                    Derive::Outline => {
                        // Un pixel di bordo ha accanto un pixel trasparente (o il bordo dell'immagine).
                        let clear = |dx: isize, dy: isize| {
                            let (nx, ny) = (x as isize + dx, y as isize + dy);
                            nx < 0 || ny < 0 || nx >= self.w as isize || ny >= self.h as isize
                                || self.get(nx as usize, ny as usize) >> 24 == 0
                        };
                        if clear(-1, 0) || clear(1, 0) || clear(0, -1) || clear(0, 1) { 0xFFFF_FFFF } else { p }
                    }
                };
            }
        }
        out
    }

    fn tinted(&self, tint: Tint) -> Image {
        Image { w: self.w, h: self.h, px: self.px.iter().map(|&p| tint.apply(p)).collect() }
    }
}

/// Da `a` verso `b` (solo i colori, non l'opacita').
pub fn lerp(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << shift
    };
    ch(16) | ch(8) | ch(0)
}

/// I pixel di partenza (Drooling Feral o vanilla) di uno sprite, letti una volta sola.
pub fn default_image(name: &str) -> Option<&'static Image> {
    static ALL: OnceLock<Vec<(&'static str, Image)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let alphabet: Vec<char> = ALPHABET.chars().collect();
        let index = |c: char| alphabet.iter().position(|&a| a == c).unwrap_or(0);
        DEFAULTS
            .iter()
            .map(|base| {
                let chars: Vec<char> = base.pixels.chars().collect();
                let px = chars
                    .chunks(base.digits)
                    .map(|code| {
                        let i = code.iter().fold(0, |acc, &c| acc * alphabet.len() + index(c));
                        base.palette.get(i).copied().unwrap_or(0)
                    })
                    .collect();
                (base.name, Image { w: base.width, h: base.height, px })
            })
            .collect()
    });
    all.iter().find(|(n, _)| *n == name).map(|(_, image)| image)
}

// ============================================================================ tinte

/// Il colore di un gruppo "solo tonalita'": gradi di tonalita' in piu' (-180..180) e saturazione e
/// luminosita' moltiplicate (0..2, 1 = come prima).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tint {
    pub hue: f32,
    pub sat: f32,
    pub val: f32,
}

impl Tint {
    pub const NONE: Tint = Tint { hue: 0.0, sat: 1.0, val: 1.0 };

    pub fn is_none(&self) -> bool {
        self.hue.abs() < 0.5 && (self.sat - 1.0).abs() < 0.005 && (self.val - 1.0).abs() < 0.005
    }

    pub fn apply(&self, p: u32) -> u32 {
        if p >> 24 == 0 || self.is_none() {
            return p;
        }
        let (h, s, v) = to_hsv(p);
        hsv(h + self.hue, (s * self.sat).clamp(0.0, 1.0), (v * self.val).clamp(0.0, 1.0)) & 0x00FF_FFFF | (p & 0xFF00_0000)
    }
}

// ============================================================================ un insieme di texture

/// Tutte le scelte del giocatore: le immagini cambiate e le tinte. Quello che manca e' "come prima".
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Set {
    pub images: Vec<(String, Image)>,
    pub tints: Vec<(String, Tint)>,
}

impl Set {
    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.tints.is_empty()
    }

    pub fn tint(&self, id: &str) -> Tint {
        self.tints.iter().find(|(k, _)| k == id).map(|(_, t)| *t).unwrap_or(Tint::NONE)
    }

    /// Lo sprite `name` come si vedra' nel gioco con queste scelte.
    pub fn shown(&self, name: &str) -> Option<Image> {
        if let Some((_, image)) = self.images.iter().find(|(k, _)| k == name) {
            return Some(image.clone());
        }
        let base = default_image(name)?;
        let tint = ENTRIES.iter().find(|e| e.kind == Kind::Tint && e.members.contains(&name)).map(|e| self.tint(e.id));
        Some(match tint {
            Some(t) if !t.is_none() => base.tinted(t),
            _ => base.clone(),
        })
    }

    /// Cambia un'immagine; uguale a quella di partenza = tolta (resta quella del gioco).
    pub fn set_image(&mut self, name: &str, image: Image) {
        self.images.retain(|(k, _)| k != name);
        if default_image(name) != Some(&image) {
            self.images.push((name.to_string(), image));
        }
    }

    pub fn set_tint(&mut self, id: &str, tint: Tint) {
        self.tints.retain(|(k, _)| k != id);
        if !tint.is_none() {
            self.tints.push((id.to_string(), tint));
        }
    }

    pub fn is_modified(&self, entry: &Entry) -> bool {
        match entry.kind {
            Kind::Pixels => self.images.iter().any(|(k, _)| k == entry.id),
            Kind::Tint => !self.tint(entry.id).is_none(),
        }
    }

    pub fn modified_count(&self) -> usize {
        ENTRIES.iter().filter(|e| self.is_modified(e)).count()
    }

    /// Il testo del file: `image <nome> <l> <a>` seguito da `a` righe di parole (`.` = trasparente,
    /// `AARRGGBB` = colore), e `tint <id> <tonalita'> <saturazione> <luminosita'>`.
    pub fn to_text(&self) -> String {
        let mut text = String::from("# Drooling Feral Addons - texture dell'HUD\n");
        for (name, image) in &self.images {
            text.push_str(&format!("image {name} {} {}\n", image.w, image.h));
            for row in image.px.chunks(image.w) {
                let words: Vec<String> =
                    row.iter().map(|&p| if p >> 24 == 0 { ".".to_string() } else { format!("{p:08X}") }).collect();
                text.push_str(&words.join(" "));
                text.push('\n');
            }
        }
        for (id, t) in &self.tints {
            text.push_str(&format!("tint {id} {:.1} {:.3} {:.3}\n", t.hue, t.sat, t.val));
        }
        text
    }

    /// Legge il file. Un pezzo rovinato (o di uno sprite che non conosciamo) si salta: il resto resta.
    pub fn parse(text: &str) -> Set {
        let mut set = Set::default();
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).peekable();
        while let Some(line) = lines.next() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["image", name, w, h] => {
                    let (Ok(w), Ok(h)) = (w.parse::<usize>(), h.parse::<usize>()) else { continue };
                    let mut px = Vec::with_capacity(w * h);
                    for _ in 0..h {
                        let Some(row) = lines.next_if(|l| !l.starts_with("image ") && !l.starts_with("tint ")) else { break };
                        px.extend(row.split_whitespace().map(|word| match word {
                            "." => 0,
                            hex => u32::from_str_radix(hex, 16).ok().filter(|p| p >> 24 != 0).unwrap_or(0),
                        }));
                    }
                    let known = default_image(name).is_some_and(|d| d.w == w && d.h == h);
                    if known && px.len() == w * h {
                        set.set_image(name, Image { w, h, px });
                    }
                }
                ["tint", id, hue, sat, val] => {
                    let (Ok(hue), Ok(sat), Ok(val)) = (hue.parse::<f32>(), sat.parse::<f32>(), val.parse::<f32>()) else { continue };
                    if entry(id).is_some_and(|e| e.kind == Kind::Tint) {
                        let tint = Tint { hue: hue.clamp(-180.0, 180.0), sat: sat.clamp(0.0, 2.0), val: val.clamp(0.0, 2.0) };
                        set.set_tint(id, tint);
                    }
                }
                _ => {}
            }
        }
        set
    }

    /// I file PNG del resource pack: (percorso dentro `textures/gui/sprites/hud/`, immagine).
    fn sprites(&self) -> Vec<(String, Image)> {
        let mut out = Vec::new();
        for (name, image) in &self.images {
            if let Some((child, how)) = derived(name) {
                out.push((child, image.derive(how)));
            }
            out.push((name.clone(), image.clone()));
        }
        for (id, tint) in &self.tints {
            for member in entry(id).map(|e| e.members).unwrap_or(&[]) {
                if let Some(base) = default_image(member) {
                    out.push((member.to_string(), base.tinted(*tint)));
                }
            }
        }
        out
    }
}

// ============================================================================ file, pack e preset

static CURRENT: Mutex<Option<Set>> = Mutex::new(None);
/// Il mixin lo legge (e lo spegne) a ogni tick: vero = "ricarica le risorse".
static RELOAD: AtomicBool = AtomicBool::new(false);
/// C'e' il nostro pack (va messo in cima alla lista) o no (va tolto).
static PACK_ON: AtomicBool = AtomicBool::new(false);

pub fn take_reload() -> bool {
    RELOAD.swap(false, Ordering::Relaxed)
}

pub fn pack_on() -> bool {
    PACK_ON.load(Ordering::Relaxed)
}

fn config_dir(host: &dyn ClientHost) -> PathBuf {
    host.instance_dir().join("config").join(MOD_ID)
}

fn preset_path(host: &dyn ClientHost, slot: usize) -> PathBuf {
    config_dir(host).join("texture_presets").join(format!("{}.txt", slot + 1))
}

/// Le scelte in uso (la prima volta lette dal file).
pub fn current(host: &dyn ClientHost) -> Set {
    let Ok(mut current) = CURRENT.lock() else { return Set::default() };
    current
        .get_or_insert_with(|| {
            std::fs::read_to_string(config_dir(host).join("textures.txt")).map(|t| Set::parse(&t)).unwrap_or_default()
        })
        .clone()
}

fn write(path: PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)
}

/// Mette in uso `set`: file di testo, resource pack e ricaricamento delle risorse.
pub fn apply(host: &dyn ClientHost, set: &Set) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(set.clone());
    }
    let _ = write(config_dir(host).join("textures.txt"), set.to_text().as_bytes());
    let dir = host.instance_dir().join("resourcepacks").join(PACK_FOLDER);
    // Solo i file nostri: via la cartella `assets` vecchia, poi i PNG nuovi.
    let _ = std::fs::remove_dir_all(dir.join("assets"));
    if set.is_empty() {
        let _ = std::fs::remove_file(dir.join("pack.mcmeta"));
        let _ = std::fs::remove_file(dir.join("pack.png"));
        let _ = std::fs::remove_dir(&dir);
        PACK_ON.store(false, Ordering::Relaxed);
    } else {
        let hud = dir.join("assets").join("minecraft").join("textures").join("gui").join("sprites").join("hud");
        for (name, image) in set.sprites() {
            let _ = write(hud.join(format!("{name}.png")), &png::encode(image.w, image.h, &image.px));
        }
        let _ = write(dir.join("pack.mcmeta"), PACK_MCMETA.as_bytes());
        let _ = write(dir.join("pack.png"), &pack_icon(set));
        PACK_ON.store(true, Ordering::Relaxed);
    }
    RELOAD.store(true, Ordering::Relaxed);
}

const PACK_MCMETA: &str = r#"{
  "pack": {
    "description": "Texture dell'HUD - Drooling Feral Addons",
    "min_format": [97, 0],
    "max_format": [97, 1]
  }
}
"#;

/// L'icona del pack: il cuore scelto, grande, su uno sfondo scuro.
fn pack_icon(set: &Set) -> Vec<u8> {
    const SIDE: usize = 64;
    let mut px = vec![0xFF2A_2A2Au32; SIDE * SIDE];
    if let Some(heart) = set.shown("heart/full") {
        let scale = (SIDE - 8) / heart.w.max(heart.h).max(1);
        let (ox, oy) = ((SIDE - heart.w * scale) / 2, (SIDE - heart.h * scale) / 2);
        for y in 0..heart.h * scale {
            for x in 0..heart.w * scale {
                let p = heart.get(x / scale, y / scale);
                if p >> 24 != 0 {
                    px[(oy + y) * SIDE + ox + x] = p | 0xFF00_0000;
                }
            }
        }
    }
    png::encode(SIDE, SIDE, &px)
}

/// I preset salvati (nessuno = posto libero).
pub fn presets(host: &dyn ClientHost) -> [Option<Set>; PRESETS] {
    std::array::from_fn(|slot| std::fs::read_to_string(preset_path(host, slot)).ok().map(|t| Set::parse(&t)))
}

pub fn save_preset(host: &dyn ClientHost, slot: usize, set: &Set) {
    let _ = write(preset_path(host, slot), set.to_text().as_bytes());
}

pub fn delete_preset(host: &dyn ClientHost, slot: usize) {
    let _ = std::fs::remove_file(preset_path(host, slot));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutti_gli_sprite_hanno_i_pixel() {
        for e in ENTRIES {
            let names: Vec<&str> = if e.kind == Kind::Pixels { vec![e.id] } else { e.members.to_vec() };
            for name in names {
                let image = default_image(name).unwrap_or_else(|| panic!("manca {name}"));
                assert_eq!(image.px.len(), image.w * image.h, "{name}");
            }
        }
        assert_eq!(default_image("hotbar").map(|i| (i.w, i.h)), Some((182, 22)));
    }

    #[test]
    fn il_file_torna_uguale() {
        let mut set = Set::default();
        let mut heart = default_image("heart/full").unwrap().clone();
        heart.px[10] = 0xFF12_3456;
        heart.px[11] = 0;
        set.set_image("heart/full", heart);
        set.set_tint("air", Tint { hue: -40.0, sat: 1.25, val: 0.8 });
        assert_eq!(Set::parse(&set.to_text()), set);
        assert_eq!(Set::parse("rotto\nimage x 1 1\n."), Set::default());
    }

    #[test]
    fn uguale_alla_partenza_vuol_dire_non_cambiato() {
        let mut set = Set::default();
        set.set_image("food_full", default_image("food_full").unwrap().clone());
        set.set_tint("experience", Tint::NONE);
        assert!(set.is_empty());
    }

    #[test]
    fn cuori_che_lampeggiano() {
        let mut set = Set::default();
        let mut heart = default_image("heart/full").unwrap().clone();
        heart.px[20] = 0xFF00_0000;
        set.set_image("heart/full", heart);
        set.set_tint("air", Tint { hue: 90.0, sat: 1.0, val: 1.0 });
        let names: Vec<String> = set.sprites().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["heart/full_blinking", "heart/full", "air", "air_bursting", "air_empty"]);
        // Il nero schiarito verso il bianco del 55%.
        let blinking = &set.sprites()[0].1;
        assert_eq!(blinking.px[20], 0xFF8C_8C8C);
    }

    #[test]
    fn tinta() {
        let t = Tint { hue: 120.0, sat: 1.0, val: 1.0 };
        assert_eq!(t.apply(0xFFFF_0000), 0xFF00_FF00);
        assert_eq!(t.apply(0x0000_0000), 0);
        assert_eq!(Tint::NONE.apply(0x80FF_0000), 0x80FF_0000);
    }
}
