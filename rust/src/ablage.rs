//! Lesender Zugriff auf abgelegte Sitzungen: Übersicht, Archivansicht, Prüferansicht, Aufzeichnungen.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::Aufzeichnung;
use crate::archiv::Archiv;
use crate::protokoll::{pruefe_kette, Eintrag, Kette};
use crate::pyjson;
use crate::sitzung::{Entwurf, Nachweis};

fn dateien(ordner: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(ordner).map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Letzte Datei `*_<endung>.json` im Ordner.
pub fn json_datei(ordner: &Path, endung: &str) -> Option<Value> {
    let suffix = format!("_{endung}.json");
    let p = dateien(ordner).into_iter().filter(|p| name(p).ends_with(&suffix)).last()?;
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

pub fn eintraege_roh(ordner: &Path) -> Vec<Value> {
    let raw = fs::read_to_string(ordner.join("protokoll.jsonl")).unwrap_or_default();
    raw.lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|_| serde_json::json!({"nr": null, "text": "(unlesbarer Eintrag)"})))
        .collect()
}

pub fn eintraege(ordner: &Path) -> Vec<Eintrag> {
    eintraege_roh(ordner).iter().map(Eintrag::aus_value).collect()
}

fn ordner_liste(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = dateien(root).into_iter().filter(|p| p.is_dir()).collect();
    v.sort_by_key(|p| std::cmp::Reverse(name(p)));
    v
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SitzungZeile {
    pub id: String,
    pub fall: String,
    pub fall_titel: String,
    pub auftrag: String,
    pub analystin: String,
    pub modell: String,
    pub agent: String,
    pub start: Option<String>,
    pub ende: Option<String>,
    pub status: String,
    pub live: bool,
    pub eintraege: usize,
    pub aussagen: Option<usize>,
    pub uebernommen: Option<usize>,
    pub kette_ok: bool,
}

/// `live`: Sitzungs-ID -> läuft gerade
pub fn uebersicht(root: &Path, live: &BTreeMap<String, bool>) -> Vec<SitzungZeile> {
    let mut rows = vec![];
    for ordner in ordner_liste(root) {
        let Some(auftrag) = json_datei(&ordner, "auftrag") else { continue };
        let nachweis = json_datei(&ordner, "nachweisdokument");
        let log = eintraege_roh(&ordner);
        let id = name(&ordner);
        let l = live.get(&id);
        let status = if crate::tresor::siegel_lesen(&ordner).is_some() {
            "versiegelt"
        } else if crate::tresor::ist_abgeschlossen(&ordner) {
            "abgeschlossen"
        } else if nachweis.is_some() {
            "freigegeben"
        } else if l == Some(&true) {
            "läuft"
        } else if l.is_some() {
            "offen"
        } else {
            "abgebrochen"
        };
        let s = |k: &str| auftrag.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        rows.push(SitzungZeile {
            fall_titel: auftrag.get("fall_titel").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| s("fall")),
            fall: s("fall"),
            auftrag: s("auftrag"),
            analystin: s("analystin"),
            modell: s("modell"),
            agent: s("agent"),
            start: log.first().and_then(|e| e["zeit"].as_str()).map(String::from),
            ende: log.last().and_then(|e| e["zeit"].as_str()).map(String::from),
            status: status.into(),
            live: l.is_some(),
            eintraege: log.len(),
            aussagen: nachweis.as_ref().and_then(|n| n["aussagen"].as_array()).map(|a| a.len()),
            uebernommen: nachweis.as_ref().and_then(|n| n["freigabe"]["uebernommen"].as_array()).map(|a| a.len()),
            kette_ok: pruefe_kette(&ordner.join("protokoll.jsonl")).ok,
            id,
        });
    }
    rows
}

#[derive(Clone, Debug, Default)]
pub struct ArchivSicht {
    pub id: String,
    pub ordner: String,
    pub auftrag: Value,
    pub log: Vec<Eintrag>,
    pub nachweis: Option<Nachweis>,
    pub entwurf: Option<Entwurf>,
    pub kette: Kette,
}

pub fn archivansicht(ordner: &Path) -> Option<ArchivSicht> {
    let auftrag = json_datei(ordner, "auftrag")?;
    Some(ArchivSicht {
        id: name(ordner),
        ordner: format!("sitzungen/{}/", name(ordner)),
        auftrag,
        log: eintraege(ordner),
        nachweis: json_datei(ordner, "nachweisdokument").and_then(|v| serde_json::from_value(v).ok()),
        entwurf: json_datei(ordner, "entwurf_verdachtsmeldung").and_then(|v| serde_json::from_value(v).ok()),
        kette: pruefe_kette(&ordner.join("protokoll.jsonl")),
    })
}

const AUFZEICHENBAR: &[&str] = &["ollama", "mistral"];

/// Liest einen echten KI-Lauf als Aufzeichnung: Rohausgaben je Runde und welche
/// Aussagen die Analystin in welcher Runde zurückgegeben hat.
///
/// Mit `archiv`: nur gültig, wenn alle Dokumente der Fallakte noch denselben Hash haben
/// wie beim Original-Lauf. Sonst wäre das Ergebnis der Wiedergabe nicht dasselbe.
pub fn aufzeichnung(ordner: &Path, archiv: Option<&Archiv>) -> Option<Aufzeichnung> {
    let auftrag = json_datei(ordner, "auftrag")?;
    let roh = ordner.join("agent_rohausgaben.jsonl");
    if !AUFZEICHENBAR.contains(&auftrag["agent"].as_str().unwrap_or("")) || !roh.exists() {
        return None;
    }
    if let Some(archiv) = archiv {
        let akte = json_datei(ordner, "fallakte").unwrap_or_default();
        let frei = akte["freigegeben"].as_array().cloned().unwrap_or_default();
        let fall = archiv.faelle.get(auftrag["fall"].as_str().unwrap_or(""))?;
        let mut a: Vec<String> = frei.iter().filter_map(|d| d["id"].as_str().map(String::from)).collect();
        let mut b = fall.fallakte.clone();
        a.sort();
        b.sort();
        if a != b {
            return None; // Fall gibt es nicht mehr oder seine Fallakte ist eine andere
        }
        for d in &frei {
            let aktuell = archiv.get(d["id"].as_str().unwrap_or(""))?;
            if Some(aktuell.sha256.as_str()) != d["sha256"].as_str() {
                return None;
            }
        }
    }
    let mut runden: BTreeMap<u32, Vec<Value>> = BTreeMap::new();
    for line in fs::read_to_string(&roh).ok()?.lines() {
        let mut m: Value = serde_json::from_str(line).ok()?;
        let r = m.as_object_mut()?.shift_remove("runde")?.as_u64()? as u32;
        runden.entry(r).or_default().push(m);
    }
    let fertig: Vec<u32> = dateien(ordner)
        .iter()
        .map(|p| name(p))
        .filter(|n| n.contains("_antwort_runde") && n.ends_with(".json"))
        .filter_map(|n| n.trim_end_matches(".json").rsplit_once("runde").and_then(|(_, r)| r.parse().ok()))
        .collect();
    if fertig.is_empty() {
        return None;
    }
    let mut zurueck: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut n = 1;
    let log = eintraege_roh(ordner);
    for e in &log {
        let t = e["text"].as_str().unwrap_or("");
        if let Some(rest) = t.strip_prefix("gibt ").and_then(|r| r.strip_suffix(" an den Agenten zurück")) {
            n += 1;
            zurueck.insert(n, rest.split(',').map(|x| x.trim().to_string()).collect());
        }
    }
    // nur Runden, die tatsächlich eine Antwort geliefert haben
    runden.retain(|r, _| fertig.contains(r));
    zurueck.retain(|r, _| runden.contains_key(r));
    let schritte = runden.values().map(|s| s.len()).sum();
    Some(Aufzeichnung {
        sitzung: name(ordner),
        fall: auftrag["fall"].as_str().unwrap_or("").into(),
        auftrag: auftrag["auftrag"].as_str().unwrap_or("").into(),
        modell: pyjson::py_str(auftrag.get("modell"), "None"),
        datum: log.first().and_then(|e| e["zeit"].as_str()).unwrap_or("").into(),
        runden,
        zurueck,
        schritte,
    })
}

pub fn aufzeichnungen(root: &Path, fall_id: &str, archiv: Option<&Archiv>) -> Vec<Aufzeichnung> {
    ordner_liste(root).iter().filter_map(|o| aufzeichnung(o, archiv)).filter(|a| a.fall == fall_id).collect()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrueferEintrag {
    pub nr: Option<i64>,
    pub zeit: Option<String>,
    pub phase: Option<String>,
    pub wer: Option<String>,
    pub datei: Option<String>,
    pub datei_sha256: Option<String>,
    pub prev_hash: Option<String>,
    pub hash: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PrueferSicht {
    pub id: String,
    pub eintraege: Vec<PrueferEintrag>,
    pub kette: Kette,
}

/// Nur Hashes, Zeiten, Rollen und Dateiverweise. Keine Inhalte.
pub fn prueferansicht(ordner: &Path) -> PrueferSicht {
    let s = |e: &Value, k: &str| e.get(k).and_then(|v| v.as_str()).map(String::from);
    let eintraege = eintraege_roh(ordner)
        .iter()
        .map(|e| PrueferEintrag {
            nr: e.get("nr").and_then(|v| v.as_i64()),
            zeit: s(e, "zeit"),
            phase: s(e, "phase"),
            wer: s(e, "wer"),
            datei: s(e, "datei"),
            datei_sha256: s(e, "datei_sha256"),
            prev_hash: s(e, "prev_hash"),
            hash: s(e, "hash"),
        })
        .collect();
    PrueferSicht { id: name(ordner), eintraege, kette: pruefe_kette(&ordner.join("protokoll.jsonl")) }
}

#[derive(Clone, Debug, Default)]
pub struct Simulation {
    pub beschreibung: String,
    pub kette: Kette,
}

pub fn kopiere(von: &Path, nach: &Path) -> std::io::Result<()> {
    fs::create_dir_all(nach)?;
    for e in fs::read_dir(von)? {
        let e = e?;
        if e.path().is_dir() {
            kopiere(&e.path(), &nach.join(e.file_name()))?;
        } else {
            fs::copy(e.path(), nach.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Manipuliert eine KOPIE der Sitzung und rechnet die Kette nach. Das Original bleibt unberührt.
pub fn simulieren(ordner: &Path, nr: usize, art: &str) -> Result<Simulation, String> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let kopie = tmp.path().join(name(ordner));
    kopiere(ordner, &kopie).map_err(|e| e.to_string())?;
    let p = kopie.join("protokoll.jsonl");
    let mut lines: Vec<String> = fs::read_to_string(&p).map_err(|e| e.to_string())?.lines().map(String::from).collect();
    if nr < 1 || nr > lines.len() {
        return Err("Eintrag gibt es nicht.".into());
    }
    let mut e: Value = serde_json::from_str(&lines[nr - 1]).map_err(|e| e.to_string())?;
    let beschreibung = match art {
        "aendern" => {
            let t = e["text"].as_str().unwrap_or("").to_string();
            e["text"] = Value::from(format!("{t} (nachträglich geändert)"));
            lines[nr - 1] = pyjson::py(&e);
            format!("Text von Eintrag {nr} geändert, Hash nicht angepasst")
        }
        "loeschen" => {
            lines.remove(nr - 1);
            format!("Eintrag {nr} gelöscht")
        }
        "datei" => {
            let d = e["datei"].as_str().filter(|s| !s.is_empty()).ok_or("Dieser Eintrag verweist auf keine Datei.")?;
            let f = kopie.join(d);
            let t = fs::read_to_string(&f).map_err(|e| e.to_string())?;
            fs::write(&f, t.replacen("fakt", "fakt ", 1) + " ").map_err(|e| e.to_string())?;
            format!("Datei {d} nachträglich verändert")
        }
        _ => return Err("Unbekannte Manipulation.".into()),
    };
    fs::write(&p, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(Simulation { beschreibung, kette: pruefe_kette(&p) })
}
