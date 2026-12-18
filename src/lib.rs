//! Drooling Feral Addons - DFH Productions.
//!
//! Le aggiunte alla Drooling Feral Mod, tutte **solo client** (il server non deve averle):
//! - **Punto di morte**: freccia e distanza verso la tua ultima morte (la cassa della Drooling
//!   Feral). Sparisce quando apri e svuoti la cassa, o quando la rompi.
//! - **HUD info**: coordinate, direzione, dimensione, giorno e ora.
//! - **Durabilita'**: armatura e oggetti in mano, con un avviso quando stanno per rompersi.
//! - **BlockViewer esteso**: sotto il riquadro della Drooling Feral, crescita delle piante e
//!   attrezzo giusto per il blocco; per le creature, nome e vita (cuori).
//! - **Tooltip**: durabilita' e valori del cibo, e l'anteprima a griglia delle shulker box.
//! - **Luce per gli spawn** (tasto F7): segna i blocchi dove possono nascere i mostri.
//! - **Waypoint** (tasto N, comandi `/wp`): punti tuoi con nome, etichetta e raggio colorato.
//! - **Correzioni grafiche** (una volta): niente generazione di fotogrammi, illuminazione morbida.
//! - **Editor dell'HUD** (tasto col logo DFH nel menu di pausa): sposta, ingrandisci, togli (X) e rimetti (Reset UI) i riquadri.
//! - **Mirino** (tasto col mirino nel menu di pausa): disegna il tuo, pixel per pixel.
//! - **Hotbar Editor** (tasto col cuore nel menu di pausa): ridisegna cuori, fame, armatura e hotbar,
//!   cambia il colore di bolle e barra dell'esperienza; 3 preset. Diventa un resource pack vero.
//! - **Ordinamento** (come Quark): tasti per ordinare cassa e inventario, depositare tutto,
//!   deposito intelligente, rifornire e prendere tutto, con le pile che volano al loro posto.
//! - **Mouse Tweaks**: trascinare col mouse per spostare, dividere e raccogliere; la rotellina
//!   sposta un oggetto alla volta.
//! - **HogDrop** (tasto H): un telefono per mandare fino a 2 pile di oggetti, o fino a 30 livelli,
//!   a un altro giocatore collegato (che accetta o rifiuta). Questa parte serve ANCHE sul server.
//! - **Elytra personalizzate** (tasto con le elytra nel menu di pausa): ridisegni o ricolori le ali,
//!   effetti animati, luce propria, 3 preset; il server le distribuisce e le vedono tutti.
//! - **Piazzamento avvolgente** (Reacharound, come Quark): blocchi davanti o sotto senza vederne la faccia.
//! - **Hotbar**: contatore degli oggetti come quello in mano e rimpiazzo automatico di pile e attrezzi.
//!
//! Ogni meccanica sta nel suo file; qui c'e' solo il "centralino" che gira i `Hooks` ai file.

mod appleskin;
mod chestsearch;
mod crosshair;
mod deathpoint;
mod durability;
mod elytra;
mod elytra_editor;
mod elytra_render;
mod elytra_server;
mod fastheap;
mod graphicsfix;
mod hogdrop;
mod hogdrop_client;
mod hogdrop_gui;
mod hogdrop_phone;
mod hogdrop_server;
mod hotbar;
mod hudeditor;
mod infohud;
mod invanim;
mod invbuttons;
mod invmenu;
mod layout;
mod lightmap;
mod lookat;
mod menu;
mod mousetweaks;
mod png;
mod pngread;
mod reacharound;
mod sorting;
mod sprite_defaults;
mod texedit;
mod texscreen;
mod textures;
mod tooltips;
mod ui;
mod waypoints;

use mod_api::*;

/// L'id della mod, lo stesso di `horizon-mod.toml`: serve per leggere i nostri tasti.
pub(crate) const MOD_ID: &str = "dfh_drooling_feral_addons";

/// Per il mixin `return_to_pause` (vedi `horizon-mod.toml`): il launcher lo inserisce DENTRO una
/// funzione del gioco che gira a ogni tick, e lo chiama come
/// `mod_dfh_drooling_feral_addons::take_return_to_pause()`. Vero = "rimetti il menu di pausa".
pub fn take_return_to_pause() -> bool {
    menu::take_return_to_pause()
}

/// Per lo stesso mixin: vero = "ricarica le risorse" (come F3+T), dopo che l'editor delle texture ha
/// scritto il resource pack `DFH Textures`. Risponde si' una volta sola.
pub fn take_reload_textures() -> bool {
    textures::take_reload()
}

/// Per il mixin: il nostro pack c'e' (va in cima alla lista dei pack) o no (va tolto dalla lista).
pub fn texture_pack_on() -> bool {
    textures::pack_on()
}

/// Per il mixin: l'id del pack nella lista dei pack del gioco (`options.txt`).
pub const TEXTURE_PACK_ID: &str = textures::PACK_ID;

/// Per il mixin: la vita (attuale, massima) della creatura nel mirino, `None` se non ce n'e' una.
pub fn set_target_health(health: Option<(f32, f32)>) {
    lookat::set_health(health);
}

/// Per il mixin: vero una volta sola = "correggi la grafica" (vedi graphicsfix.rs).
pub fn take_graphics_fix() -> bool {
    graphicsfix::take()
}

/// Per il mixin `sprint_latch`: vero se il telefono HogDrop e' in mano (allora W/S scorrono la lista
/// e non si corre). Fuori dal telefono lo sprint deve restare quello normale.
pub fn phone_in_hand() -> bool {
    hogdrop_client::in_hand()
}

/// Per il mixin `reacharound`: dove piazzare il blocco della mano (`off` = la secondaria) quando
/// il mirino punta il vuoto: (posto, faccia "cliccata", punto cliccato). `None` = niente da fare.
pub fn reacharound_hit(off: bool) -> Option<([i32; 3], [i32; 3], [f64; 3])> {
    reacharound::hit_for(off)
}

/// Per il mixin `elytra_wings`: il gioco sta per disegnare le elytra vanilla del giocatore `id`
/// (UUID se il gioco lo conosce, angoli delle ali, accovacciato). Vero = "saltale, le disegna la mod".
pub fn elytra_wings_frame(id: u32, uuid: Option<u128>, angles: [f32; 3], crouching: bool, velocity: [f64; 3]) -> bool {
    elytra_render::wings_frame(id, uuid, angles, crouching, velocity)
}

/// Per il mixin: il nome della vecchia shader pack di F8, da togliere dalle impostazioni.
pub const OLD_SHADER_PACK: &str = graphicsfix::OLD_PACK;

#[derive(Default)]
struct Addons;

/// Le impostazioni (Opzioni > Mod > Drooling Feral Addons): una per meccanica, tutte accese.
const SETTINGS: [&str; 18] = [
    "death_waypoint",
    "waypoints",
    "info_hud",
    "durability",
    "block_info",
    "tooltips",
    "shulker_preview",
    "light_overlay",
    "inventory_sorting",
    "mouse_tweaks",
    "chest_search",
    "wheel_tweak",
    "hogdrop",
    "appleskin",
    "hotbar_counter",
    "auto_refill",
    "reacharound",
    "custom_elytra",
];

/// Vero se il giocatore ha lasciato accesa la meccanica `key` (accesa se non la trova).
pub(crate) fn enabled(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(true)
}

#[mod_api::horizon_mod]
impl Hooks for Addons {
    /// All'avvio: i tre tasti (si cambiano in Opzioni > Controlli) e le impostazioni.
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        r.register_key_mapping(
            KeyRegistration::new("light_overlay", "key.keyboard.f7")
                .label("key.dfh_drooling_feral_addons.light_overlay")
                .context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new("add_waypoint", "key.keyboard.n")
                .label("key.dfh_drooling_feral_addons.add_waypoint")
                .context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new("hogdrop", "key.keyboard.h")
                .label("key.dfh_drooling_feral_addons.hogdrop")
                .context(KeyConflictContext::InGame),
        );
        hogdrop::register(r);
        appleskin::register(r);
        elytra::register(r);
        // La griglia delle shulker box sta dentro il loro tooltip: un pezzo su tutte le shulker box.
        r.attach_item_part_tag(
            "minecraft:shulker_boxes",
            "dfh_drooling_feral_addons:shulker_preview",
            std::sync::Arc::new(tooltips::ShulkerPreview),
        );
        for key in SETTINGS {
            let label = format!("{MOD_ID}.setting.{key}");
            let _ = r.register_setting(SettingSpec::toggle(key, label, true));
        }
    }

    /// 20 volte al secondo: i tasti premuti, il punto di morte e la mappa della luce.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        // Una volta per avvio: correzioni grafiche e pulizia della vecchia shader pack.
        graphicsfix::check(host);
        fastheap::check(&host.instance_dir());
        lightmap::tick(host);
        deathpoint::tick(host);
        waypoints::tick(host);
        hotbar::tick(host);
    }

    /// L'HUD (non con F1): i riquadri negli angoli e quello sotto il BlockViewer.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let draw = &mut *event.draw;
        hogdrop_gui::render_hud(host, draw);
        // Prima le etichette dei waypoint, cosi' i riquadri negli angoli restano sopra.
        waypoints::draw_labels(host, draw);
        hotbar::draw(host, draw);
        reacharound::draw(host, draw);
        // Con un editor aperto i riquadri li disegna lui (o, per il mirino, non servono).
        if menu::open_editor(host).is_some() {
            return;
        }
        let layout = layout::current(host);
        infohud::draw(host, draw, event.corners, &layout);
        deathpoint::draw(host, draw, event.corners, &layout);
        durability::draw(host, draw, event.corners, &layout);
        lookat::draw(host, draw, &layout);
    }

    /// Il mirino disegnato dal giocatore, al posto di quello vanilla (reso trasparente).
    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        crosshair::gui_layer_post(host, event);
        if enabled(host, "appleskin") {
            appleskin::layer_post(host, event);
        }
    }

    /// AppleSkin: l'esaurimento va disegnato PRIMA (dietro) i cosciotti.
    fn gui_layer_pre(&self, host: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        if enabled(host, "appleskin") {
            appleskin::layer_pre(host, event);
        }
        Flow::Continue
    }

    /// AppleSkin: i numeri della barra della vita e della fame (lasciamo disegnare il gioco).
    fn health_hud(&self, host: &mut dyn ClientHost, event: &mut HealthHudEvent<'_>) -> Option<Vec<GuiDraw>> {
        appleskin::health_hud(host, event);
        None
    }

    /// Le mod non possono cambiare da sole i file di Minecraft: il mirino trasparente e le icone dei
    /// tasti stanno in un resource pack dentro la mod (assets/.../resourcepacks/dfh_addons_ui),
    /// sempre attivo e nascosto.
    fn add_pack_finders(&self, _host: HostSide, event: &mut AddPackFindersEvent<'_>) {
        if event.packs.pack_type() != PackType::ClientResources {
            return;
        }
        let place = format!("{MOD_ID}:assets/{MOD_ID}/resourcepacks/dfh_addons_ui");
        let Ok(location) = Identifier::parse(&place) else { return };
        let mut pack = PackRegistration::new(location, PackType::ClientResources, Text::literal("Drooling Feral Addons"));
        pack.always_active = true;
        pack.hidden = true;
        pack.position = PackPosition::Top;
        let _ = event.packs.add_pack_finders(pack);
    }

    /// Inizio di ogni tick: apre e chiude gli editor (i clic li chiedono, qui si fa).
    fn client_tick_pre(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPreEvent) {
        if enabled(host, "hogdrop") {
            hogdrop_client::tick(host);
        } else {
            while host.consume_click(MOD_ID, "hogdrop") {}
        }
        menu::tick(host);
        elytra_editor::tick(host);
        elytra_render::tick(host);
        invmenu::flush(host);
        reacharound::update(host);
        if enabled(host, "appleskin") {
            appleskin::client_tick(host);
        }
    }

    /// A ogni fotogramma, prima di disegnarlo: i clic dell'inventario chiesti dagli hook del mouse
    /// (che possono solo guardare il gioco) si fanno qui.
    fn render_frame_pre(&self, host: &mut dyn ClientHost, _event: &mut RenderFramePreEvent) {
        elytra_render::new_frame();
        hogdrop_client::flush(host);
        invmenu::flush(host);
        reacharound::update(host);
    }

    /// Sopra le schermate: i nostri due tasti nel menu di pausa, e gli editor.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        let draw = &mut *event.draw;
        menu::note_screen(draw.size());
        if hogdrop_screen(host) {
            hogdrop_gui::render_screen(host, draw, event.screen.mouse);
            return;
        }
        if hogdrop_gui::items_active(event.screen) {
            hogdrop_gui::render_items(host, draw, event.screen);
            return;
        }
        match menu::open_editor(host) {
            Some(menu::Which::Hud) => hudeditor::render(host, draw, event.screen),
            Some(menu::Which::Crosshair) => crosshair::render(host, draw, event.screen),
            Some(menu::Which::Textures) => texscreen::render(host, draw, event.screen),
            Some(menu::Which::Elytra) => elytra_editor::render(host, draw, event.screen),
            None => {
                menu::draw_pause(host, draw, event.screen);
                draw_inventory(host, draw, event.screen);
            }
        }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let mouse = event.screen.mouse;
        let size = menu::screen_size();
        if hogdrop_screen(host) {
            hogdrop_gui::screen_click(host, mouse, event.button);
            return Flow::Cancel;
        }
        if hogdrop_gui::items_active(event.screen) {
            hogdrop_gui::items_press(host, event.screen, event.button, event.modifiers);
            return Flow::Cancel;
        }
        match menu::open_editor(host) {
            Some(menu::Which::Hud) => hudeditor::mouse_pressed(host, mouse, event.button),
            Some(menu::Which::Crosshair) => crosshair::mouse_pressed(host, mouse, event.button, size),
            Some(menu::Which::Textures) => texscreen::mouse_pressed(host, mouse, event.button, event.modifiers, size),
            Some(menu::Which::Elytra) => elytra_editor::mouse_pressed(host, mouse, event.button, event.modifiers, size),
            None => {
                if inventory_press(host, event.screen, event.button, event.modifiers) {
                    return Flow::Cancel;
                }
                return menu::click_pause(host, event.screen, event.button, size);
            }
        }
        Flow::Cancel
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        let (mouse, size) = (event.screen.mouse, menu::screen_size());
        if hogdrop_screen(host) {
            hogdrop_gui::screen_release();
            return Flow::Cancel;
        }
        if hogdrop_gui::items_active(event.screen) {
            hogdrop_gui::items_release(host, event.screen);
            return Flow::Cancel;
        }
        match menu::open_editor(host) {
            Some(menu::Which::Hud) => hudeditor::mouse_released(mouse, size),
            Some(menu::Which::Crosshair) => crosshair::mouse_released(mouse, size),
            Some(menu::Which::Textures) => texscreen::mouse_released(host, mouse, event.button, size),
            Some(menu::Which::Elytra) => elytra_editor::mouse_released(host),
            None => return if mousetweaks::release(event.button) { Flow::Cancel } else { Flow::Continue },
        }
        Flow::Cancel
    }

    /// Il mouse si muove con un tasto premuto (trascinare un riquadro, dipingere).
    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        let (mouse, size) = (event.screen.mouse, menu::screen_size());
        if hogdrop_screen(host) {
            hogdrop_gui::screen_drag(host, mouse);
            return Flow::Cancel;
        }
        if hogdrop_gui::items_active(event.screen) {
            hogdrop_gui::items_drag(mouse);
            return Flow::Cancel;
        }
        match menu::open_editor(host) {
            Some(menu::Which::Hud) => hudeditor::mouse_dragged(mouse, size),
            Some(menu::Which::Crosshair) => crosshair::mouse_dragged(mouse, size),
            Some(menu::Which::Textures) => texscreen::mouse_dragged(host, mouse, event.button, size),
            Some(menu::Which::Elytra) => elytra_editor::mouse_dragged(host, mouse, size),
            None => {
                let ours = invmenu::usable_screen(event.screen)
                    && enabled(host, "mouse_tweaks")
                    && invmenu::open(host).is_some_and(|open| mousetweaks::drag(host, &open, mouse));
                return if ours { Flow::Cancel } else { Flow::Continue };
            }
        }
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if hogdrop_screen(host) {
            hogdrop_gui::screen_scroll(event.scroll[1]);
            return Flow::Cancel;
        }
        if hogdrop_gui::items_active(event.screen) {
            hogdrop_gui::items_scroll(host, event.screen, event.scroll[1]);
            return Flow::Cancel;
        }
        match menu::open_editor(host) {
            Some(menu::Which::Hud) => {
                let size = menu::screen_size();
                hudeditor::scrolled(event.screen.mouse, event.scroll[1], size);
                Flow::Cancel
            }
            Some(menu::Which::Textures) => {
                texscreen::scrolled(host, event.screen.mouse, event.scroll[1], menu::screen_size());
                Flow::Cancel
            }
            Some(menu::Which::Elytra) => {
                elytra_editor::scrolled(event.scroll[1]);
                Flow::Cancel
            }
            Some(menu::Which::Crosshair) => Flow::Cancel,
            None => {
                let ours = invmenu::usable_screen(event.screen)
                    && enabled(host, "mouse_tweaks")
                    && enabled(host, "wheel_tweak")
                    && invmenu::open(host)
                        .is_some_and(|open| mousetweaks::wheel(host, &open, event.screen.mouse, event.scroll[1] as f32));
                if ours { Flow::Cancel } else { Flow::Continue }
            }
        }
    }

    /// INVIO e ESC negli editor (ESC non deve chiudere tutto: torna al menu di pausa).
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if hogdrop_screen(host) {
            return if hogdrop_gui::screen_key(host, event.key) { Flow::Cancel } else { Flow::Continue };
        }
        if hogdrop_gui::items_active(event.screen) {
            return if hogdrop_gui::items_key(host, event.key) { Flow::Cancel } else { Flow::Continue };
        }
        let mine = match menu::open_editor(host) {
            Some(menu::Which::Hud) => hudeditor::key(host, event.key),
            Some(menu::Which::Crosshair) => crosshair::key(host, event.key),
            Some(menu::Which::Textures) => texscreen::key(host, event.key, event.modifiers),
            Some(menu::Which::Elytra) => elytra_editor::key(host, event.key, event.modifiers),
            None => chestsearch::key(host, event.screen, event.key, event.modifiers),
        };
        if mine { Flow::Cancel } else { Flow::Continue }
    }

    /// Le lettere scritte nella barra di ricerca delle casse.
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if menu::open_editor(host).is_none() && !hogdrop_screen(host) && chestsearch::typed(host, event.screen, event.c) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    /// Sotto gli oggetti delle casse: le caselle trovate dalla ricerca si illuminano.
    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        if menu::open_editor(host).is_none() && !hogdrop_gui::items_active(event.screen) {
            chestsearch::draw_background(host, &mut *event.draw, event.screen);
        }
    }

    /// Sopra gli oggetti (sotto i tooltip): caselle sbiadite, numeri gialli e la barra di ricerca.
    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        if menu::open_editor(host).is_none() && !hogdrop_gui::items_active(event.screen) {
            chestsearch::draw_foreground(host, &mut *event.draw, event.screen);
        }
    }

    /// HogDrop: il telefono 3D nella mano destra vuota (senza il braccio).
    fn render_hand(&self, host: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> Flow {
        if hogdrop_phone::render_hand(host, event) { Flow::Cancel } else { Flow::Continue }
    }

    /// HogDrop: con il telefono in mano W e S scorrono la lista (e non si cammina).
    fn movement_input(&self, host: &dyn ClientHost, event: &mut MovementInputEvent) {
        hogdrop_client::movement(host, event);
    }

    /// HogDrop: Invio e Spazio scelgono il giocatore.
    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        hogdrop_client::key(host, event);
    }

    /// HogDrop: con il telefono in mano il clic sinistro sceglie e nessun clic arriva al mondo.
    fn interaction_key_mapping_triggered(&self, host: &mut dyn ClientHost, event: &mut InteractionKeyMappingTriggeredEvent) -> Flow {
        hogdrop_client::interaction(host, event)
    }

    /// Uscendo dal mondo il telefono si scorda tutto.
    fn client_player_logging_out(&self, _host: &mut dyn ClientHost, _event: &mut ClientPlayerLoggingOutEvent) {
        hogdrop_client::reset();
        appleskin::reset();
        hotbar::forget();
        reacharound::reset();
        elytra_render::reset();
    }

    // ------------------------------------------------------------------ HogDrop, lato server

    fn server_started(&self, host: &mut dyn ServerHost, _event: &mut ServerStartedEvent) {
        hogdrop_server::started(host);
        elytra_server::started(host);
    }

    fn server_stopped(&self, _host: &mut dyn ServerHost, _event: &mut ServerStoppedEvent) {
        hogdrop_server::stopped();
        elytra_server::stopped();
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            hogdrop_server::tick(host);
            appleskin::server_tick(host);
        }
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        hogdrop_server::logged_in(host, event.player);
        appleskin::forget(event.player);
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        appleskin::forget(event.player);
        elytra_server::logged_out(host, event.player);
    }

    /// Le elytra personalizzate: un layer sul modello del giocatore (rifatto a ogni caricamento
    /// delle risorse, come vuole il gioco).
    fn register_entity_layers(&self, _context: &RegistrationContext, event: &mut RegisterEntityLayersEvent<'_>) {
        elytra_render::register_layers(event);
    }

    /// Il mondo: i quadratini della luce per gli spawn e i raggi dei waypoint.
    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        lightmap::draw(host, event);
        waypoints::draw_beams(host, event);
    }

    /// I comandi `/wp` da completare in chat.
    fn register_client_commands(&self, _host: &mut dyn ClientHost, event: &mut RegisterClientCommandsEvent<'_>) {
        waypoints::register_commands(event);
    }

    /// Un comando scritto in chat: i `/wp` li teniamo noi, gli altri vanno avanti.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        waypoints::command(host, event)
    }

    /// Le righe dei tooltip degli oggetti: durabilita' e cibo. Per le shulker box togliamo le
    /// righe vanilla del contenuto, che la griglia mostra gia'.
    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        tooltips::add_lines(host, event);
        tooltips::hide_container_lines(host, event);
    }

    /// Si apre una schermata: se e' la cassa della morte ce lo segniamo.
    fn screen_opening(&self, host: &dyn ClientHost, event: &mut ScreenOpeningEvent<'_>) -> Option<ScreenOpening> {
        deathpoint::screen_opening(host, event);
        None
    }

    /// Si chiude una schermata: se era la cassa della morte, la freccia ha finito il suo lavoro.
    fn screen_closing(&self, host: &dyn ClientHost, _event: &mut ScreenClosingEvent<'_>) {
        deathpoint::screen_closing(host);
        chestsearch::closed(host);
        invanim::clear();
        mousetweaks::clear();
    }
}

/// La schermata aperta e' il telefono di HogDrop (la nostra schermata, non un editor)?
fn hogdrop_screen(host: &dyn ClientHost) -> bool {
    hogdrop_client::on_screen() && host.mod_screen() == Some(MOD_ID) && menu::open_editor(host).is_none()
}

/// Sopra le schermate dei menu: le pile che volano, l'anteprima della divisione e i tasti.
fn draw_inventory(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &ScreenView<'_>) {
    if !invmenu::usable_screen(screen) {
        return;
    }
    let Some(open) = invmenu::open(host) else { return };
    invanim::draw(host, draw, &open);
    if enabled(host, "mouse_tweaks") {
        mousetweaks::draw_preview(host, draw, &open);
    }
    if enabled(host, "inventory_sorting") {
        invbuttons::draw(host, draw, &open, screen.mouse);
    }
    chestsearch::draw_tooltip(host, draw, screen);
}

/// Un tasto del mouse giu' su una schermata dei menu: prima i nostri tasti, poi Mouse Tweaks.
/// Vero = il clic e' nostro.
fn inventory_press(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32, modifiers: u32) -> bool {
    if !invmenu::usable_screen(screen) {
        return false;
    }
    // Prima la barra di ricerca (un clic altrove le toglie solo il cursore).
    if chestsearch::press(host, screen, button, modifiers) {
        return true;
    }
    let Some(open) = invmenu::open(host) else { return false };
    if button == 0 && enabled(host, "inventory_sorting") && invbuttons::press(host, &open, screen.mouse) {
        return true;
    }
    enabled(host, "mouse_tweaks") && mousetweaks::press(host, &open, screen.mouse, button, modifiers)
}
