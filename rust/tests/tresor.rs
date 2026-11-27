//! Abschluss und Versiegelung: normaler Weg und Angriffe.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use harness::dienst::{Harness, Konfig, Modus, SiegelStand};
use harness::protokoll::{eintrag_hash, pruefe_kette, GENESIS};
use harness::sitzung;
use harness::tresor::{anker_stand, paket_pruefen, siegel_lesen, Anker, Siegel};
use serde_json::{Map, Value};

struct Stand {
    h: Harness,
    tmp: tempfile::TempDir,
    id: age::x25519::Identity,
}

fn cfg(tmp: &Path, empf: &str) -> Konfig {
    let mut c = Konfig::laden(PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf());
    c.daten = tmp.join("daten");
    c.sitzungen = tmp.join("sitzungen");
    c.skript_pause = 0.0;
    c.tresor = Default::default();
    c.tresor.art = "ordner".into();
    c.tresor.ordner = tmp.join("tresor");
    c.tresor.empfaenger = empf.into();
    c
}

fn neu() -> Stand {
    let tmp = tempfile::tempdir().unwrap();
    let id = age::x25519::Identity::generate();
    let h = Harness::neu(cfg(tmp.path(), &id.to_public().to_string())).unwrap();
    Stand { h, tmp, id }
}

fn bis(was: &str, f: impl Fn() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("Zeitüberschreitung: {was}");
}

/// Ganzer Fall bis zur Freigabe; gibt Sitzungs-ID und Ordner zurück.
fn freigegeben(h: &Harness) -> (String, PathBuf) {
    let s = h.starten("F-2026-0815", "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten.", Modus::Skript, None).unwrap();
    let ruhig = || !sitzung::sitzung(&s).busy;
    bis("Runde 1", ruhig);
    sitzung::zurueck(&s, &["A4".into()], "").unwrap();
    bis("Runde 2", ruhig);
    let mut g = sitzung::sitzung(&s);
    g.entscheiden("A3", "bestaetigt").unwrap();
    g.freigeben("A1 und A2 am Original geprüft, A3 trägt.").unwrap();
    let (id, dir, n) = (g.id.clone(), g.dir.clone(), g.prot.entries.len() as i64);
    drop(g);
    if h.tresor.is_some() {
        bis("Verankerung", || anker_stand(&dir).0 == n);
    }
    (id, dir)
}

fn versiegelt(h: &Harness, id: &str) -> Siegel {
    bis("Versiegelung", || !matches!(h.siegel_stand(id), SiegelStand::Laeuft));
    match h.siegel_stand(id) {
        SiegelStand::Versiegelt(s) => s,
        x => panic!("{x:?}"),
    }
}

fn anker(t: &Path, s: &Siegel) -> Vec<Anker> {
    fs::read_dir(t.join("tresor/anker").join(&s.tresor_id)).unwrap().map(|e| serde_json::from_slice(&fs::read(e.unwrap().path()).unwrap()).unwrap()).collect()
}

#[test]
fn normaler_weg_und_angriffe_auf_das_paket() {
    let st = neu();
    let (id, dir) = freigegeben(&st.h);
    st.h.abschliessen(&id, "freigegeben").unwrap();
    let s = versiegelt(&st.h, &id);
    assert!(s.simulation);
    let paket = fs::read(st.tmp.path().join("tresor").join(&s.paket)).unwrap();
    let a = anker(st.tmp.path(), &s);
    let g = st.h.tresor.as_ref().unwrap().geraet_id();
    let p = |pk: &[u8], si: &Siegel, an: &[Anker], ge: &str, i: &age::x25519::Identity| paket_pruefen(pk, si, an, ge, i, &tempfile::tempdir().unwrap().path().join("x"));

    assert!(p(&paket, &s, &a, &g, &st.id).is_ok(), "{:?}", p(&paket, &s, &a, &g, &st.id));
    // Speicher sieht weder Inhalt noch Sitzungsnummer
    let hat = |b: &[u8], x: &str| b.windows(x.len()).any(|w| w == x.as_bytes());
    assert!(!hat(&paket, "Bareinzahlung") && !hat(&paket, &id) && !hat(&paket, "protokoll.jsonl"));
    for e in &a {
        assert!(!serde_json::to_string(e).unwrap().contains(&id));
    }
    // fremder Schlüssel, fremdes Gerät, verändertes Paket, verändertes Siegel
    assert!(p(&paket, &s, &a, &g, &age::x25519::Identity::generate()).is_err());
    assert!(p(&paket, &s, &a, &"00".repeat(32), &st.id).is_err());
    let mut k = paket.clone();
    let m = k.len() / 2;
    k[m] ^= 1;
    assert!(p(&k, &s, &a, &g, &st.id).is_err());
    let mut f = s.clone();
    f.kopf = "0".repeat(64);
    assert!(p(&paket, &f, &a, &g, &st.id).unwrap_err().contains("Signatur"));
    // letzter Anker unterschlagen, Anker gefälscht
    let ohne: Vec<Anker> = a.iter().filter(|x| x.nr != s.eintraege as i64).cloned().collect();
    assert!(p(&paket, &s, &ohne, &g, &st.id).unwrap_err().contains("fehlt"));
    let mut falsch = a.clone();
    falsch[0].kopf = "1".repeat(64);
    assert!(p(&paket, &s, &falsch, &g, &st.id).is_err());
    // nach dem Abschluss geht nichts mehr
    let live = st.h.live_sitzung(&id).unwrap();
    assert!(sitzung::sitzung(&live).entscheiden("A1", "ausgeschlossen").unwrap_err().contains("abgeschlossen"));
    assert!(sitzung::zurueck(&live, &["A1".into()], "").unwrap_err().contains("abgeschlossen"));
    assert!(st.h.abschliessen(&id, "x").is_err());
    assert!(pruefe_kette(&dir.join("protokoll.jsonl")).ok);
}

#[test]
fn rohausgaben_und_fremde_dateien_fallen_auf() {
    for angriff in 0..3 {
        let st = neu();
        let (_, dir) = freigegeben(&st.h);
        let mut prot = harness::protokoll::Protokoll::oeffnen(dir.join("protokoll.jsonl")).unwrap();
        harness::tresor::abschliessen(&mut prot, &dir, "freigegeben").unwrap();
        let roh = dir.join("agent_rohausgaben.jsonl");
        match angriff {
            0 => fs::write(&roh, "gefälscht").unwrap(),
            1 => fs::remove_file(&roh).unwrap(),
            _ => fs::write(dir.join("99_untergeschoben.json"), "{}").unwrap(),
        }
        assert!(pruefe_kette(&dir.join("protokoll.jsonl")).ok, "die Kette allein merkt das nicht");
        assert!(st.h.tresor.as_ref().unwrap().versiegeln(&dir).is_err(), "Angriff {angriff}");
        assert!(siegel_lesen(&dir).is_none());
    }
}

#[test]
fn neu_geschriebene_kette_widerspricht_den_ankern() {
    let st = neu();
    let (id, dir) = freigegeben(&st.h);
    // Angreifer ändert Eintrag 3 und rechnet alle Hashes neu
    let p = dir.join("protokoll.jsonl");
    let mut prev = GENESIS.to_string();
    let mut out = String::new();
    for (i, l) in fs::read_to_string(&p).unwrap().lines().enumerate() {
        let mut e: Map<String, Value> = serde_json::from_str(l).unwrap();
        if i == 2 {
            e.insert("text".into(), "gefälscht".into());
        }
        e.insert("prev_hash".into(), prev.into());
        prev = eintrag_hash(&e);
        e.insert("hash".into(), prev.clone().into());
        out.push_str(&serde_json::to_string(&e).unwrap());
        out.push('\n');
    }
    fs::write(&p, out).unwrap();
    assert!(pruefe_kette(&p).ok, "ohne Anker sieht die Fälschung intakt aus");
    // die laufende Sitzung merkt es
    assert!(st.h.abschliessen(&id, "freigegeben").is_err());
    // nach einem Neustart ließe sie sich versiegeln, aber die Anker verraten sie
    let h2 = Harness::neu(cfg(st.tmp.path(), &st.id.to_public().to_string())).unwrap();
    h2.abschliessen(&id, "freigegeben").unwrap();
    let s = versiegelt(&h2, &id);
    let paket = fs::read(st.tmp.path().join("tresor").join(&s.paket)).unwrap();
    let e = paket_pruefen(&paket, &s, &anker(st.tmp.path(), &s), &h2.tresor.as_ref().unwrap().geraet_id(), &st.id, &st.tmp.path().join("aus")).unwrap_err();
    assert!(e.contains("widerspricht"), "{e}");
}

#[test]
fn abbruch_aus_dem_archiv_und_falsche_einrichtung() {
    let st = neu();
    let s = st.h.starten("F-2026-0815", "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten.", Modus::Skript, None).unwrap();
    bis("Runde", || !sitzung::sitzung(&s).busy);
    let id = sitzung::sitzung(&s).id.clone();
    let h2 = Harness::neu(cfg(st.tmp.path(), &st.id.to_public().to_string())).unwrap();
    h2.abschliessen(&id, "ohne Freigabe beendet").unwrap();
    versiegelt(&h2, &id);

    let mut c = cfg(st.tmp.path(), "kein-schluessel");
    c.tresor.art = "ordner".into();
    assert!(Harness::neu(c.clone()).is_err());
    c.tresor.empfaenger = st.id.to_public().to_string();
    c.tresor.art = "s3".into();
    c.tresor.bucket = "sitzungen".into();
    c.tresor.key = "k".into();
    c.tresor.secret = "geheim-123".into();
    c.tresor.url = "http://s3.bank.test".into();
    assert!(Harness::neu(c.clone()).err().unwrap().contains("unverschlüsselt"));
    assert!(!format!("{c:?}").contains("geheim-123"), "Zugangsdaten nicht in Ausgaben");
    // Speicher weg: Prüfung läuft weiter, Fehler sichtbar, Siegel fehlt
    c.tresor.url = "http://127.0.0.1:1".into();
    let h = Harness::neu(c).unwrap();
    let s = h.starten("F-2026-0815", "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten.", Modus::Skript, None).unwrap();
    bis("Runde", || !sitzung::sitzung(&s).busy);
    let (id, dir) = { let g = sitzung::sitzung(&s); (g.id.clone(), g.dir.clone()) };
    h.abschliessen(&id, "ohne Freigabe beendet").unwrap();
    bis("Fehler", || matches!(h.siegel_stand(&id), SiegelStand::Fehler(_)));
    bis("Ankerfehler", || anker_stand(&dir).1.is_some());
    assert!(siegel_lesen(&dir).is_none());
}

#[test]
fn vorfuehrung_ohne_einrichtung() {
    let tmp = tempfile::tempdir().unwrap();
    let h = Harness::neu(cfg(tmp.path(), "")).unwrap();
    let (id, dir) = freigegeben(&h);
    h.abschliessen(&id, "freigegeben").unwrap();
    let vorher = fs::read(tmp.path().join("tresor").join(versiegelt(&h, &id).paket)).unwrap();
    let t = h.tresor.as_ref().unwrap();
    let l = t.pruefliste(&dir);
    assert!(l.len() == 5 && l.iter().all(|p| p.ok), "{l:?}");
    for a in ["datei", "kette", "paket", "ueberschreiben"] {
        let r = t.angreifen(&dir, a).unwrap();
        assert!(r.erkannt, "{r:?}");
    }
    assert!(t.angreifen(&dir, "kette").unwrap().text.contains("sah intakt aus"));
    // Angriffe liefen auf Kopien: Abschluss unverändert gültig
    assert!(t.pruefliste(&dir).iter().all(|p| p.ok));
    assert_eq!(vorher, fs::read(tmp.path().join("tresor").join(siegel_lesen(&dir).unwrap().paket)).unwrap());
    assert_eq!(h.sitzungen()[0].status, "versiegelt");
    // Echte Änderung am Original wird in der Liste rot
    fs::write(dir.join("agent_rohausgaben.jsonl"), "x").unwrap();
    assert!(t.pruefliste(&dir).iter().any(|p| !p.ok));
}

/// Nur mit laufendem Test-Speicher: S3_TEST_URL, S3_TEST_TSA, S3_TEST_AUS (Ordner für die Gegenprüfung).
#[test]
fn s3_mit_objektlock() {
    let Ok(url) = std::env::var("S3_TEST_URL") else { return };
    let st = neu();
    let mut c = cfg(st.tmp.path(), &st.id.to_public().to_string());
    c.tresor.art = "s3".into();
    c.tresor.url = url;
    c.tresor.bucket = "sitzungen".into();
    c.tresor.region = "us-east-1".into();
    c.tresor.key = "testkey".into();
    c.tresor.secret = "testsecret".into();
    c.tresor.tsa = std::env::var("S3_TEST_TSA").unwrap_or_default();
    let h = Harness::neu(c.clone()).unwrap();
    let (id, _) = freigegeben(&h);
    h.abschliessen(&id, "freigegeben").unwrap();
    let s = versiegelt(&h, &id);
    assert!(!s.simulation && !s.version.is_empty() && s.zeitstempel == !c.tresor.tsa.is_empty());
    let aus = PathBuf::from(std::env::var("S3_TEST_AUS").unwrap());
    use age::secrecy::ExposeSecret;
    fs::write(aus.join("id.key"), st.id.to_string().expose_secret()).unwrap();
    fs::write(aus.join("geraet.txt"), h.tresor.as_ref().unwrap().geraet_id()).unwrap();
    fs::write(aus.join("siegel.json"), serde_json::to_vec(&s).unwrap()).unwrap();
    // Bucket ohne Objektlock wird abgelehnt
    c.tresor.bucket = "ohne-lock".into();
    let h = Harness::neu(c).unwrap();
    let dir = h.ordner(&id).unwrap();
    fs::remove_file(dir.join("siegel.json")).unwrap();
    let e = h.tresor.as_ref().unwrap().versiegeln(&dir).unwrap_err();
    assert!(e.contains("Versions-ID"), "{e}");
}

/// Nur mit Test-Server: MTLS_TEST = Ordner mit ca, fremd, cli (PEM).
#[test]
fn mtls() {
    let Ok(w) = std::env::var("MTLS_TEST") else { return };
    let w = PathBuf::from(w);
    let pfad = |n: &str| w.join(n).to_string_lossy().to_string();
    let st = neu();
    let (id, dir) = freigegeben(&st.h);
    let mut prot = harness::protokoll::Protokoll::oeffnen(dir.join("protokoll.jsonl")).unwrap();
    harness::tresor::abschliessen(&mut prot, &dir, "freigegeben").unwrap();
    let versuch = |ca: &str, cert: bool| {
        let mut c = cfg(st.tmp.path(), &st.id.to_public().to_string());
        c.tresor.art = "s3".into();
        c.tresor.url = "https://localhost:8320".into();
        c.tresor.bucket = "sitzungen".into();
        c.tresor.region = "us-east-1".into();
        c.tresor.key = "k".into();
        c.tresor.secret = "s".into();
        c.tresor.ca = pfad(ca);
        if cert {
            c.tresor.cert = pfad("cli.pem");
            c.tresor.cert_key = pfad("cli.key");
        }
        Harness::neu(c).unwrap().tresor.unwrap().versiegeln(&dir)
    };
    assert!(versuch("ca.pem", false).is_err(), "ohne Client-Zertifikat");
    assert!(versuch("fremd.pem", true).is_err(), "fremde Server-CA");
    assert_eq!(versuch("ca.pem", true).unwrap().version, "v1");
    let _ = id;
}
