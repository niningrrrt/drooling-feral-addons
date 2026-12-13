//! Dove stanno e quanto sono grandi i riquadri dell'HUD, come li ha sistemati il giocatore
//! nell'editor (tasto DFH nel menu di pausa).
//!
//! Il file e' `config/dfh_drooling_feral_addons/hud_layout.txt` nella cartella del gioco, una riga
//! per riquadro: `info 0.1250 0.0800 1.50` = centro al 12,5% della larghezza e all'8% dell'altezza
//! dello schermo, grande una volta e mezza. Le frazioni (e non i pixel) fanno restare i riquadri
//! "allo stesso posto" anche se cambi la grandezza della finestra.
//! La Drooling Feral legge lo stesso file per il suo BlockViewer (riga `blockviewer`).

use std::path::PathBuf;
use std::sync::Mutex;

use mod_api::*;

use crate::MOD_ID;

/// I riquadri che si possono spostare, nell'ordine in cui l'editor li disegna.
pub const INFO: &str = "info";
pub const DEATH: &str = "death";
pub const DURABILITY: &str = "durability";
pub const BLOCKVIEWER: &str = "blockviewer";
pub const LOOKAT: &str = "lookat";
pub const ELEMENTS: [&str; 5] = [INFO, DEATH, DURABILITY, BLOCKVIEWER, LOOKAT];

/// Quanto si possono rimpicciolire e ingrandire.
pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 3.0;

/// Il posto scelto per un riquadro: il suo centro (in frazioni dello schermo) e la grandezza.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub cx: f32,
    pub cy: f32,
    pub scale: f32,
}

/// Tutta la disposizione: lo sfondo dei riquadri (casella "Sfondo") e i posti scelti.
/// Un riquadro che non c'e' nella lista sta al suo posto di sempre.
#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub background: bool,
    pub places: Vec<(String, Place)>,
    /// I riquadri tolti con la X (riga `hidden <nome>`).
    pub hidden: Vec<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { background: true, places: Vec::new(), hidden: Vec::new() }
    }
}

impl Layout {
    pub fn get(&self, id: &str) -> Option<Place> {
        self.places.iter().find(|(key, _)| key == id).map(|(_, place)| *place)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|key| key == id)
    }

    pub fn set(&mut self, id: &str, place: Place) {
        // CONCETTO RUST - `iter_mut().find(...)`: un riferimento MODIFICABILE all'elemento trovato,
        // cosi' lo cambiamo dentro la lista senza toglierlo e rimetterlo.
        match self.places.iter_mut().find(|(key, _)| key == id) {
            Some((_, old)) => *old = place,
            None => self.places.push((id.to_string(), place)),
        }
    }

    /// Legge il testo del file; le righe che non capisce le salta.
    pub fn parse(text: &str) -> Layout {
        let mut layout = Layout::default();
        for line in text.lines().map(str::trim) {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["background", value] => layout.background = *value != "false",
                ["hidden", id] if ELEMENTS.contains(id) => layout.hidden.push(id.to_string()),
                [id, cx, cy, scale] if ELEMENTS.contains(id) => {
                    if let (Ok(cx), Ok(cy), Ok(scale)) = (cx.parse::<f32>(), cy.parse::<f32>(), scale.parse::<f32>()) {
                        if cx.is_finite() && cy.is_finite() && scale.is_finite() {
                            let place = Place {
                                cx: cx.clamp(0.0, 1.0),
                                cy: cy.clamp(0.0, 1.0),
                                scale: scale.clamp(MIN_SCALE, MAX_SCALE),
                            };
                            layout.set(id, place);
                        }
                    }
                }
                _ => {}
            }
        }
        layout
    }

    /// Il testo da scrivere nel file.
    pub fn to_text(&self) -> String {
        let mut text = String::from("# Drooling Feral Addons - posizione dei riquadri dell'HUD\n");
        text.push_str(&format!("background {}\n", self.background));
        for id in &self.hidden {
            text.push_str(&format!("hidden {id}\n"));
        }
        for (id, p) in &self.places {
            text.push_str(&format!("{id} {:.4} {:.4} {:.2}\n", p.cx, p.cy, p.scale));
        }
        text
    }
}

/// La disposizione in uso: `None` finche' non abbiamo letto il file.
static CURRENT: Mutex<Option<Layout>> = Mutex::new(None);

fn path(host: &dyn ClientHost) -> PathBuf {
    host.instance_dir().join("config").join(MOD_ID).join("hud_layout.txt")
}

/// La disposizione in uso (la prima volta la legge dal file).
pub fn current(host: &dyn ClientHost) -> Layout {
    let Ok(mut current) = CURRENT.lock() else { return Layout::default() };
    current
        .get_or_insert_with(|| {
            std::fs::read_to_string(path(host)).map(|text| Layout::parse(&text)).unwrap_or_default()
        })
        .clone()
}

/// Usa `layout` da subito e lo scrive nel file (resta per le prossime partite).
pub fn save(host: &dyn ClientHost, layout: &Layout) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(layout.clone());
    }
    let file = path(host);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, layout.to_text());
}

/// Dove disegnare (angolo in alto a sinistra) un riquadro grande `size` (alla grandezza 1) con il
/// posto `place` su uno schermo `screen`. Il riquadro resta sempre tutto dentro lo schermo.
pub fn top_left(place: Place, size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
    let w = size[0] * place.scale;
    let h = size[1] * place.scale;
    let x = (place.cx * screen[0] - w / 2.0).clamp(0.0, (screen[0] - w).max(0.0));
    let y = (place.cy * screen[1] - h / 2.0).clamp(0.0, (screen[1] - h).max(0.0));
    [x.round(), y.round()]
}

/// Il posto (in frazioni) di un riquadro disegnato in `rect` = `[x, y, w, h]` (gia' scalato).
pub fn place_of(rect: [f32; 4], scale: f32, screen: [f32; 2]) -> Place {
    Place {
        cx: ((rect[0] + rect[2] / 2.0) / screen[0].max(1.0)).clamp(0.0, 1.0),
        cy: ((rect[1] + rect[3] / 2.0) / screen[1].max(1.0)).clamp(0.0, 1.0),
        scale: scale.clamp(MIN_SCALE, MAX_SCALE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn il_file_torna_uguale() {
        let mut layout = Layout { background: false, ..Layout::default() };
        layout.hidden.push(DEATH.to_string());
        layout.set(INFO, Place { cx: 0.25, cy: 0.5, scale: 1.5 });
        layout.set(BLOCKVIEWER, Place { cx: 0.5, cy: 0.1, scale: 0.75 });
        assert_eq!(Layout::parse(&layout.to_text()), layout);
    }

    #[test]
    fn righe_sbagliate_saltate() {
        let layout = Layout::parse("boh\ninfo 0.5 0.5\nmondo 0.1 0.1 1\ninfo 2 -1 9\n");
        // La riga buona ha i valori riportati nei limiti.
        assert_eq!(layout.get(INFO), Some(Place { cx: 1.0, cy: 0.0, scale: MAX_SCALE }));
        assert!(layout.background);
        assert_eq!(layout.places.len(), 1);
    }

    #[test]
    fn dentro_lo_schermo() {
        let place = Place { cx: 1.0, cy: 1.0, scale: 2.0 };
        // 50x20 grande il doppio = 100x40: tutto dentro uno schermo 400x200.
        assert_eq!(top_left(place, [50.0, 20.0], [400.0, 200.0]), [300.0, 160.0]);
        let back = place_of([300.0, 160.0, 100.0, 40.0], 2.0, [400.0, 200.0]);
        assert_eq!(back, Place { cx: 0.875, cy: 0.9, scale: 2.0 });
    }
}
