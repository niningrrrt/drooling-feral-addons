fn dfh_addons_return_to_pause(game: &mut Game<'_>) {
    // Mixin del CLIENT, all'inizio di `seat_own_stands` (a ogni tick del giocatore di questo PC).
    // Quando un editor della Drooling Feral Addons si chiude (INVIO o ESC) la mod lo chiede qui:
    // rimettiamo il menu di pausa esattamente come fa il tasto ESC mentre giochi.
    if !::mod_dfh_drooling_feral_addons::take_return_to_pause() {
        return;
    }
    game.pause_focus = None;
    game.set_screen(crate::game::Screen::Paused);
    game.pause_menu = true;
    game.capture(false);
}
