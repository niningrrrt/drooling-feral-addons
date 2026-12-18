fn dfh_addons_reacharound(game: &mut Game<'_>) -> ::core::ops::ControlFlow<()> {
    // Piazzamento avvolgente (Reacharound), all'inizio di `remote_use_hands`: il clic destro del
    // giocatore quando il mirino NON punta un blocco (il gioco usa solo l'oggetto in mano).
    // Se la mod ha trovato un posto per il blocco in mano, facciamo invece il clic "su un blocco"
    // (`remote_use_block`, `MultiPlayerGameMode.useItemOn`): per la durata del clic `pick()` risponde
    // con il nostro posto (`forced_hit`, lo stesso trucco che il server usa per gli ospiti). Tutto il
    // resto (suono, oggetto consumato, pacchetto UseItemOn al server) e' il piazzamento normale.
    if game.forced_hit.is_some() || game.pick().is_some() {
        return ::core::ops::ControlFlow::Continue(());
    }
    let (hand, (pos, face, point)) = match ::mod_dfh_drooling_feral_addons::reacharound_hit(false) {
        Some(hit) => (Hand::Main, hit),
        None => match ::mod_dfh_drooling_feral_addons::reacharound_hit(true) {
            Some(hit) => (Hand::Off, hit),
            None => return ::core::ops::ControlFlow::Continue(()),
        },
    };
    game.forced_hit = Some(crate::game::Hit { pos, face, point, inside: false });
    let done = game.remote_use_block(hand);
    game.forced_hit = None;
    if done {
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
