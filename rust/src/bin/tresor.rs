//! Werkzeug für die Revision (Konsole), nicht für den Analysten-PC.
//!
//!   harness-tresor schluessel <datei>
//!       Erzeugt den privaten Schlüssel (Datei) und zeigt den öffentlichen Empfänger (age1…).
//!   harness-tresor pruefen <paket.age> <siegel.json> <anker-ordner> <geraete-id> <schluessel-datei> <ziel-ordner>
use std::fs;
use std::io::Write;
use std::path::Path;

use age::secrecy::ExposeSecret;
use harness::tresor::{paket_pruefen, Anker};

fn schluessel(p: &str) -> Result<(), String> {
    let i = age::x25519::Identity::generate();
    let mut f = harness::tresor::geheim_anlegen(Path::new(p))?;
    f.write_all(i.to_string().expose_secret().as_bytes()).map_err(|e| e.to_string())?;
    println!("HARNESS_TRESOR_EMPFAENGER={}", i.to_public());
    Ok(())
}

fn pruefen(a: &[String]) -> Result<String, String> {
    let lies = |p: &str| fs::read(p).map_err(|e| format!("{p}: {e}"));
    let siegel = serde_json::from_slice(&lies(&a[1])?).map_err(|e| e.to_string())?;
    let mut anker: Vec<Anker> = vec![];
    for e in fs::read_dir(&a[2]).map_err(|e| format!("{}: {e}", a[2]))?.flatten() {
        anker.push(serde_json::from_slice(&lies(&e.path().to_string_lossy())?).map_err(|x| format!("{}: {x}", e.path().display()))?);
    }
    let id = String::from_utf8(lies(&a[4])?).map_err(|e| e.to_string())?.trim().parse().map_err(|_| "Schlüsseldatei ungültig".to_string())?;
    paket_pruefen(&lies(&a[0])?, &siegel, &anker, &a[3], &id, Path::new(&a[5]))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.first().map(|s| s.as_str()) {
        Some("schluessel") if a.len() == 2 => schluessel(&a[1]).map(|_| "Schlüssel erzeugt".to_string()),
        Some("pruefen") if a.len() == 7 => pruefen(&a[1..]),
        _ => Err("Aufruf: harness-tresor schluessel <datei> | pruefen <paket> <siegel> <anker-ordner> <geraete-id> <schluessel> <ziel>".into()),
    };
    match r {
        Ok(t) => println!("OK: {t}"),
        Err(e) => {
            eprintln!("FEHLER: {e}");
            std::process::exit(1);
        }
    }
}
