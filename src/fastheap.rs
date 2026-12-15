//! **Memoria veloce su Windows** (Segment Heap), per il volo veloce con il LOD acceso.
//!
//! Il gioco ufficiale usa un gestore della memoria molto veloce (mimalloc). La versione di Windows
//! su cui si costruiscono le mod NATIVE usa invece quello di sistema (`system-allocator`: li' la
//! libreria standard di Rust e' una DLL a parte). Quando tanti thread chiedono memoria insieme
//! (terreno e LOD in arrivo mentre voli) si mettono in fila: misurato col tridente + elitre,
//! 131-192 FPS invece di 311-352 del gioco senza mod.
//!
//! Windows ha un gestore piu' moderno, il "Segment Heap", che un programma chiede con un file
//! `<exe>.manifest` accanto all'exe (il nostro exe non ne ha uno incorporato). Con quello: 263-286 FPS.
//! TRAPPOLA (verificata): Windows si ricorda che un exe gia' avviato NON aveva il manifest e ignora
//! il file aggiunto dopo, finche' non cambia la data dell'exe: per questo aggiorniamo anche quella.
//! Vale dal prossimo avvio del gioco.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Il manifest: chiede solo il Segment Heap, nient'altro cambia.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </windowsSettings>
  </application>
</assembly>
"#;

static CHECKED: AtomicBool = AtomicBool::new(false);

/// Al primo tick di ogni avvio: se il manifest manca (o e' diverso) lo scrive, e una volta per ogni exe
/// ne fa cambiare la data. Le build nuove del launcher partono da una copia della precedente: il
/// manifest c'e' gia', ma l'exe nuovo va "svegliato" lo stesso. Gli exe fatti sono in `fast_heap.txt`.
pub fn check(instance_dir: &Path) {
    if CHECKED.swap(true, Ordering::Relaxed) || !cfg!(windows) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut name = exe.clone().into_os_string();
    name.push(".manifest");
    let manifest = std::path::PathBuf::from(name);
    if !std::fs::read_to_string(&manifest).is_ok_and(|text| text == MANIFEST) && std::fs::write(&manifest, MANIFEST).is_err() {
        return;
    }
    let done = instance_dir.join("config").join(crate::MOD_ID).join("fast_heap.txt");
    let text = std::fs::read_to_string(&done).unwrap_or_default();
    let me = exe.to_string_lossy().to_string();
    if text.lines().any(|line| line == me) {
        return;
    }
    // Teniamo solo gli ultimi 20: le build vecchie spariscono.
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    lines.push(&me);
    let keep = lines.len().saturating_sub(20);
    if let Some(dir) = done.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&done, lines[keep..].join("\n") + "\n").is_ok() {
        touch(&exe);
    }
}

/// Cambia la data dell'exe. Mentre il gioco gira Windows non lo permette (verificato: "file in uso"),
/// quindi lo fa un piccolo PowerShell nascosto che aspetta la chiusura del gioco.
#[cfg(windows)]
fn touch(exe: &Path) {
    use std::os::windows::process::CommandExt;
    /// Nessuna finestra per il PowerShell.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// Fuori dal "job" del gioco: il launcher e horizon-ctl chiudono tutti i figli quando il gioco esce.
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let script = "Wait-Process -Id $env:DFH_PID -ErrorAction SilentlyContinue; \
                  (Get-Item -LiteralPath $env:DFH_EXE).LastWriteTime = Get-Date";
    // CONCETTO RUST - `Command` costruisce un programma da lanciare un pezzo alla volta (il "builder"):
    // il percorso e il numero del processo passano come variabili d'ambiente, cosi' spazi e
    // apostrofi nel percorso non rompono il comando. `spawn` lo avvia senza aspettarlo.
    // Il percorso intero: il gioco puo' partire con un PATH ridotto (verificato: "powershell" da solo non parte).
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let powershell = Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let start = |flags: u32| {
        std::process::Command::new(&powershell)
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .env("DFH_PID", std::process::id().to_string())
            .env("DFH_EXE", exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    // Se il job non permette di uscirne, Windows rifiuta: allora proviamo da dentro.
    if start(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB).is_err() {
        let _ = start(CREATE_NO_WINDOW);
    }
}

#[cfg(not(windows))]
fn touch(_exe: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_chiede_solo_il_segment_heap() {
        assert!(MANIFEST.contains("<heapType xmlns=\"http://schemas.microsoft.com/SMI/2020/WindowsSettings\">SegmentHeap</heapType>"));
        assert_eq!(MANIFEST.matches("<windowsSettings>").count(), 1);
    }
}
