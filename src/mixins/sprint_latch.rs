fn sprint_latch(value: horizon_client::sprint::Keys) -> horizon_client::sprint::Keys {
    // Mixin del CLIENT, sul valore di `mod_movement_keys` (i tasti di movimento dopo le mod).
    // DIFETTO di Horizon: se una mod ascolta `movement_input` (noi, per il telefono HogDrop), il gioco
    // scrive `sprint_suppressed = !tasto_corsa_premuto`: lasciando il tasto si smette di correre
    // (sprint "tieni premuto" per forza). Vanilla invece continua a correre finche' tieni W.
    // Qui lo rimettiamo come vanilla, tranne quando il telefono e' in mano (li' la mod vuole fermarti).
    let mut value = value;
    if !::mod_dfh_drooling_feral_addons::phone_in_hand() {
        value.sprint_suppressed = false;
    }
    value
}
