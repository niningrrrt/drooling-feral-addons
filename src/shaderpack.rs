//! La shader pack "DFH Fullbright" (tasto F8) viaggia DENTRO la mod: all'avvio la scriviamo in
//! `shaderpacks/native-dfh_drooling_feral_addons/` della cartella del gioco, cosi' chi installa la mod
//! dal launcher non deve copiare niente a mano. La scriviamo solo se manca o se e' diversa (una
//! versione nuova della mod puo' portare una pack nuova).
//!
//! Il pacchetto di una mod nativa accetta in `src/` solo file `.rs` e `.toml`, quindi i file della pack
//! stanno qui come testo. L'originale resta in `shaderpack/` (per controllarlo con naga): il test in
//! fondo verifica che le due copie siano identiche.

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::*;

/// Il nome della cartella: "native-<id della mod>" lega la pack alla mod (mod spenta = pack spenta).
pub const PACK: &str = "native-dfh_drooling_feral_addons";

/// I file della pack: (nome, contenuto).
const FILES: &[(&str, &str)] = &[
    ("horizon-shaders.toml", r#"# DFH Fullbright - la "luce piena" della Drooling Feral Addons (tasto F8).
# Il nome della cartella, native-dfh_drooling_feral_addons, la lega alla mod: se spegni la mod
# in Opzioni > Mod, il gioco spegne anche questa pack.
schema = 1
id = "dfh_fullbright"
name = "DFH Fullbright"
version = "1.0.0"
api = "0.2"
description = "Luce piena con F8 (Drooling Feral Addons). Senza la mod: sempre accesa."
authors = ["DFH Productions"]
license = "MIT"
shared = ["common.wgsl"]

[material]
file = "material.wgsl"

[entity]
file = "entity.wgsl"
"#),
    ("common.wgsl", r#"// La mod scrive in frame.mods[7].x: 0 = luce piena, 1 = luce normale (0 anche senza la mod).
fn fullbright_on() -> bool {
    return frame.mods[7].x < 0.5;
}

// La luce da usare: quella piena del gioco (blocchi e cielo a 15) oppure quella vera.
fn dfh_light(lightmap: vec3<f32>) -> vec3<f32> {
    return select(lightmap, frame.full_lightmap, fullbright_on());
}
"#),
    ("material.wgsl", r#"// I blocchi: come il gioco (albedo * tinta con ombra * luce), con la luce piena se accesa.
fn material(input: MaterialInput) -> Surface {
    return Surface(input.albedo * input.shaded_tint * vec4<f32>(dfh_light(input.lightmap), 1.0));
}
"#),
    ("entity.wgsl", r#"// Creature e block entity: come il gioco (vedi docs/api/shaders-reference-0.2.md, entity),
// con la luce piena se accesa.
fn entity(input: EntityInput) -> Surface {
    let gamma = vec3<f32>(1.0 / 2.2);
    let base = input.albedo.rgb * input.tint.rgb * input.shade;
    let flashed = pow(mix(pow(base, gamma), pow(input.overlay.rgb, gamma), input.overlay.a), vec3<f32>(2.2));
    let lit = pow(min(pow(input.lightmap, gamma) + pow(input.colored_light, gamma), vec3<f32>(1.0)), vec3<f32>(2.2));
    let light = select(lit, frame.full_lightmap, fullbright_on());
    return Surface(vec4<f32>(flashed * light, input.albedo.a * input.tint.a));
}
"#),
];

/// Gia' controllata in questo avvio: lo facciamo una volta sola, non a ogni tick.
static DONE: AtomicBool = AtomicBool::new(false);

/// Al primo tick: scrive i file della pack che mancano o sono cambiati. Gli errori (disco pieno,
/// cartella in sola lettura) finiscono nell'uscita di errore e basta: la mod funziona lo stesso, senza F8.
pub fn install(host: &dyn ClientHost) {
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let dir = host.instance_dir().join("shaderpacks").join(PACK);
    let mut written = 0;
    for (name, text) in FILES {
        let file = dir.join(name);
        // `Result` + `match`: leggiamo il file che c'e'; se e' identico non lo tocchiamo.
        match std::fs::read_to_string(&file) {
            Ok(old) if old == *text => continue,
            _ => {}
        }
        let saved = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, text));
        match saved {
            Ok(()) => written += 1,
            Err(e) => eprintln!("{PACK}: non riesco a scrivere {}: {e}", file.display()),
        }
    }
    if written > 0 {
        eprintln!("{PACK}: shader pack DFH Fullbright installata/aggiornata ({written} file)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La copia qui dentro deve restare uguale all'originale in `shaderpack/`.
    #[test]
    fn same_as_the_shaderpack_folder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaderpack").join(PACK);
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .expect("cartella shaderpack")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        on_disk.sort();
        let mut here: Vec<String> = FILES.iter().map(|(n, _)| n.to_string()).collect();
        here.sort();
        assert_eq!(on_disk, here, "file diversi tra shaderpack/ e src/shaderpack.rs");
        for (name, text) in FILES {
            let disk = std::fs::read_to_string(dir.join(name)).unwrap().replace("\r\n", "\n");
            assert_eq!(&disk, text, "{name} e' diverso da shaderpack/{name}");
        }
    }
}
