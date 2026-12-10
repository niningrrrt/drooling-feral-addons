//! Fullbright (F8), solo sul tuo client. Il gioco non lascia alle mod cambiare la luce, quindi la
//! luce piena la disegna una shader pack, "DFH Fullbright" (cartella `shaderpack/` del progetto),
//! da scegliere in Opzioni > Shader Packs. Qui c'e' solo l'interruttore: a ogni fotogramma
//! diciamo alla pack se accendersi, nel valore `frame.mods[7].x` (0 accesa, 1 spenta).
//!
//! Luce piena per blocchi, mob e block entity; la mano, gli oggetti per terra e le particelle le
//! illumina ancora il gioco, perche' le shader pack non li raggiungono (per ora).

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::text::TextStyle;
use mod_api::*;

use crate::ui::tr;
use crate::{MOD_ID, enabled};

/// Accesa all'avvio: chi sceglie la pack vuole la luce piena.
static ON: AtomicBool = AtomicBool::new(true);

/// Lo slot di `frame.mods` che legge la pack (l'ultimo, per non pestare i piedi ad altre mod).
const SLOT: usize = 7;

pub fn tick(host: &mut dyn ClientHost) {
    while host.consume_click(MOD_ID, "fullbright") {
        let now_on = !ON.fetch_xor(true, Ordering::Relaxed);
        let (key, fallback, color) =
            if now_on { ("fullbright.on", "Fullbright: on", "yellow") } else { ("fullbright.off", "Fullbright: off", "gray") };
        let mut style = TextStyle::default();
        style.color = Some(color.into());
        let text = tr(host, key, fallback);
        let _ = host.chat_line(Text::literal(text).with_style(style));
    }
}

/// A ogni fotogramma, mentre una shader pack e' attiva: 0 = luce piena, 1 = luce normale.
pub fn shader_params(host: &dyn ClientHost, event: &mut ShaderParamsEvent<'_>) {
    let on = ON.load(Ordering::Relaxed) && enabled(host, "fullbright");
    event.params[SLOT][0] = if on { 0.0 } else { 1.0 };
}
