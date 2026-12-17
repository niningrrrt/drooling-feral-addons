# DFH - Addons (ex Drooling Feral Addons)

Mod **solo client** per **Horizon** (Minecraft Java Edition 26.3 riscritto in Rust) di **DFH Productions**.

Punto di morte, HUD info, durabilità, BlockViewer esteso, tooltip e anteprima delle shulker,
luce per gli spawn (F7), waypoint (N, `/wp`), editor dell'HUD (trascina, ridimensiona, togli con la X, Reset UI) e del mirino nel menu di pausa,
ordinamento di casse e inventario con i tasti accanto ai titoli (ordina, deposita, rifornisci, prendi tutto) e
comandi del mouse per spostare gli oggetti trascinando (destro, sinistro, Shift) o con la rotellina.

**Hotbar Editor** (dalla 0.5.0, tasto col cuore nel menu di pausa): ridisegna pixel per pixel cuori, fame,
armatura, hotbar, casella scelta e mano secondaria (zoom con la rotellina, pennello, gomma, secchiello,
contagocce, specchio, annulla/ripeti, colori recenti, anteprima "in gioco" animata) e cambia il colore di bolle
d'aria e barra dell'esperienza. Fino a 3 preset. Le texture diventano un resource pack vero, "DFH Textures"
(cartella `resourcepacks` dell'istanza): lo puoi anche regalare a un amico.

**HogDrop** (dalla 0.8.0, tasto **H** con la mano vuota): tiri fuori il telefono, con W/S scegli un giocatore
(clic, Spazio o Invio) e gli mandi fino a 2 pile di oggetti (trascinale sul telefono) o fino a 30 livelli di esperienza.
Chi riceve vede la notifica e sceglie Accept o Refuse; se rifiuta (o non risponde entro 10 minuti) le cose tornano a te.
Attesa di 10 minuti prima di rimandare alla stessa persona. Funziona tra giocatori che hanno questa mod,
su un server che la ha nel motore (come il DFH Server) o in giocatore singolo/LAN.

## Installazione (nessun file da scaricare)
1. Apri il **Horizon Launcher** → pagina **Mods** → **Add from GitHub**.
2. Incolla `https://github.com/niningrrrt/drooling-feral-addons` e conferma l'avviso "codice nativo".
3. Il launcher compila la mod da solo e la mostra in **Installed mods**.

**Aggiornare:** in Installed mods premi **Check for updates** → **Update to …**.

Lato client: i server non la chiedono (HogDrop però ha bisogno della mod anche sul server). È una mod *nativa* (2 mixin), legata alla build di Horizon `f1bb66f`.
