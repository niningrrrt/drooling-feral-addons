//! Fullbright (F8), solo sul tuo client. Il gioco non lascia alle mod cambiare la luce, quindi la
//! luce piena la disegna una shader pack, "DFH Fullbright" (la installa la mod stessa, shaderpack.rs),
//! da scegliere in Opzioni > Shader Packs. Qui c'e' solo l'interruttore: a ogni fotogramma
//! diciamo alla pack se accendersi, nel valore `frame.mods[7].x` (0 accesa, 1 spenta).
//!
//! Luce piena per blocchi, mob e block entity; la mano, gli oggetti per terra e le particelle le
//! illumina ancora il gioco, perche' le shader pack non li raggiungono (per ora).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use mod_api::text::TextStyle;
use mod_api::*;

use crate::ui::tr;
use crate::{MOD_ID, enabled};

/// Accesa all'avvio: chi sceglie la pack vuole la luce piena.
static ON: AtomicBool = AtomicBool::new(true);

/// Lo slot di `frame.mods` che legge la pack (l'ultimo, per non pestare i piedi ad altre mod).
const SLOT: usize = 7;

/// Fotogrammi disegnati con una shader pack attiva (li conta `shader_params`) e quanti erano al tick
/// prima: se tra due tick non ne e' arrivato nessuno, nessuna pack e' scelta e F8 non puo' far luce.
static FRAMES: AtomicU32 = AtomicU32::new(0);
static FRAMES_LAST_TICK: AtomicU32 = AtomicU32::new(0);

pub fn tick(host: &mut dyn ClientHost) {
    let frames = FRAMES.load(Ordering::Relaxed);
    let pack_active = frames != FRAMES_LAST_TICK.swap(frames, Ordering::Relaxed);
    while host.consume_click(MOD_ID, "fullbright") {
        let now_on = !ON.fetch_xor(true, Ordering::Relaxed);
        let (key, fallback, color) =
            if now_on { ("fullbright.on", "Fullbright: on", "yellow") } else { ("fullbright.off", "Fullbright: off", "gray") };
        let mut style = TextStyle::default();
        style.color = Some(color.into());
        let text = tr(host, key, fallback);
        let _ = host.chat_line(Text::literal(text).with_style(style));
        // La pack la installa la mod (shaderpack.rs), ma sceglierla tocca al giocatore: glielo diciamo.
        if now_on && !pack_active {
            let mut hint = TextStyle::default();
            hint.color = Some("gold".into());
            let text = tr(
                host,
                "fullbright.choose_pack",
                "To light things up, pick the \"DFH Fullbright\" shader pack in Options > Shader Packs.",
            );
            let _ = host.chat_line(Text::literal(text).with_style(hint));
        }
    }
}

/// A ogni fotogramma, mentre una shader pack e' attiva: 0 = luce piena, 1 = luce normale.
pub fn shader_params(host: &dyn ClientHost, event: &mut ShaderParamsEvent<'_>) {
    FRAMES.fetch_add(1, Ordering::Relaxed);
    let on = ON.load(Ordering::Relaxed) && enabled(host, "fullbright");
    event.params[SLOT][0] = if on { 0.0 } else { 1.0 };
}
