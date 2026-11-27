//! Eine Fallprüfung = eine Sitzung mit eigenem Ordner.
//!
//! Ablauf: Auftrag -> Agent liest über Werkzeuge -> Antwort mit Belegen ->
//! Prüfskript -> Analystin entscheidet (zurück an den Agenten, bestätigen,
//! verwerfen, ausschließen) -> Freigabe mit Begründung -> Entwurf + Nachweis.
//!
//! Der Agent läuft in einem eigenen Thread. Während das Modell rechnet, hält er
//! keine Sperre auf der Sitzung; die Oberfläche bleibt flüssig.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agent::{parse_args, prompt_hash, Agent, Aufzeichnung, OllamaZeit, PROMPT_VERSION, SYSTEM_PROMPT};
use crate::archiv::{Archiv, DokMeta, Fall};
use crate::protokoll::{datei_hash, pruefe_kette, Eintrag, Kette, Protokoll};
use crate::pruefung::{self, BelegPruefung, BelegRef, Stelle};
use crate::pyjson;

pub const MAX_RUNDEN: u32 = 3;
pub const MAX_SCHRITTE: usize = 14;
pub const OFFEN: &[&str] = &["neu", "korrigiert", "abgewiesen", "schluss", "abweichung"];

pub fn status_text(s: &str) -> &'static str {
    match s {
        "neu" => "wird geprüft",
        "korrigiert" => "Agent korrigiert",
        "fakt" => "Belegter Fakt",
        "schluss" => "KI-Schlussfolgerung",
        "abgewiesen" => "Beleg abgewiesen",
        "bestaetigt" => "Von Analystin bestätigt",
        "verworfen" => "Verworfen",
        "ausgeschlossen" => "Ausgeschlossen",
        "abweichung" => "Weicht vom Beleg ab",
        _ => "?",
    }
}

/// Umkehrung von `status_text` (für Nachweise aus dem Archiv).
pub fn status_key(text: &str) -> Option<&'static str> {
    if text == "Schlussfolgerung bestätigt" {
        return Some("bestaetigt"); // ältere Nachweise
    }
    ["neu", "korrigiert", "fakt", "schluss", "abgewiesen", "bestaetigt", "verworfen", "ausgeschlossen", "abweichung"]
        .into_iter()
        .find(|k| status_text(k) == text)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Beleg {
    #[serde(default)]
    pub dokument_id: String,
    #[serde(default)]
    pub zitat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verwendet_als: Option<String>,
    #[serde(default)]
    pub dokument: String,
    #[serde(default)]
    pub datei: Option<String>,
    #[serde(default)]
    pub datum: Option<String>,
    #[serde(default)]
    pub dokument_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stelle: Option<Stelle>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ev {
    pub per: Vec<BelegPruefung>,
    pub gruende: Vec<String>,
    pub abweichungen: Vec<String>,
    pub nur_basis: bool,
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Claim {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub typ: String,
    #[serde(default)]
    pub aussage: String,
    #[serde(default)]
    pub belege: Vec<Beleg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basiert_auf: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub herleitung: Option<String>,
    #[serde(default)]
    pub runde: u32,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ev: Option<Ev>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vorher: Option<Box<Claim>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub war: Option<String>,
}

impl Claim {
    pub fn basis(&self) -> &[String] {
        self.basiert_auf.as_deref().unwrap_or(&[])
    }
    pub fn ist_fakt(&self) -> bool {
        self.typ == "fakt"
    }
    /// Ohne Prüf- und Sitzungsfelder, wie in Antwort- und Nachweisdateien.
    pub fn lean(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(json!({}));
        if let Value::Object(m) = &mut v {
            for k in ["ev", "vorher", "status", "runde", "war"] {
                m.shift_remove(k);
            }
        }
        v
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Antwort {
    pub datei: String,
    pub aussagen: Vec<Claim>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Quelle {
    pub dokument_id: String,
    pub dokument: String,
    pub stelle: Stelle,
    pub dokument_sha256: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Punkt {
    pub id: String,
    pub text: String,
    pub typ: String,
    pub quellen: Vec<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Entwurf {
    #[serde(default)]
    pub fall: String,
    #[serde(default)]
    pub titel: String,
    #[serde(default)]
    pub erstellt_nach_freigabe_durch: String,
    #[serde(default)]
    pub hinweis: String,
    #[serde(default)]
    pub punkte: Vec<Punkt>,
    #[serde(default)]
    pub quellen: Vec<Quelle>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Verweigert {
    pub dokument_id: String,
    pub dokument: String,
    pub grund: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FreigabeInfo {
    #[serde(default)]
    pub zeit: String,
    #[serde(default)]
    pub begruendung: String,
    #[serde(default)]
    pub uebernommen: Vec<String>,
    #[serde(default)]
    pub nicht_uebernommen: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Nachweis {
    #[serde(default)]
    pub fall: String,
    #[serde(default)]
    pub sitzung: String,
    #[serde(default)]
    pub auftrag: String,
    #[serde(default)]
    pub analystin: String,
    #[serde(default)]
    pub modell: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub aufzeichnung: Option<String>,
    #[serde(default)]
    pub prompt_version: String,
    #[serde(default)]
    pub prompt_sha256: String,
    #[serde(default)]
    pub gelesene_dokumente: Vec<DokMeta>,
    #[serde(default)]
    pub verweigerte_zugriffe: Vec<Verweigert>,
    #[serde(default)]
    pub nie_gesehen: Vec<String>,
    /// `status` enthält hier den Klartext ("Belegter Fakt" …)
    #[serde(default)]
    pub aussagen: Vec<Claim>,
    #[serde(default)]
    pub abgewiesen: Vec<Claim>,
    #[serde(default)]
    pub freigabe: FreigabeInfo,
    #[serde(default)]
    pub protokoll_kopf_vor_freigabe: String,
}

#[derive(Clone, Debug, Default)]
pub struct Ergebnis {
    pub entwurf: Entwurf,
    pub used: Vec<String>,
    pub out: Vec<String>,
}

/// Messwert je Modellaufruf (für die Laufzeitmessung).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Schrittzeit {
    pub runde: u32,
    pub werkzeug: String,
    pub sekunden: f64,
    pub ollama: Option<OllamaZeit>,
}

pub struct Sitzung {
    pub id: String,
    pub dir: PathBuf,
    pub archiv: Arc<RwLock<Archiv>>,
    pub fall: Fall,
    pub frage: String,
    pub analystin: String,
    pub prot: Protokoll,
    pub fallakte: Vec<String>,
    /// Reihenfolge wie beim Zugriff
    pub zugriff: Vec<(String, String)>,
    pub gelesen: BTreeSet<String>,
    pub runde: u32,
    pub claims: Vec<Claim>,
    pub antworten: BTreeMap<u32, Antwort>,
    messages: Vec<Value>,
    pub busy: bool,
    pub abgeschlossen: bool,
    pub denkt: Option<(String, Instant)>,
    pub fehler: Option<String>,
    pub ergebnis: Option<Ergebnis>,
    pub nachweis: Option<Nachweis>,
    nr: u32,
    pub agent_art: String,
    pub agent_model: String,
    pub agent_bezeichnung: String,
    pub quelle: Option<Aufzeichnung>,
    pub zeiten: Vec<Schrittzeit>,
    agent: Arc<Mutex<Box<dyn Agent>>>,
}

pub type SitzungRef = Arc<Mutex<Sitzung>>;

fn lock(s: &SitzungRef) -> std::sync::MutexGuard<'_, Sitzung> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sitzung {
    pub fn neu(
        root: &std::path::Path,
        archiv: Arc<RwLock<Archiv>>,
        agent: Box<dyn Agent>,
        quelle: Option<Aufzeichnung>,
        fall: Fall,
        frage: &str,
        analystin: &str,
    ) -> Result<SitzungRef, String> {
        let basis = format!("S-{}", chrono::Local::now().format("%Y-%m-%d-%H%M%S"));
        let mut dir = root.join(&basis);
        let mut n = 1;
        while dir.exists() {
            n += 1;
            dir = root.join(format!("{basis}-{n}"));
        }
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let id = dir.file_name().unwrap().to_string_lossy().to_string();
        let s = Sitzung {
            id,
            prot: Protokoll::neu(dir.join("protokoll.jsonl")),
            dir,
            archiv,
            fallakte: fall.fallakte.clone(),
            fall,
            frage: frage.trim().to_string(),
            analystin: analystin.to_string(),
            zugriff: Vec::new(),
            gelesen: BTreeSet::new(),
            runde: 0,
            claims: Vec::new(),
            antworten: BTreeMap::new(),
            messages: vec![json!({"role": "system", "content": SYSTEM_PROMPT})],
            busy: false,
            abgeschlossen: false,
            denkt: None,
            fehler: None,
            ergebnis: None,
            nachweis: None,
            nr: 0,
            agent_art: agent.art().to_string(),
            agent_model: agent.model(),
            agent_bezeichnung: agent.bezeichnung(),
            quelle,
            zeiten: Vec::new(),
            agent: Arc::new(Mutex::new(agent)),
        };
        Ok(Arc::new(Mutex::new(s)))
    }

    // ---------- Dateien im Sitzungsordner ----------
    fn ablegen(&mut self, name: &str, obj: &Value) -> (String, String) {
        self.nr += 1;
        let fname = format!("{:02}_{name}.json", self.nr);
        let path = self.dir.join(&fname);
        let _ = fs::write(&path, serde_json::to_string_pretty(obj).unwrap_or_default());
        let h = datei_hash(&path).unwrap_or_default();
        (fname, h)
    }

    #[allow(clippy::too_many_arguments)]
    fn log(&mut self, phase: &str, wer: &str, text: &str, sub: Option<String>, chip: Option<[&str; 2]>, link: Option<String>, datei: Option<&(String, String)>, extra: Vec<(&str, Value)>) {
        let mut x: Vec<(&str, Value)> = vec![
            ("sub", sub.map(Value::from).unwrap_or(Value::Null)),
            ("chip", chip.map(|c| json!([c[0], c[1]])).unwrap_or(Value::Null)),
            ("link", link.map(Value::from).unwrap_or(Value::Null)),
        ];
        if let Some((d, h)) = datei {
            x.push(("datei", Value::from(d.clone())));
            x.push(("datei_sha256", Value::from(h.clone())));
        }
        x.extend(extra);
        self.prot.add(phase, wer, text, x);
    }

    fn denke(&mut self, text: Option<&str>) {
        self.denkt = text.map(|t| (t.to_string(), Instant::now()));
    }

    pub fn log_eintraege(&self) -> &[Eintrag] {
        &self.prot.entries
    }

    fn frei(&self) -> Result<(), String> {
        if self.busy {
            return Err("Der Agent arbeitet noch.".into());
        }
        if self.abgeschlossen {
            return Err("Die Sitzung ist abgeschlossen.".into());
        }
        Ok(())
    }

    /// Letzter Eintrag der Kette; danach ist die Sitzung gesperrt.
    pub fn abschliessen(&mut self, grund: &str) -> Result<(), String> {
        self.frei()?;
        crate::tresor::abschliessen(&mut self.prot, &self.dir, grund)?;
        self.abgeschlossen = true;
        Ok(())
    }

    pub fn kette(&self) -> Kette {
        pruefe_kette(&self.prot.path)
    }

    pub fn ordner_text(&self) -> String {
        format!("sitzungen/{}/", self.id)
    }

    pub fn wiedergabe_naechste(&self) -> Option<Vec<String>> {
        self.quelle.as_ref().and_then(|q| q.zurueck.get(&(self.runde + 1)).cloned())
    }

    fn claim_idx(&self, cid: &str) -> Result<usize, String> {
        self.claims.iter().position(|c| c.id == cid).ok_or_else(|| format!("Aussage {cid} gibt es nicht."))
    }

    // ---------- Agent-Schleife ----------
    /// Aussagen, die der Agent in einer Korrekturrunde nicht geliefert hat, bekommen ihren alten Status zurück.
    fn zuruecksetzen(&mut self) -> Vec<String> {
        let mut ids = vec![];
        for c in &mut self.claims {
            if c.status == "korrigiert" {
                c.status = c.war.take().unwrap_or_else(|| "abgewiesen".into());
                ids.push(c.id.clone());
            }
        }
        ids
    }

    fn liste(&mut self) -> String {
        self.denke(Some("Agent sieht sich die Dokumente an"));
        self.log("zugriff", "Agent", "fragt die Dokumentliste ab", Some("nur Titel und Datum, kein Inhalt".into()), None, None, None, vec![]);
        let a = self.archiv.read().unwrap();
        let rows: Vec<String> = self
            .fall
            .katalog
            .iter()
            .filter_map(|d| a.get(d))
            .map(|d| {
                format!(
                    "{{\"dokument_id\": {}, \"titel\": {}, \"datum\": {}}}",
                    pyjson::string(&d.id),
                    pyjson::string(&d.titel),
                    pyjson::string(&d.datum)
                )
            })
            .collect();
        format!("[{}]", rows.join(", "))
    }

    fn lies(&mut self, doc_id: &str) -> String {
        let doc = self.archiv.read().unwrap().get(doc_id).cloned();
        let Some(doc) = doc else {
            self.log("zugriff", "Agent", &format!("will „{doc_id}“ lesen"), Some("Dokument existiert nicht".into()), Some(["bad", "verweigert"]), None, None, vec![]);
            return format!("Fehler: Ein Dokument '{doc_id}' gibt es nicht.");
        };
        if !self.fallakte.contains(&doc.id) {
            self.setze_zugriff(doc_id, "verweigert");
            self.log(
                "zugriff",
                "Agent",
                &format!("will „{}“ lesen", doc.titel),
                Some("Dokument liegt nicht in der Fallakte".into()),
                Some(["bad", "verweigert"]),
                None,
                None,
                vec![("dokument", Value::from(doc_id))],
            );
            return "Zugriff verweigert: Dieses Dokument ist für diesen Fall nicht freigegeben.".into();
        }
        self.denke(Some(&format!("Agent liest {}", doc.titel)));
        let erneut = self.gelesen.contains(doc_id);
        self.setze_zugriff(doc_id, "gelesen");
        self.gelesen.insert(doc_id.to_string());
        let sub = format!("{}SHA-256 {}…", if erneut { "erneut gelesen · " } else { "" }, &doc.sha256[..16]);
        self.log(
            "zugriff",
            "Agent",
            &format!("liest „{}“", doc.titel),
            Some(sub),
            Some(["ok", "gelesen"]),
            None,
            None,
            vec![("dokument", Value::from(doc_id)), ("dokument_sha256", Value::from(doc.sha256.clone()))],
        );
        format!("dokument_id: {doc_id}\ntitel: {}\ndatum: {}\n--- Text ---\n{}", doc.titel, doc.datum, doc.text)
    }

    fn setze_zugriff(&mut self, doc: &str, wie: &str) {
        if let Some(e) = self.zugriff.iter_mut().find(|(d, _)| d == doc) {
            e.1 = wie.into();
        } else {
            self.zugriff.push((doc.into(), wie.into()));
        }
    }

    pub fn zugriff_von(&self, doc: &str) -> Option<&str> {
        self.zugriff.iter().find(|(d, _)| d == doc).map(|(_, w)| w.as_str())
    }

    // ---------- Antwort übernehmen und prüfen ----------
    fn saeubern(&self, a: &Value, i: usize) -> Claim {
        let typ = pyjson::py_str(a.get("typ"), "fakt").to_lowercase();
        let typ = if typ.starts_with("fakt") { "fakt" } else { "schlussfolgerung" };
        let mut roh: Vec<Value> = Vec::new();
        for b in a.get("belege").and_then(|b| b.as_array()).cloned().unwrap_or_default() {
            let Value::Object(_) = &b else { continue };
            // Mehrzeilige Zitate werden in Einzelbelege zerlegt: jede Zeile wird für sich geprüft,
            // so fällt eine einzelne falsche Zeile auf, ohne die richtigen zu verdecken.
            let zitat = pyjson::py_str(b.get("zitat"), "");
            let mut zeilen: Vec<String> =
                zitat.split('\n').map(|z| z.trim_matches(crate::archiv::py_space).to_string()).filter(|z| !z.is_empty()).collect();
            if zeilen.is_empty() {
                zeilen.push(String::new());
            }
            for z in zeilen {
                let mut x = b.clone();
                x["zitat"] = Value::from(z);
                roh.push(x);
            }
        }
        let arch = self.archiv.read().unwrap();
        let belege = roh
            .iter()
            .map(|b| {
                let did = pyjson::py_str(b.get("dokument_id"), "");
                let doc = arch.get(&did);
                Beleg {
                    dokument_id: did.clone(),
                    zitat: pyjson::py_str(b.get("zitat"), ""),
                    verwendet_als: if pyjson::truthy(b.get("verwendet_als")) { Some(pyjson::py_str(b.get("verwendet_als"), "")) } else { None },
                    dokument: doc.map(|d| d.titel.clone()).unwrap_or(did.clone()),
                    datei: doc.map(|d| d.datei.clone()),
                    datum: doc.map(|d| d.datum.clone()),
                    dokument_sha256: doc.map(|d| d.sha256.clone()),
                    stelle: None,
                }
            })
            .collect();
        let id = if pyjson::truthy(a.get("id")) { pyjson::py_str(a.get("id"), "") } else { format!("A{}", i + 1) };
        let mut c = Claim { id, typ: typ.into(), aussage: pyjson::py_str(a.get("aussage"), ""), belege, ..Default::default() };
        if typ == "schlussfolgerung" {
            c.basiert_auf = Some(match a.get("basiert_auf") {
                Some(Value::Array(x)) => x.iter().map(|v| pyjson::py_str(Some(v), "")).collect(),
                Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
                _ => vec![],
            });
            c.herleitung = Some(pyjson::py_str(a.get("herleitung"), ""));
        }
        c
    }

    fn bewerte(&self, idx: usize) -> (Ev, Vec<Option<Stelle>>) {
        let c = &self.claims[idx];
        let arch = self.archiv.read().unwrap();
        let per: Vec<BelegPruefung> =
            c.belege.iter().map(|b| pruefung::pruefe_beleg(&b.dokument_id, &b.zitat, &arch, &self.fallakte, &self.gelesen)).collect();
        let stellen: Vec<Option<Stelle>> = per.iter().map(|p| p.stelle).collect();
        let mut gruende: Vec<String> =
            per.iter().enumerate().filter_map(|(i, p)| p.grund.as_ref().map(|g| format!("Beleg {}: {g}", i + 1))).collect();
        let mut nur_basis = gruende.is_empty();
        if c.ist_fakt() {
            if per.is_empty() {
                gruende.push("Kein Beleg angegeben".into());
                nur_basis = false;
            }
        } else {
            let basis = c.basis();
            if basis.is_empty() {
                gruende.push("Schlussfolgerung nennt keine Grundlage".into());
                nur_basis = false;
            }
            for bid in basis {
                let bc = self.claims.iter().find(|x| &x.id == bid);
                let ok = bc.is_some_and(|b| b.status == "fakt" || (b.ist_fakt() && b.status == "bestaetigt"));
                if !ok {
                    gruende.push(format!("Grundlage {bid} ist kein belegter Fakt"));
                }
            }
        }
        let mut status = if !gruende.is_empty() { "abgewiesen" } else if c.ist_fakt() { "fakt" } else { "schluss" }.to_string();
        let mut abweichungen = vec![];
        if status == "fakt" {
            // Zitat steht im Original – aber sagt die Aussage auch dasselbe?
            let refs: Vec<BelegRef> = c.belege.iter().map(|b| BelegRef { dokument_id: &b.dokument_id, zitat: &b.zitat }).collect();
            abweichungen = pruefung::abgleich(&c.aussage, &refs, &arch, &self.fallakte);
            if !abweichungen.is_empty() {
                status = "abweichung".into();
            }
        }
        let nb = nur_basis && !gruende.is_empty();
        (Ev { per, gruende, abweichungen, nur_basis: nb, status }, stellen)
    }

    fn bewerte_setzen(&mut self, idx: usize) {
        let (ev, stellen) = self.bewerte(idx);
        let c = &mut self.claims[idx];
        for (b, s) in c.belege.iter_mut().zip(stellen) {
            b.stelle = s;
        }
        c.status = ev.status.clone();
        c.ev = Some(ev);
    }

    /// Schlussfolgerungen, die nur an ihrer Grundlage scheiterten, nach Änderungen neu bewerten.
    fn abhaengige_neu(&mut self, schon: &[usize]) -> Vec<usize> {
        let mut neu = vec![];
        for i in 0..self.claims.len() {
            let c = &self.claims[i];
            if c.status == "abgewiesen" && c.ev.as_ref().is_some_and(|e| e.nur_basis) && !schon.contains(&i) {
                self.bewerte_setzen(i);
                if self.claims[i].status != "abgewiesen" {
                    neu.push(i);
                }
            }
        }
        neu
    }

    fn antwort(&mut self, final_: &Value, nur_ids: Option<&[String]>) -> Result<(), String> {
        let roh = final_.get("aussagen").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        if roh.is_empty() {
            return Err("Agent hat keine Aussagen geliefert.".into());
        }
        let mut aussagen: Vec<Claim> = roh.iter().enumerate().map(|(i, a)| self.saeubern(a, i)).collect();
        if let Some(ids) = nur_ids {
            let mut passend: Vec<Claim> = vec![];
            for a in &aussagen {
                if ids.contains(&a.id) && !passend.iter().any(|p| p.id == a.id) {
                    passend.push(a.clone());
                }
            }
            if passend.is_empty() && ids.len() == 1 {
                // Agent hat die ID verändert: einzelne Antwort zuordnen
                aussagen[0].id = ids[0].clone();
                passend.push(aussagen[0].clone());
            }
            if passend.is_empty() {
                return Err("Agent hat keine der zurückgegebenen Aussagen neu geliefert.".into());
            }
            aussagen = passend;
        }
        let datei = self.ablegen(
            &format!("antwort_runde{}", self.runde),
            &json!({"fall": self.fall.id, "runde": self.runde, "modell": self.agent_model,
                    "aussagen": aussagen.iter().map(|a| a.lean()).collect::<Vec<_>>()}),
        );
        self.antworten.insert(self.runde, Antwort { datei: datei.0.clone(), aussagen: aussagen.clone() });
        let mut fehlend = vec![];
        if nur_ids.is_some() {
            for a in &aussagen {
                let Some(pos) = self.claims.iter().position(|c| c.id == a.id) else { continue };
                let alt = self.claims[pos].clone();
                let mut vorher = alt.clone();
                vorher.vorher = None;
                vorher.war = None;
                vorher.status = alt.war.clone().unwrap_or_else(|| "abgewiesen".into());
                let mut neu = a.clone();
                neu.runde = self.runde;
                neu.status = "neu".into();
                neu.vorher = Some(Box::new(vorher));
                self.claims[pos] = neu;
            }
            fehlend = self.zuruecksetzen();
        } else {
            self.claims = aussagen
                .iter()
                .map(|a| {
                    let mut c = a.clone();
                    c.runde = self.runde;
                    c.status = "neu".into();
                    c
                })
                .collect();
        }
        let n = aussagen.len();
        let ids_text = aussagen.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", ");
        let mut text = if nur_ids.is_some() {
            format!("liefert {ids_text} neu")
        } else {
            format!("liefert {n} Aussage{} mit Belegen", if n != 1 { "n" } else { "" })
        };
        if !fehlend.is_empty() {
            text.push_str(&format!(" (nicht geliefert: {})", fehlend.join(", ")));
        }
        let sub = format!("Runde {}, gespeichert als {}", self.runde, datei.0);
        self.log("pruefung", "Agent", &text, Some(sub), None, Some(format!("antwort:{}", self.runde)), Some(&datei), vec![]);
        self.pruefen();
        Ok(())
    }

    fn pruefen(&mut self) {
        let offen: Vec<usize> = (0..self.claims.len()).filter(|&i| self.claims[i].status == "neu").collect();
        let mut reihenfolge: Vec<usize> = offen.iter().copied().filter(|&i| self.claims[i].ist_fakt()).collect();
        reihenfolge.extend(offen.iter().copied().filter(|&i| !self.claims[i].ist_fakt()));
        for &i in &reihenfolge.clone() {
            self.bewerte_setzen(i);
        }
        let mehr = self.abhaengige_neu(&reihenfolge);
        reihenfolge.extend(mehr);
        let r: Vec<&Claim> = reihenfolge.iter().map(|&i| &self.claims[i]).collect();
        let ok: Vec<String> = r.iter().filter(|c| c.status != "abgewiesen" && c.status != "abweichung").map(|c| c.id.clone()).collect();
        let bad: Vec<String> = r.iter().filter(|c| c.status == "abgewiesen").map(|c| c.id.clone()).collect();
        let abw: Vec<String> = r.iter().filter(|c| c.status == "abweichung").map(|c| c.id.clone()).collect();
        let datei_inhalt: Vec<Value> = r
            .iter()
            .map(|c| {
                let ev = c.ev.clone().unwrap_or_default();
                json!({"id": c.id, "status": status_text(&c.status), "gruende": ev.gruende, "abweichungen": ev.abweichungen,
                       "belege": c.belege.iter().zip(ev.per.iter()).map(|(b, p)| json!({
                           "dokument_id": b.dokument_id, "stelle": b.stelle, "in_fallakte": p.ok[0],
                           "zitat_woertlich": p.ok[1], "vom_agenten_gelesen": p.ok[2]})).collect::<Vec<_>>()})
            })
            .collect();
        let mut gruende: BTreeSet<String> = BTreeSet::new();
        for c in &r {
            let ev = c.ev.clone().unwrap_or_default();
            for g in &ev.gruende {
                gruende.insert(g.split_once(": ").map(|(_, b)| b.to_string()).unwrap_or(g.clone()));
            }
            for a in &ev.abweichungen {
                let x = a.split(" (").next().unwrap_or("");
                gruende.insert(x.split(':').next().unwrap_or("").to_string());
            }
        }
        let datei = self.ablegen(&format!("pruefung_runde{}", self.runde), &Value::Array(datei_inhalt));
        let mut teile = vec![];
        if !ok.is_empty() {
            teile.push(format!("{} bestanden", ok.join(", ")));
        }
        if !bad.is_empty() {
            teile.push(format!("{} abgewiesen", bad.join(", ")));
        }
        if !abw.is_empty() {
            teile.push(format!("{}{}", abw.join(", "), if abw.len() == 1 { " weicht vom Beleg ab" } else { " weichen vom Beleg ab" }));
        }
        let sub = if gruende.is_empty() {
            "alle Belege stehen wörtlich im Original und passen zur Aussage".to_string()
        } else {
            gruende.into_iter().collect::<Vec<_>>().join("; ")
        };
        let n_bad = format!("{} abgewiesen", bad.len());
        let n_abw = format!("{} zu prüfen", abw.len());
        let chip = if !bad.is_empty() { ["bad", n_bad.as_str()] } else if !abw.is_empty() { ["warn", n_abw.as_str()] } else { ["ok", "bestanden"] };
        let text = format!("prüft Runde {}: {}", self.runde, teile.join(" · "));
        self.log("pruefung", "Prüfskript", &text, Some(sub), Some(chip), None, Some(&datei), vec![]);
    }

    // ---------- Entscheidungen der Analystin ----------
    pub fn entscheiden(&mut self, claim_id: &str, wie: &str) -> Result<(), String> {
        self.frei()?;
        let i = self.claim_idx(claim_id)?;
        let st = self.claims[i].status.clone();
        let erlaubt: &[&str] = match st.as_str() {
            "schluss" => &["bestaetigt", "verworfen"],
            "abgewiesen" | "verworfen" => &["ausgeschlossen"],
            "abweichung" => &["bestaetigt", "ausgeschlossen"],
            _ => &[],
        };
        if !erlaubt.contains(&wie) {
            return Err(format!("{claim_id}: Entscheidung „{wie}“ ist im Status „{}“ nicht möglich.", status_text(&st)));
        }
        self.claims[i].status = wie.into();
        let folgen = if self.claims[i].ist_fakt() { self.abhaengige_neu(&[]) } else { vec![] };
        let verb = match wie {
            "bestaetigt" => "bestätigt",
            "verworfen" => "verwirft",
            _ => "schließt aus",
        };
        let mut sub = if wie == "bestaetigt" { Some("nach Prüfung der Grundlagen im Original".to_string()) } else { None };
        if st == "abweichung" && wie == "bestaetigt" {
            sub = Some("trotz Abweichung zwischen Aussage und Beleg, nach eigener Prüfung am Original".into());
        }
        self.log("freigabe", "Analystin", &format!("{verb} {claim_id}"), sub, None, None, None, vec![]);
        if !folgen.is_empty() {
            let ids = folgen.iter().map(|&i| self.claims[i].id.clone()).collect::<Vec<_>>().join(", ");
            self.log(
                "pruefung",
                "Prüfskript",
                &format!("bewertet {ids} neu"),
                Some(format!("Grundlage {claim_id} ist jetzt bestätigt")),
                Some(["ok", "neu bewertet"]),
                None,
                None,
                vec![],
            );
        }
        Ok(())
    }

    pub fn freigeben(&mut self, begruendung: &str) -> Result<(), String> {
        self.frei()?;
        if self.ergebnis.is_some() {
            return Err("Bereits freigegeben.".into());
        }
        let offen: Vec<&str> = self.claims.iter().filter(|c| OFFEN.contains(&c.status.as_str())).map(|c| c.id.as_str()).collect();
        if !offen.is_empty() {
            return Err(format!("Noch offen: {}", offen.join(", ")));
        }
        if begruendung.trim().chars().count() < 20 {
            return Err("Begründung zu kurz (mindestens 20 Zeichen).".into());
        }
        let used: Vec<Claim> = self.claims.iter().filter(|c| c.status == "fakt" || c.status == "bestaetigt").cloned().collect();
        if used.is_empty() {
            return Err("Keine Aussage freigegeben.".into());
        }
        let out: Vec<Claim> = self.claims.iter().filter(|c| !used.iter().any(|u| u.id == c.id)).cloned().collect();
        let ids = |v: &[Claim]| v.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let mut sub = format!("übernommen: {}", ids(&used).join(", "));
        if !out.is_empty() {
            sub.push_str(&format!(" · nicht übernommen: {}", ids(&out).join(", ")));
        }
        self.log("freigabe", "Analystin", "gibt frei mit Begründung", Some(sub), None, None, None, vec![]);
        let entwurf = self.entwurf(&used);
        let datei = self.ablegen("entwurf_verdachtsmeldung", &serde_json::to_value(&entwurf).unwrap());
        self.log("freigabe", "Harness", "erstellt den Entwurf der Verdachtsmeldung", Some("nur mit freigegebenen Aussagen".into()), None, None, Some(&datei), vec![]);
        let nachweis = self.nachweis_bauen(begruendung, &used, &out);
        let datei = self.ablegen("nachweisdokument", &serde_json::to_value(&nachweis).unwrap());
        self.log("freigabe", "Harness", "legt das Nachweisdokument ab", Some(datei.0.clone()), None, Some("nachweis".into()), Some(&datei), vec![]);
        self.nachweis = Some(nachweis);
        self.ergebnis = Some(Ergebnis { entwurf, used: ids(&used), out: ids(&out) });
        Ok(())
    }

    fn refs(&self, c: &Claim) -> Vec<Beleg> {
        if !c.belege.is_empty() {
            return c.belege.iter().filter(|b| b.stelle.is_some()).cloned().collect();
        }
        let mut out = vec![];
        for bid in c.basis() {
            for x in self.claims.iter().filter(|x| &x.id == bid) {
                out.extend(x.belege.iter().filter(|b| b.stelle.is_some()).cloned());
            }
        }
        out
    }

    fn entwurf(&self, used: &[Claim]) -> Entwurf {
        let mut quellen: Vec<Quelle> = vec![];
        let mut punkte = vec![];
        for c in used {
            let mut refs = self.refs(c);
            if c.ist_fakt() && refs.len() >= 4 {
                refs = vec![refs[0].clone(), refs[refs.len() - 1].clone()];
            }
            let mut nums = BTreeSet::new();
            for b in refs {
                let st = b.stelle.unwrap();
                let k = match quellen.iter().position(|q| q.dokument_id == b.dokument_id && q.stelle.von == st.von) {
                    Some(k) => k,
                    None => {
                        quellen.push(Quelle { dokument_id: b.dokument_id.clone(), dokument: b.dokument.clone(), stelle: st, dokument_sha256: b.dokument_sha256.clone() });
                        quellen.len() - 1
                    }
                };
                nums.insert(k + 1);
            }
            punkte.push(Punkt { id: c.id.clone(), text: c.aussage.clone(), typ: c.typ.clone(), quellen: nums.into_iter().collect() });
        }
        Entwurf {
            fall: self.fall.id.clone(),
            titel: "Entwurf Verdachtsmeldung".into(),
            erstellt_nach_freigabe_durch: self.analystin.clone(),
            hinweis: "Versand nur durch den Geldwäschebeauftragten.".into(),
            punkte,
            quellen,
        }
    }

    fn nachweis_bauen(&self, begruendung: &str, used: &[Claim], out: &[Claim]) -> Nachweis {
        let arch = self.archiv.read().unwrap();
        let mit = |c: &Claim, status: &str, runde: u32| -> Claim {
            let mut x: Claim = serde_json::from_value(c.lean()).unwrap_or_default();
            x.status = status.into();
            x.runde = runde;
            x
        };
        Nachweis {
            fall: self.fall.id.clone(),
            sitzung: self.id.clone(),
            auftrag: self.frage.clone(),
            analystin: self.analystin.clone(),
            modell: self.agent_model.clone(),
            agent: self.agent_art.clone(),
            aufzeichnung: self.quelle.as_ref().map(|q| q.sitzung.clone()),
            prompt_version: PROMPT_VERSION.into(),
            prompt_sha256: prompt_hash(),
            gelesene_dokumente: self.fallakte.iter().filter(|d| self.gelesen.contains(*d)).map(|d| arch.meta(d)).collect(),
            verweigerte_zugriffe: self
                .zugriff
                .iter()
                .filter(|(_, s)| s == "verweigert")
                .map(|(d, _)| Verweigert {
                    dokument_id: d.clone(),
                    dokument: arch.get(d).map(|x| x.titel.clone()).unwrap_or_default(),
                    grund: "nicht in der Fallakte".into(),
                })
                .collect(),
            nie_gesehen: self.fall.dokumente.iter().filter(|d| !self.gelesen.contains(*d)).cloned().collect(),
            aussagen: self.claims.iter().map(|c| mit(c, status_text(&c.status), c.runde)).collect(),
            abgewiesen: self.claims.iter().filter_map(|c| c.vorher.as_ref().map(|v| mit(v, "Beleg abgewiesen", v.runde))).collect(),
            freigabe: FreigabeInfo {
                zeit: self.prot.entries.last().map(|e| e.zeit.clone()).unwrap_or_default(),
                begruendung: begruendung.trim().into(),
                uebernommen: used.iter().map(|c| c.id.clone()).collect(),
                nicht_uebernommen: out.iter().map(|c| c.id.clone()).collect(),
            },
            protokoll_kopf_vor_freigabe: self.prot.kopf(),
        }
    }
}

/// Sicherer Zugriff auf eine Sitzung (auch wenn ein Thread abgestürzt ist).
pub fn sitzung(s: &SitzungRef) -> std::sync::MutexGuard<'_, Sitzung> {
    lock(s)
}

// ---------- Start und Hintergrund ----------
pub fn starten(sref: &SitzungRef) {
    let erste = {
        let mut s = lock(sref);
        let analystin = s.analystin.clone();
        let rolle = format!("Rolle AML-Analystin, Fall {}", s.fall.id);
        s.log("auftrag", "Analystin", &format!("{analystin} meldet sich an"), Some(rolle), None, None, None, vec![]);
        let auftrag = json!({"fall": s.fall.id, "fall_titel": s.fall.titel, "analystin": analystin, "auftrag": s.frage,
                             "modell": s.agent_model, "agent": s.agent_art,
                             "aufzeichnung": s.quelle.as_ref().map(|q| q.sitzung.clone()),
                             "prompt_version": PROMPT_VERSION, "prompt_sha256": prompt_hash()});
        let datei = s.ablegen("auftrag", &auftrag);
        let frage = s.frage.clone();
        s.log("auftrag", "Analystin", "stellt den Auftrag an den Agenten", Some(format!("„{frage}“")), None, None, Some(&datei), vec![]);
        let gesperrt: Vec<String> = s.fall.dokumente.iter().filter(|d| !s.fallakte.contains(d)).cloned().collect();
        let akte = {
            let a = s.archiv.read().unwrap();
            json!({"freigegeben": s.fallakte.iter().map(|d| a.meta(d)).collect::<Vec<_>>(),
                   "gesperrt": gesperrt.iter().map(|d| json!({"id": d, "grund": s.fall.grund(d)})).collect::<Vec<_>>()})
        };
        let datei = s.ablegen("fallakte", &akte);
        let sub = format!(
            "{} Dokumente freigegeben, {} gesperrt · Modell {}, Prompt {PROMPT_VERSION}",
            s.fallakte.len(),
            gesperrt.len(),
            s.agent_model
        );
        s.log("auftrag", "Harness", "legt die Fallakte an", Some(sub), None, None, Some(&datei), vec![]);
        format!("Fall {}: {}.\nAlarm aus dem Monitoring: {}\n\nAuftrag der Analystin: {}", s.fall.id, s.fall.titel, s.fall.alarm, s.frage)
    };
    im_hintergrund(sref, erste, None);
}

/// Gibt eine oder mehrere Aussagen in EINER Runde an den Agenten zurück.
pub fn zurueck(sref: &SitzungRef, claim_ids: &[String], hinweis: &str) -> Result<(), String> {
    let (nachricht, ids) = {
        let mut s = lock(sref);
        s.frei()?;
        if s.runde >= MAX_RUNDEN {
            return Err(format!("Höchstens {MAX_RUNDEN} Runden. Bitte die Aussage ausschließen."));
        }
        let mut ids: Vec<String> = vec![];
        for c in claim_ids {
            if !ids.contains(c) {
                ids.push(c.clone());
            }
        }
        if ids.is_empty() {
            return Err("Keine Aussage gewählt.".into());
        }
        let mut idx = vec![];
        for cid in &ids {
            let i = s.claim_idx(cid)?;
            let st = s.claims[i].status.as_str();
            if !["abgewiesen", "verworfen", "abweichung"].contains(&st) {
                return Err(format!("{cid}: Nur abgewiesene, abweichende oder verworfene Aussagen gehen zurück an den Agenten."));
            }
            idx.push(i);
        }
        if let Some(q) = &s.quelle {
            let runde = s.runde + 1;
            let Some(erwartet) = q.zurueck.get(&runde) else {
                return Err("Die Aufzeichnung enthält keine weitere Korrekturrunde.".into());
            };
            let a: BTreeSet<&String> = erwartet.iter().collect();
            let b: BTreeSet<&String> = ids.iter().collect();
            if a != b {
                return Err(format!(
                    "In der Aufzeichnung wurde in Runde {runde} {} zurückgegeben. Für eine identische Wiedergabe bitte dieselbe Auswahl treffen.",
                    erwartet.join(", ")
                ));
            }
        }
        for &i in &idx {
            let c = &mut s.claims[i];
            c.war = Some(c.status.clone());
            c.status = "korrigiert".into();
        }
        let mut zeilen: Vec<String> = vec![];
        for &i in &idx {
            let c = &s.claims[i];
            let ev = c.ev.clone().unwrap_or_default();
            match c.war.as_deref() {
                Some("abgewiesen") => {
                    zeilen.push(format!("Das Prüfskript des Harness hat Aussage {} abgewiesen.", c.id));
                    for (k, (b, p)) in c.belege.iter().zip(ev.per.iter()).enumerate() {
                        if let Some(g) = &p.grund {
                            zeilen.push(format!("- Beleg {} ({}): Zitat „{}“ – {g}.", k + 1, b.dokument_id, b.zitat));
                            if let Some(a) = &p.aehnlich {
                                zeilen.push(format!("  Ähnlichste Stelle im Original: „{}“", a.text));
                            }
                        }
                    }
                    let ok = ev.per.iter().filter(|p| p.grund.is_none()).count();
                    if ok > 0 {
                        zeilen.push(format!("  Die übrigen {ok} Belege von {} sind korrekt und können unverändert bleiben.", c.id));
                    }
                    zeilen.extend(ev.gruende.iter().filter(|g| !g.starts_with("Beleg ")).map(|g| format!("- {g}")));
                }
                Some("abweichung") => {
                    zeilen.push(format!("Die Zitate von {} stehen wörtlich im Original, aber die Aussage passt nicht zu ihnen:", c.id));
                    zeilen.extend(ev.abweichungen.iter().map(|a| format!("- {a}")));
                    zeilen.push(format!(
                        "  Formuliere {} so, dass sie genau wiedergibt, was in den zitierten Stellen steht, oder belege sie mit Stellen aus dem Dokument, das die Aussage nennt.",
                        c.id
                    ));
                }
                _ => zeilen.push(format!("Die Analystin hat die Schlussfolgerung {} verworfen.", c.id)),
            }
        }
        let h = hinweis.trim();
        if !h.is_empty() {
            zeilen.push(format!("Hinweis der Analystin: {h}"));
        }
        let liste = ids.join(", ");
        zeilen.push(format!(
            "Korrigiere nur {liste}. Lies Dokumente bei Bedarf erneut, kopiere Zitate exakt (eine Zeile je Beleg) und gib über antwort_abgeben genau diese Aussagen ({liste}, gleiche IDs) ab. Eine Schlussfolgerung braucht basiert_auf mit IDs belegter Fakten. Lässt sich eine Aussage so nicht belegen, formuliere sie so, dass sie dem Original entspricht."
        ));
        let alle_abgewiesen = idx.iter().all(|&i| s.claims[i].war.as_deref() == Some("abgewiesen"));
        let mut sub = format!("Runde {} von höchstens {MAX_RUNDEN}", s.runde + 1);
        if !h.is_empty() {
            sub.push_str(&format!(" · Hinweis: {h}"));
        }
        s.log("pruefung", if alle_abgewiesen { "Harness" } else { "Analystin" }, &format!("gibt {liste} an den Agenten zurück"), Some(sub), None, None, None, vec![]);
        (zeilen.join("\n"), ids)
    };
    im_hintergrund(sref, nachricht, Some(ids));
    Ok(())
}

fn im_hintergrund(sref: &SitzungRef, nachricht: String, nur_ids: Option<Vec<String>>) {
    {
        let mut s = lock(sref);
        s.busy = true;
        s.fehler = None;
        s.denke(Some("Agent denkt nach"));
    }
    let sref = sref.clone();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runde(&sref, &nachricht, nur_ids.as_deref())))
            .unwrap_or_else(|_| Err("Interner Fehler im Harness".into()));
        let mut s = lock(&sref);
        if let Err(e) = r {
            s.fehler = Some(e.clone());
            s.zuruecksetzen(); // nichts bleibt in „Agent korrigiert“ hängen
            let kurz: String = e.chars().take(300).collect();
            s.log("pruefung", "Harness", "Agent-Aufruf fehlgeschlagen", Some(kurz), Some(["bad", "Fehler"]), None, None, vec![]);
        }
        s.denke(None);
        s.busy = false;
    });
}

fn runde(sref: &SitzungRef, nachricht: &str, nur_ids: Option<&[String]>) -> Result<(), String> {
    let agent = {
        let mut s = lock(sref);
        s.runde += 1;
        let r = s.runde;
        s.agent.lock().unwrap_or_else(|e| e.into_inner()).neue_runde(r);
        s.messages.push(json!({"role": "user", "content": nachricht}));
        s.agent.clone()
    };
    for _ in 0..MAX_SCHRITTE {
        let msgs = lock(sref).messages.clone();
        let t0 = Instant::now();
        // Modellaufruf ohne Sperre auf der Sitzung: Oberfläche bleibt bedienbar
        let (msg, zeit) = {
            let mut a = agent.lock().unwrap_or_else(|e| e.into_inner());
            let m = a.chat(&msgs)?;
            (m, ollama_zeit(a.as_mut()))
        };
        let mut s = lock(sref);
        s.messages.push(msg.clone());
        let runde = s.runde;
        let mut zeile = serde_json::Map::new();
        zeile.insert("runde".into(), json!(runde));
        if let Value::Object(m) = &msg {
            for (k, v) in m {
                zeile.insert(k.clone(), v.clone());
            }
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(s.dir.join("agent_rohausgaben.jsonl")) {
            let _ = writeln!(f, "{}", pyjson::py(&Value::Object(zeile)));
        }
        let calls = msg.get("tool_calls").and_then(|c| c.as_array()).cloned().unwrap_or_default();
        s.zeiten.push(Schrittzeit {
            runde,
            werkzeug: calls.first().and_then(|c| c["function"]["name"].as_str()).unwrap_or("(keins)").into(),
            sekunden: t0.elapsed().as_secs_f64(),
            ollama: zeit,
        });
        if calls.is_empty() {
            let c = msg["content"].as_str().unwrap_or("");
            let sub: String = if c.is_empty() { "(leer)".into() } else { c.chars().take(200).collect() };
            s.log("zugriff", "Agent", "antwortet ohne Werkzeugaufruf", Some(sub), Some(["bad", "ungültig"]), None, None, vec![]);
            s.messages.push(json!({"role": "user", "content": "Bitte nutze die Werkzeuge und gib über antwort_abgeben ab."}));
            continue;
        }
        let mut final_: Option<Value> = None;
        for c in calls {
            let name = c["function"]["name"].as_str().unwrap_or("").to_string();
            let args = parse_args(&c["function"]["arguments"]);
            let res = match name.as_str() {
                "liste_dokumente" => s.liste(),
                "lies_dokument" => {
                    let d = pyjson::py_str(args.get("dokument_id"), "");
                    s.lies(&d)
                }
                "antwort_abgeben" if !pyjson::truthy(args.get("aussagen")) => {
                    s.log("zugriff", "Agent", "gibt eine leere Antwort ab", Some("Harness fordert Aussagen an".into()), Some(["bad", "ungültig"]), None, None, vec![]);
                    "Fehler: Die Antwort enthält keine Aussagen. Gib mindestens eine belegte Aussage ab.".into()
                }
                "antwort_abgeben" => {
                    final_ = Some(args.clone());
                    "Antwort entgegengenommen. Der Harness prüft jetzt jeden Beleg am Original.".into()
                }
                _ => format!("Unbekanntes Werkzeug '{name}'."),
            };
            s.messages.push(json!({"role": "tool", "name": name, "tool_call_id": c["id"], "content": res}));
        }
        if let Some(f) = final_ {
            s.messages.push(json!({"role": "assistant", "content": "Antwort abgegeben."}));
            s.denke(Some("Prüfskript läuft"));
            return s.antwort(&f, nur_ids);
        }
        s.denke(Some("Agent denkt nach"));
    }
    Err(format!("Agent hat nach {MAX_SCHRITTE} Schritten keine Antwort abgegeben."))
}

fn ollama_zeit(a: &mut dyn Agent) -> Option<OllamaZeit> {
    a.letzte_zeit()
}
