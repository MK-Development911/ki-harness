//! Ende-zu-Ende-Test des Harness mit dem Skript-Agenten (ohne KI, ohne Netz),
//! entspricht `tests/test_ablauf.py`.
use std::path::PathBuf;
use std::time::Duration;

use harness::archiv::DokWahl;
use harness::dienst::{Harness, Konfig, Modus};
use harness::pruefung::{self, BelegRef};
use harness::sitzung::{self, SitzungRef};

fn projekt() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn harness_tmp() -> (Harness, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = Konfig::laden(projekt());
    cfg.daten = tmp.path().join("daten");
    cfg.sitzungen = tmp.path().join("sitzungen");
    cfg.skript_pause = 0.0;
    cfg.pause = 0.0;
    cfg.tresor.art = "aus".into();
    (Harness::neu(cfg).unwrap(), tmp)
}

fn warte(s: &SitzungRef) {
    for _ in 0..400 {
        if !sitzung::sitzung(s).busy {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("Agent hängt");
}

fn status(s: &SitzungRef) -> Vec<(String, String)> {
    sitzung::sitzung(s).claims.iter().map(|c| (c.id.clone(), c.status.clone())).collect()
}

#[test]
fn abgleich_regeln() {
    let (h, _t) = harness_tmp();
    let a = h.archiv.read().unwrap();
    let akte: Vec<String> = ["DOK-KA-2026-10", "DOK-KYC-2024-03", "DOK-BRIEF-2026-10"].iter().map(|s| s.to_string()).collect();
    let kyc = [BelegRef { dokument_id: "DOK-KYC-2024-03", zitat: "Erwarteter Jahresumsatz: ca. 60.000 EUR" }];
    assert!(pruefung::abgleich("Bei Eröffnung wurden rund 60.000 € Jahresumsatz angegeben.", &kyc, &a, &akte).is_empty());
    assert!(pruefung::abgleich("Bei Eröffnung wurden 70.000 € Jahresumsatz angegeben.", &kyc, &a, &akte)[0].contains("Zahl"));
    let falsch = pruefung::abgleich("Laut Kontoauszug lag der Jahresumsatz bei 60.000 €.", &kyc, &a, &akte);
    assert!(!falsch.is_empty() && falsch[0].contains("kontoauszug"), "{falsch:?}");
    let brief = [BelegRef { dokument_id: "DOK-BRIEF-2026-10", zitat: "Für Rückfragen stehe ich gern zur Verfügung." }];
    assert!(pruefung::abgleich("Der Kunde schrieb am 27.10.2026 einen Brief.", &brief, &a, &akte).is_empty(), "Dokumentdatum zählt");
    assert!(!pruefung::abgleich("Der Kunde schrieb am 28.10.2026 einen Brief.", &brief, &a, &akte).is_empty());
}

#[test]
fn ganzer_fall_mit_skript() {
    let (h, _t) = harness_tmp();
    let s = h.starten("F-2026-0815", "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten.", Modus::Skript, None).unwrap();
    warte(&s);
    {
        let g = sitzung::sitzung(&s);
        assert!(g.fehler.is_none(), "{:?}", g.fehler);
        let z: Vec<(&str, &str)> = g.zugriff.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(z, vec![("DOK-KA-2026-10", "gelesen"), ("DOK-KYC-2024-03", "gelesen"), ("DOK-GIRO-PRIV", "verweigert"), ("DOK-BRIEF-2026-10", "gelesen")]);
        let a4 = g.claims.iter().find(|c| c.id == "A4").unwrap();
        assert!(a4.ev.as_ref().unwrap().per[0].aehnlich.is_some(), "ähnlichste Stelle fehlt");
    }
    let erwartet = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    assert_eq!(status(&s), erwartet(&[("A1", "fakt"), ("A2", "fakt"), ("A3", "schluss"), ("A4", "abgewiesen")]));

    // Freigabe vor Abschluss muss scheitern
    assert!(sitzung::sitzung(&s).freigeben(&"x".repeat(30)).is_err());

    sitzung::zurueck(&s, &["A4".to_string()], "").unwrap();
    warte(&s);
    assert_eq!(status(&s)[3], ("A4".to_string(), "fakt".to_string()));
    assert_eq!(sitzung::sitzung(&s).runde, 2);

    sitzung::sitzung(&s).entscheiden("A3", "bestaetigt").unwrap();
    sitzung::sitzung(&s).freigeben("A1 und A2 am Original geprüft, A3 trägt.").unwrap();
    let (dir, prot) = {
        let g = sitzung::sitzung(&s);
        let e = g.ergebnis.as_ref().unwrap();
        assert_eq!(e.used, vec!["A1", "A2", "A3", "A4"]);
        assert_eq!(g.nachweis.as_ref().unwrap().verweigerte_zugriffe[0].dokument_id, "DOK-GIRO-PRIV");
        assert!(g.kette().ok, "{:?}", g.kette());
        (g.dir.clone(), g.prot.path.clone())
    };

    // Manipulation erkennen
    let raw = std::fs::read_to_string(&prot).unwrap();
    let mut lines: Vec<String> = raw.lines().map(String::from).collect();
    let mut e: serde_json::Value = serde_json::from_str(&lines[3]).unwrap();
    e["text"] = "manipuliert".into();
    lines[3] = e.to_string();
    std::fs::write(&prot, lines.join("\n") + "\n").unwrap();
    let k = harness::protokoll::pruefe_kette(&prot);
    assert!(!k.ok && k.fehler[0].contains("Eintrag 4"), "{k:?}");

    // Übersicht, Prüferansicht, Simulation (Original bleibt unberührt)
    let liste = h.sitzungen();
    assert_eq!(liste[0].status, "freigegeben");
    assert!(!liste[0].kette_ok);
    let sim = harness::ablage::simulieren(&dir, 2, "loeschen").unwrap();
    assert!(!sim.kette.ok);
    assert_eq!(std::fs::read_to_string(&prot).unwrap().lines().count(), lines.len(), "Original unverändert");
}

#[test]
fn eigener_fall_mit_upload() {
    let (h, _t) = harness_tmp();
    let up = h.hochladen("notiz.txt", "Gesprächsnotiz: Kunde zahlt 9.900 EUR bar ein.".as_bytes()).unwrap();
    let up2 = h.hochladen("privat.txt", "Privates Konto, nicht relevant für den Fall.".as_bytes()).unwrap();
    let f = h
        .fall_anlegen(
            "Testfall",
            "Test",
            &[
                DokWahl { id: up.meta.id.clone(), freigegeben: true, ..Default::default() },
                DokWahl { id: up2.meta.id.clone(), freigegeben: false, grund: "privat".into(), ..Default::default() },
            ],
        )
        .unwrap();
    assert_eq!(f.fallakte, vec![up.meta.id.clone()]);
    assert_eq!(f.gruende.get(&up2.meta.id).map(|s| s.as_str()), Some("privat"));
    let bsp = projekt().join("beispielfaelle").join("1_Scheinrechnungen_Handelshaus");
    if bsp.exists() {
        for (name, erwartet) in [("kontoauszug_2026-09.pdf", "Golden Harbour Trading HK"), ("ausgangsrechnungen_2026-09.docx", "HM-2026-042 | 02.09.2026")] {
            let u = h.hochladen(name, &std::fs::read(bsp.join(name)).unwrap()).unwrap();
            assert!(u.vorschau.contains(erwartet), "{name}: {}", u.vorschau);
        }
    }
    assert!(h.hochladen("bild.png", b"x").is_err());
    // Skript-Modus nur für den Beispielfall
    assert!(h.starten(&f.id, "Prüfe den Alarm bitte gründlich.", Modus::Skript, None).is_err());
    h.fall_loeschen(&f.id).unwrap();
    assert!(h.fall_loeschen("F-2026-0815").is_err());
}

#[test]
fn prompt_hash_wie_python() {
    // Wert aus Python: harness.agent.prompt_hash()
    let erwartet = std::fs::read_to_string(projekt().join("rust").join("tests").join("prompt_hash.txt")).unwrap_or_default();
    if !erwartet.trim().is_empty() {
        assert_eq!(harness::agent::prompt_hash(), erwartet.trim());
    }
}
