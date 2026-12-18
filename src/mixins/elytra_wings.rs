fn dfh_addons_elytra_wings(game: &Game<'_>, m: &Mob, partial: f32) -> ::core::ops::ControlFlow<()> {
    // Elytra personalizzate, all'inizio di `player_elytra_geometry` (le ali vanilla di un giocatore).
    // Passiamo alla mod chi e' (id e UUID, che il gioco tiene in `persist.uuids`) e gli angoli delle
    // ali di questo fotogramma. Se ha un disegno, la mod risponde "si'" e le ali vanilla non si
    // disegnano: le disegna il layer della mod, con gli stessi angoli.
    let uuid = game.persist.uuids.get(&m.id).copied().map(|u: [i32; 4]| {
        (u[0] as u32 as u128) << 96 | (u[1] as u32 as u128) << 64 | (u[2] as u32 as u128) << 32 | u[3] as u32 as u128
    });
    let angles = m.extra.elytra.angles(partial);
    if ::mod_dfh_drooling_feral_addons::elytra_wings_frame(m.id, uuid, angles, m.extra.crouching, [m.velocity.x, m.velocity.y, m.velocity.z]) {
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
