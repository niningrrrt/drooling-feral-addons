//! Fullbright (F8), solo sul tuo client. Il gioco non lascia alle mod cambiare la luce, quindi la
//! luce piena la disegna la shader pack "DFH Fullbright" (la installa la mod, shaderpack.rs).
//!
//! Una shader pack costa circa 1 ms a fotogramma anche quando non fa niente: per questo non e'
//! scelta all'avvio. Il primo F8 la sceglie (mixin `return_to_pause`; il gioco ricarica per qualche
//! secondo) e resta fino alla chiusura del gioco, cosi' gli F8 dopo sono immediati.
//! Se hai scelto un'altra pack, la tua resta.
//!
//! Luce piena per blocchi, mob e block entity; la mano, gli oggetti per terra e le particelle le
//! illumina ancora il gioco, perche' le shader pack non li raggiungono (per ora).

use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::text::TextStyle;
use mod_api::*;

use crate::ui::tr;
use crate::{MOD_ID, enabled};

/// Spenta all'avvio: finche' non premi F8 non costa niente.
static ON: AtomicBool = AtomicBool::new(false);
/// F8 usato almeno una volta: la pack serve (lo legge il mixin).
static WANTED: AtomicBool = AtomicBool::new(false);
/// Lo slot di `frame.mods` che legge la pack: 0 = luce piena, 1 = luce normale.
const SLOT: usize = 7;
/// Il mixin ci dice se hai scelto un'altra pack (allora F8 non puo' fare luce).
static OTHER_PACK: AtomicBool = AtomicBool::new(false);

pub fn wanted() -> bool {
    WANTED.load(Ordering::Relaxed)
}

pub fn set_other_pack(other: bool) {
    OTHER_PACK.store(other, Ordering::Relaxed);
}

pub fn tick(host: &mut dyn ClientHost) {
    while host.consume_click(MOD_ID, "fullbright") {
        let now_on = !ON.fetch_xor(true, Ordering::Relaxed);
        let (key, fallback, color) =
            if now_on { ("fullbright.on", "Fullbright: on", "yellow") } else { ("fullbright.off", "Fullbright: off", "gray") };
        let message = tr(host, key, fallback);
        say(host, message, color);
        if now_on && OTHER_PACK.load(Ordering::Relaxed) {
            let text = tr(
                host,
                "fullbright.choose_pack",
                "Another shader pack is selected: choose none in Options > Shader Packs to use F8.",
            );
            say(host, text, "gold");
        }
    }
    if !enabled(host, "fullbright") {
        WANTED.store(false, Ordering::Relaxed);
    } else if ON.load(Ordering::Relaxed) {
        WANTED.store(true, Ordering::Relaxed);
    }
}

/// A ogni fotogramma, mentre una shader pack e' attiva.
pub fn shader_params(host: &dyn ClientHost, event: &mut ShaderParamsEvent<'_>) {
    let on = ON.load(Ordering::Relaxed) && enabled(host, "fullbright");
    event.params[SLOT][0] = if on { 0.0 } else { 1.0 };
}

fn say(host: &mut dyn ClientHost, text: String, color: &str) {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    let _ = host.chat_line(Text::literal(text).with_style(style));
}
