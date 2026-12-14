//! Correzioni grafiche, fatte una volta sola quando arriva la versione 0.7.0:
//! - la "generazione di fotogrammi" (FSR 3.1) viene spenta: su un PC veloce fa SCENDERE molto
//!   gli FPS (misurati da circa 1100 a 190);
//! - l'"illuminazione morbida" viene accesa: se e' spenta la luce sembra fatta a cubi.
//!
//! Dopo puoi cambiarle di nuovo dalle opzioni: un file in `config/` ricorda che e' gia' fatta.
//!
//! In piu' toglie la vecchia shader pack "DFH Fullbright" (tasto F8), che non c'e' piu'.

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

use crate::MOD_ID;

/// Il nome della cartella della vecchia shader pack.
pub const OLD_PACK: &str = "native-dfh_drooling_feral_addons";
/// I file che la mod ci aveva scritto: cancelliamo solo questi.
const OLD_FILES: [&str; 4] = ["horizon-shaders.toml", "common.wgsl", "material.wgsl", "entity.wgsl"];

static CHECKED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);

/// Al primo tick di ogni avvio.
pub fn check(host: &dyn ClientHost) {
    if CHECKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let home = host.instance_dir();
    let pack = home.join("shaderpacks").join(OLD_PACK);
    for name in OLD_FILES {
        // `let _ =` : se il file non c'e' va bene lo stesso, ignoriamo il risultato.
        let _ = std::fs::remove_file(pack.join(name));
    }
    // `remove_dir` cancella solo una cartella vuota: se ci hai messo altro, resta.
    let _ = std::fs::remove_dir(&pack);

    let marker = home.join("config").join(MOD_ID).join("graphics_fix_0.7.txt");
    if marker.exists() {
        return;
    }
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Se non riusciamo a scrivere il segno non correggiamo: se no lo rifaremmo a ogni avvio.
    if std::fs::write(&marker, "Generazione di fotogrammi spenta e illuminazione morbida accesa.\n").is_ok() {
        PENDING.store(true, Ordering::Relaxed);
    }
}

/// Per il mixin: vero una volta sola.
pub fn take() -> bool {
    PENDING.swap(false, Ordering::Relaxed)
}
