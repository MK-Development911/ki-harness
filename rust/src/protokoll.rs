//! Nachweisprotokoll als Hash-Kette (JSON Lines), kompatibel zur Python-Version.
//!
//! Jeder Eintrag enthält den Hash seines Vorgängers. Wird ein Eintrag geändert,
//! gelöscht oder eingefügt, bricht die Kette an dieser Stelle. Dateien, auf die
//! ein Eintrag verweist, sind über ihren SHA-256 mit der Kette verbunden.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::archiv::sha256_hex;
use crate::pyjson;

pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub fn jetzt() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3f+00:00").to_string()
}

/// SHA-256 über den Eintrag ohne `hash`, Schlüssel sortiert, kompakt (wie Python `sort_keys=True`).
pub fn eintrag_hash(e: &Map<String, Value>) -> String {
    let mut body = e.clone();
    body.remove("hash");
    sha256_hex(pyjson::dumps(&Value::Object(body), true, true).as_bytes())
}

pub fn datei_hash(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|b| sha256_hex(&b))
}

/// Ein Protokolleintrag für die Anzeige. Unbekannte Felder bleiben in `rest`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Eintrag {
    #[serde(default)]
    pub nr: i64,
    #[serde(default)]
    pub zeit: String,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub wer: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datei: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datei_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dokument: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dokument_sha256: Option<String>,
    #[serde(default)]
    pub prev_hash: String,
    #[serde(default)]
    pub hash: String,
}

impl Eintrag {
    pub fn aus_value(v: &Value) -> Eintrag {
        serde_json::from_value(v.clone()).unwrap_or_else(|_| Eintrag { text: "(unlesbarer Eintrag)".into(), ..Default::default() })
    }
}

pub struct Protokoll {
    pub path: PathBuf,
    pub entries: Vec<Eintrag>,
    /// Meldet jedes neue Kettenende an die Verankerung.
    pub melder: Option<std::sync::mpsc::Sender<(i64, String)>>,
}

impl Protokoll {
    pub fn neu(path: PathBuf) -> Self {
        Protokoll { path, entries: Vec::new(), melder: None }
    }

    /// Setzt eine vorhandene Kette fort (z. B. um eine alte Sitzung abzuschließen).
    pub fn oeffnen(path: PathBuf) -> Result<Self, String> {
        let k = pruefe_kette(&path);
        if !k.ok {
            return Err(format!("Hash-Kette ist nicht intakt: {}", k.fehler.join("; ")));
        }
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let entries = raw.lines().map(|l| serde_json::from_str::<Value>(l).map(|v| Eintrag::aus_value(&v))).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        Ok(Protokoll { path, entries, melder: None })
    }

    /// `extra`: zusätzliche Felder; `Value::Null` wird weggelassen (wie `None` in Python).
    pub fn add(&mut self, phase: &str, wer: &str, text: &str, extra: Vec<(&str, Value)>) -> Eintrag {
        let prev = self.kopf();
        let mut e = Map::new();
        e.insert("nr".into(), Value::from(self.entries.len() as i64 + 1));
        e.insert("zeit".into(), Value::from(jetzt()));
        e.insert("phase".into(), Value::from(phase));
        e.insert("wer".into(), Value::from(wer));
        e.insert("text".into(), Value::from(text));
        for (k, v) in extra {
            if !v.is_null() {
                e.insert(k.into(), v);
            }
        }
        e.insert("prev_hash".into(), Value::from(prev));
        let h = eintrag_hash(&e);
        e.insert("hash".into(), Value::from(h));
        let v = Value::Object(e);
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(f, "{}", pyjson::py(&v));
        }
        let ein = Eintrag::aus_value(&v);
        self.entries.push(ein.clone());
        if let Some(m) = &self.melder {
            let _ = m.send((ein.nr, ein.hash.clone()));
        }
        ein
    }

    pub fn kopf(&self) -> String {
        self.entries.last().map(|e| e.hash.clone()).unwrap_or_else(|| GENESIS.to_string())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Kette {
    pub ok: bool,
    pub eintraege: usize,
    pub kopf: String,
    pub fehler: Vec<String>,
}

impl Kette {
    /// Nummern der Einträge, an denen die Kette bricht.
    pub fn kaputt(&self) -> Vec<i64> {
        self.fehler
            .iter()
            .filter_map(|f| f.strip_prefix("Eintrag ").and_then(|r| r.split(':').next()).and_then(|n| n.parse().ok()))
            .collect()
    }
}

/// Rechnet die Kette aus der Datei nach. Braucht keine Inhalte, nur Hashes.
pub fn pruefe_kette(path: &Path) -> Kette {
    let mut fehler = Vec::new();
    let mut prev = GENESIS.to_string();
    let mut n = 0;
    let raw = fs::read_to_string(path).unwrap_or_default();
    for (i0, line) in raw.lines().enumerate() {
        let i = i0 + 1;
        n = i;
        let e: Map<String, Value> = match serde_json::from_str(line) {
            Ok(Value::Object(m)) => m,
            _ => {
                fehler.push(format!("Eintrag {i}: kein gültiges JSON"));
                continue;
            }
        };
        if e.get("nr") != Some(&Value::from(i as i64)) {
            let nr = e.get("nr").map(|v| pyjson::py_str(Some(v), "None")).unwrap_or_else(|| "None".into());
            fehler.push(format!("Eintrag {i}: Nummer {nr} passt nicht (Lücke oder Einschub)"));
        }
        if e.get("prev_hash").and_then(|v| v.as_str()) != Some(prev.as_str()) {
            fehler.push(format!("Eintrag {i}: Verweis auf Vorgänger stimmt nicht"));
        }
        if Some(eintrag_hash(&e).as_str()) != e.get("hash").and_then(|v| v.as_str()) {
            fehler.push(format!("Eintrag {i}: Inhalt wurde nach dem Schreiben verändert"));
        }
        let datei = e.get("datei").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
        let soll = e.get("datei_sha256").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
        if let (Some(d), Some(soll)) = (datei, soll) {
            let f = path.parent().unwrap_or(Path::new(".")).join(d);
            match datei_hash(&f) {
                None => fehler.push(format!("Eintrag {i}: Datei {d} fehlt")),
                Some(h) if h != soll => fehler.push(format!("Eintrag {i}: Datei {d} wurde verändert")),
                _ => {}
            }
        }
        prev = e.get("hash").and_then(|v| v.as_str()).unwrap_or("").to_string();
    }
    Kette { ok: fehler.is_empty() && n > 0, eintraege: n, kopf: prev, fehler }
}
