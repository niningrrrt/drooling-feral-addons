fn dfh_addons_return_to_pause(game: &mut Game<'_>) {
    // F8: la shader pack si sceglie solo se F8 serve (il gioco segue la scelta da solo).
    let ours = ::mod_dfh_drooling_feral_addons::SHADER_PACK;
    let pick = &game.settings.horizon.shader_pack;
    // Il menu del gioco salva la nostra come "horizon:<id della pack>", il mixin come nome della cartella.
    let mine = pick == ours || pick == "horizon:dfh_fullbright";
    let other = !pick.is_empty() && !mine;
    let wanted = ::mod_dfh_drooling_feral_addons::fullbright_wanted();
    ::mod_dfh_drooling_feral_addons::set_other_shader_pack(other);
    if !other && mine != wanted {
        game.settings.horizon.shader_pack = if wanted { ours.to_string() } else { ::std::string::String::new() };
        game.settings.save(&crate::game::Game::options_path());
    }
    // 0) La vita della creatura nel mirino, per il riquadro della mod (l'API non la da' al client).
    let health = match game.crosshair_target() {
        Some(::mod_api::CrosshairTarget::Entity { entity, .. }) => game
            .mobs
            .iter()
            .find(|mob| mob.id == entity.id())
            .map(|mob| (mob.health, ::horizon_client::mobs::finalize::max_health(mob))),
        _ => None,
    };
    ::mod_dfh_drooling_feral_addons::set_target_health(health);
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
