//! Luce per gli spawn (F7): un quadratino colorato sui blocchi attorno a te dove possono nascere
//! i mostri. Dalla 1.18 i mostri nascono solo con luce dei blocchi (torce, lava...) a 0:
//! - **rosso**: luce dei blocchi 0 e niente cielo: nascono sempre;
//! - **giallo**: luce dei blocchi 0 ma cielo aperto: nascono di notte (o col temporale).
//!
//! Il conto e' un po' pesante (qualche migliaio di blocchi), quindi lo rifacciamo solo due volte
//! al secondo, e a ogni fotogramma ridisegniamo i quadratini gia' pronti.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use mod_api::*;

use crate::{MOD_ID, enabled, ui};

/// Se la mappa e' accesa (F7 la cambia). Parte spenta.
static VISIBLE: AtomicBool = AtomicBool::new(false);
/// I quadratini da disegnare, rifatti ogni 10 tick.
static QUADS: Mutex<Vec<WorldQuad>> = Mutex::new(Vec::new());
static TICKS: AtomicU32 = AtomicU32::new(0);

/// Quanti blocchi attorno a te, in orizzontale.
const RADIUS: i32 = 12;
/// Da quanti blocchi sotto i piedi a quanti sopra.
const BELOW: i32 = 8;
const ABOVE: i32 = 4;
/// Colori 0xAARRGGBB, mezzi trasparenti.
const ALWAYS: u32 = 0x80FF_3030;
const AT_NIGHT: u32 = 0x80FF_D040;

pub fn tick(host: &mut dyn ClientHost) {
    while host.consume_click(MOD_ID, "light_overlay") {
        VISIBLE.fetch_xor(true, Ordering::Relaxed);
    }
    let on = VISIBLE.load(Ordering::Relaxed) && enabled(host, "light_overlay");
    if !on {
        if let Ok(mut quads) = QUADS.lock() {
            quads.clear();
        }
        return;
    }
    if TICKS.fetch_add(1, Ordering::Relaxed) % 10 != 0 {
        return;
    }
    let fresh = compute(host).unwrap_or_default();
    if let Ok(mut quads) = QUADS.lock() {
        *quads = fresh;
    }
}

pub fn draw(_host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
    // Dopo i blocchi trasparenti: i quadratini si vedono anche sotto l'acqua e il vetro.
    if !matches!(event.stage, RenderLevelStage::AfterTranslucentBlocks) {
        return;
    }
    let Ok(quads) = QUADS.lock() else { return };
    if !quads.is_empty() {
        let _ = event.draw.quads(&quads);
    }
}

/// Tutti i quadratini attorno al giocatore.
fn compute(host: &dyn ClientHost) -> Option<Vec<WorldQuad>> {
    let dimension = ui::player_dimension(host)?;
    let level = host.level(&dimension)?;
    let [px, py, pz] = ui::block_of(ui::player_position(host)?);
    let mut quads = Vec::new();
    for x in px - RADIUS..=px + RADIUS {
        for z in pz - RADIUS..=pz + RADIUS {
            // CONCETTO RUST - una colonna alla volta: chiediamo le collisioni una volta sola per
            // blocco (da BELOW-1 a ABOVE+1) e poi guardiamo le terne pavimento/piedi/testa.
            let low = py - BELOW - 1;
            let solid: Vec<Option<Ground>> = (low..=py + ABOVE + 1).map(|y| ground(host, level, [x, y, z])).collect();
            for (i, y) in (low + 1..=py + ABOVE).enumerate() {
                let (floor, feet, head) = (solid[i], solid[i + 1], solid[i + 2]);
                if floor != Some(Ground::Floor) || feet != Some(Ground::Empty) || head != Some(Ground::Empty) {
                    continue;
                }
                if let Some(color) = spawn_color(host, level, [x, y, z]) {
                    quads.push(square(x, y, z, color));
                }
            }
        }
    }
    Some(quads)
}

/// Che tipo di blocco e', per gli spawn.
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    /// Un pavimento su cui i mostri possono nascere: faccia di sopra piena.
    Floor,
    /// Aria (o erba, fiori...): ci si puo' stare dentro.
    Empty,
    /// Il resto: mezzi blocchi, liquidi, vetro, foglie...
    Other,
}

fn ground(host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> Option<Ground> {
    let id = level.block(host, pos)?.id(host);
    if id.contains("water") || id.contains("lava") {
        return Some(Ground::Other);
    }
    let boxes = host.block_collision(pos);
    if boxes.is_empty() {
        return Some(Ground::Empty);
    }
    // Su vetro, foglie, ghiaccio, barriere e bedrock i mostri non nascono.
    let no_spawn = ["glass", "leaves", "ice", "barrier", "bedrock"];
    if no_spawn.iter().any(|word| id.contains(word)) {
        return Some(Ground::Other);
    }
    // Faccia di sopra piena: un box che arriva in cima e copre tutto il quadrato.
    let full_top = boxes.iter().any(|b| b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0);
    Some(if full_top { Ground::Floor } else { Ground::Other })
}

/// Il colore del quadratino se li' possono nascere mostri, `None` se la luce lo impedisce.
fn spawn_color(host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> Option<u32> {
    if level.brightness(host, LightLayer::Block, pos)? > 0 {
        return None;
    }
    let sky = level.brightness(host, LightLayer::Sky, pos)?;
    Some(if sky == 0 { ALWAYS } else { AT_NIGHT })
}

/// Un quadratino appena sopra il pavimento, rientrato di un po' dai bordi del blocco.
fn square(x: i32, y: i32, z: i32, color: u32) -> WorldQuad {
    let (x, y, z) = (f64::from(x), f64::from(y) + 0.02, f64::from(z));
    let (a, b) = (0.15, 0.85);
    WorldQuad::new([[x + a, y, z + a], [x + a, y, z + b], [x + b, y, z + b], [x + b, y, z + a]], color, WorldDepth::Tested)
}
