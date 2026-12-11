fn dfh_addons_return_to_pause(game: &mut Game<'_>) {
    // Mixin del CLIENT, all'inizio di `seat_own_stands` (a ogni tick del giocatore di questo PC).
    //
    // 1) L'editor delle texture ha scritto (o tolto) il resource pack "DFH Textures": lo mettiamo in
    //    cima alla lista dei pack (sopra quello della Drooling Feral, che ricolora gli stessi sprite),
    //    salviamo options.txt e ricarichiamo le risorse, proprio come fa F3+T.
    if ::mod_dfh_drooling_feral_addons::take_reload_textures() {
        let ours = ::mod_dfh_drooling_feral_addons::TEXTURE_PACK_ID;
        game.settings.resource_packs.retain(|id| id != ours);
        if ::mod_dfh_drooling_feral_addons::texture_pack_on() {
            // I pack obbligatori che non sono in lista il gioco li aggiunge IN CIMA: li scriviamo
            // noi, sotto il nostro, cosi' il nostro resta sopra.
            for pack in game.discover_mod_packs(::mod_api::PackType::ClientResources) {
                let required = pack.selection.as_ref().is_some_and(|info| info.required);
                if required && !game.settings.resource_packs.iter().any(|id| *id == pack.id) {
                    game.settings.resource_packs.push(pack.id.clone());
                }
            }
            game.settings.resource_packs.push(ours.to_string());
        }
        game.settings.save(&crate::game::Game::options_path());
        game.reload_packs();
    }
    // 2) Quando un editor della Drooling Feral Addons si chiude (INVIO o ESC) la mod lo chiede qui:
    //    rimettiamo il menu di pausa esattamente come fa il tasto ESC mentre giochi.
    if !::mod_dfh_drooling_feral_addons::take_return_to_pause() {
        return;
    }
    game.pause_focus = None;
    game.set_screen(crate::game::Screen::Paused);
    game.pause_menu = true;
    game.capture(false);
}
