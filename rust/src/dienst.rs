//! Der Harness als Dienst für Oberfläche, Messprogramm und Tests (entspricht `app.py`,
//! aber ohne HTTP: kein offener Port, die Oberfläche ruft den Kern direkt auf).
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use crate::ablage;
use crate::agent::{Agent, Aufzeichnung, OllamaAgent, OllamaStatus, SkriptAgent, WiedergabeAgent};
use crate::archiv::{Archiv, DokMeta, DokWahl, Fall, Upload};
use crate::sitzung::{self, Sitzung, SitzungRef};
use crate::tresor::{self, Siegel, Tresor, TresorCfg};

pub const BEISPIEL: &str = "F-2026-0815";
pub const MAX_UPLOAD: usize = 15 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Konfig {
    pub root: PathBuf,
    pub daten: PathBuf,
    pub sitzungen: PathBuf,
    pub analystin: String,
    pub ollama_url: String,
    pub ollama_model: String,
    pub num_ctx: u32,
    pub pause: f64,
    pub skript_pause: f64,
    pub standard_modus: String,
    pub tresor: TresorCfg,
}

/// Wie `os.environ.setdefault` + `.env`: echte Umgebungsvariablen haben Vorrang.
fn lade_env(path: &Path) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(raw) = fs::read_to_string(path) {
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                m.insert(k.trim().to_string(), v.trim().trim_matches('"').trim_matches('\'').to_string());
            }
        }
    }
    m
}

/// Projektordner: erster Ordner ab der .exe aufwärts mit `archiv/archiv.json`,
/// sonst der Ordner der .exe (dann gilt der eingebaute Beispielfall).
pub fn finde_root() -> PathBuf {
    if let Ok(r) = std::env::var("HARNESS_ROOT") {
        return PathBuf::from(r);
    }
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let mut p = Some(exe.as_path());
    while let Some(d) = p {
        if d.join("archiv").join("archiv.json").exists() {
            return d.to_path_buf();
        }
        p = d.parent();
    }
    exe
}

impl Konfig {
    pub fn laden(root: PathBuf) -> Konfig {
        let datei = lade_env(&root.join(".env"));
        let env = |k: &str, d: &str| -> String {
            std::env::var(k).ok().or_else(|| datei.get(k).cloned()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string())
        };
        let pfad = |k: &str, d: PathBuf| -> PathBuf {
            let v = env(k, "");
            if v.is_empty() {
                d
            } else {
                PathBuf::from(v)
            }
        };
        Konfig {
            daten: pfad("HARNESS_DATEN", root.join("daten")),
            sitzungen: pfad("HARNESS_SITZUNGEN", root.join("sitzungen")),
            analystin: env("HARNESS_ANALYSTIN", "M. Berger"),
            ollama_url: env("OLLAMA_URL", "http://127.0.0.1:11434"),
            ollama_model: env("OLLAMA_MODEL", "mistral"),
            num_ctx: env("OLLAMA_NUM_CTX", "16384").parse().unwrap_or(16384),
            pause: env("HARNESS_WIEDERGABE_PAUSE", "1.0").parse().unwrap_or(1.0),
            skript_pause: 0.9,
            standard_modus: env("HARNESS_AGENT", "ollama"),
            tresor: TresorCfg {
                art: env("HARNESS_TRESOR", "ordner").to_lowercase(),
                ordner: pfad("HARNESS_TRESOR_ORDNER", root.join("tresor")),
                url: env("HARNESS_S3_URL", ""),
                bucket: env("HARNESS_S3_BUCKET", ""),
                region: env("HARNESS_S3_REGION", "us-east-1"),
                key: env("AWS_ACCESS_KEY_ID", ""),
                secret: env("AWS_SECRET_ACCESS_KEY", ""),
                token: env("AWS_SESSION_TOKEN", ""),
                empfaenger: env("HARNESS_TRESOR_EMPFAENGER", ""),
                ca: env("HARNESS_TRESOR_CA", ""),
                cert: env("HARNESS_TRESOR_CLIENT_CERT", ""),
                cert_key: env("HARNESS_TRESOR_CLIENT_KEY", ""),
                tsa: env("HARNESS_TSA_URL", ""),
            },
            root,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modus {
    Ollama,
    Skript,
    Wiedergabe,
}

impl Modus {
    pub fn titel(&self) -> &'static str {
        match self {
            Modus::Ollama => "Mistral lokal",
            Modus::Skript => "Demo ohne KI",
            Modus::Wiedergabe => "Wiedergabe",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DokZeile {
    pub meta: DokMeta,
    pub fall: bool,
    pub grund: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FallKurz {
    pub fall: Fall,
    pub dokumente: Vec<DokZeile>,
    pub aktive_sitzungen: Vec<String>,
}

pub struct Harness {
    pub cfg: Konfig,
    pub archiv: Arc<RwLock<Archiv>>,
    pub live: Mutex<BTreeMap<String, SitzungRef>>,
    pub tresor: Option<Arc<Tresor>>,
    /// Laufende oder gescheiterte Versiegelungen: None = läuft, Some = Fehler
    siegel: Arc<Mutex<BTreeMap<String, Option<String>>>>,
}

#[derive(Clone, Debug)]
pub enum SiegelStand {
    Offen,
    Abgeschlossen,
    Laeuft,
    Fehler(String),
    Versiegelt(Siegel),
}

impl Harness {
    pub fn neu(cfg: Konfig) -> Result<Harness, String> {
        fs::create_dir_all(&cfg.sitzungen).map_err(|e| format!("{}: {e}", cfg.sitzungen.display()))?;
        let archiv = Archiv::laden(&cfg.root.join("archiv"), &cfg.daten)?;
        // Falsch eingerichteter Tresor: nicht still ohne Versiegelung weiterarbeiten
        let tresor = Tresor::neu(&cfg.tresor, &cfg.daten).map_err(|e| format!("Tresor: {e}"))?.map(Arc::new);
        Ok(Harness { cfg, archiv: Arc::new(RwLock::new(archiv)), live: Mutex::new(BTreeMap::new()), tresor, siegel: Default::default() })
    }

    pub fn ollama_status(&self) -> OllamaStatus {
        OllamaAgent::status(&self.cfg.ollama_url, &self.cfg.ollama_model)
    }

    fn live_liste(&self) -> Vec<SitzungRef> {
        self.live.lock().unwrap().values().cloned().collect()
    }

    pub fn fall_kurz(&self, f: &Fall) -> FallKurz {
        let a = self.archiv.read().unwrap();
        let aktiv: Vec<String> = self
            .live_liste()
            .iter()
            .filter_map(|s| {
                let s = sitzung::sitzung(s);
                (s.fall.id == f.id && s.ergebnis.is_none()).then(|| s.id.clone())
            })
            .collect();
        FallKurz {
            fall: f.clone(),
            dokumente: f
                .dokumente
                .iter()
                .filter(|d| a.get(d).is_some())
                .map(|d| DokZeile { meta: a.meta(d), fall: f.fallakte.contains(d), grund: f.grund(d) })
                .collect(),
            aktive_sitzungen: aktiv,
        }
    }

    pub fn faelle(&self) -> Vec<FallKurz> {
        let mut v: Vec<Fall> = self.archiv.read().unwrap().faelle.values().cloned().collect();
        v.sort_by(|a, b| (b.eingebaut, b.erstellt.clone().unwrap_or_default()).cmp(&(a.eingebaut, a.erstellt.clone().unwrap_or_default())));
        v.iter().map(|f| self.fall_kurz(f)).collect()
    }

    pub fn fall(&self, fid: &str) -> Option<Fall> {
        self.archiv.read().unwrap().faelle.get(fid).cloned()
    }

    pub fn text(&self, doc_id: &str) -> Option<String> {
        self.archiv.read().unwrap().get(doc_id).map(|d| d.text.clone())
    }

    pub fn aufzeichnungen(&self, fid: &str) -> Vec<Aufzeichnung> {
        let a = self.archiv.read().unwrap();
        ablage::aufzeichnungen(&self.cfg.sitzungen, fid, Some(&a))
    }

    pub fn hochladen(&self, dateiname: &str, data: &[u8]) -> Result<Upload, String> {
        if data.len() > MAX_UPLOAD {
            return Err("Datei zu groß (max. 15 MB).".into());
        }
        self.archiv.write().unwrap().hochladen(dateiname, data)
    }

    pub fn fall_anlegen(&self, titel: &str, alarm: &str, dokumente: &[DokWahl]) -> Result<Fall, String> {
        self.archiv.write().unwrap().fall_anlegen(titel, alarm, &self.cfg.analystin, dokumente)
    }

    pub fn fall_loeschen(&self, fid: &str) -> Result<(), String> {
        self.archiv.write().unwrap().fall_loeschen(fid)
    }

    pub fn ordner(&self, sid: &str) -> Option<PathBuf> {
        if sid.is_empty() || sid.contains(['/', '\\']) || sid.contains("..") {
            return None;
        }
        let p = self.cfg.sitzungen.join(sid);
        p.is_dir().then_some(p)
    }

    fn neuer_agent(&self, modus: Modus, quelle: Option<&str>, fall_id: &str) -> Result<(Box<dyn Agent>, Option<Aufzeichnung>), String> {
        match modus {
            Modus::Wiedergabe => {
                let a = self.archiv.read().unwrap();
                let auf = quelle
                    .and_then(|q| self.ordner(q))
                    .and_then(|o| ablage::aufzeichnung(&o, Some(&a)))
                    .filter(|x| x.fall == fall_id)
                    .ok_or("Keine gültige Aufzeichnung für diesen Fall (oder die Dokumente haben sich seitdem geändert).")?;
                Ok((Box::new(WiedergabeAgent::neu(auf.clone(), self.cfg.pause)), Some(auf)))
            }
            Modus::Skript => {
                let t = self.text("DOK-KA-2026-10").unwrap_or_default();
                Ok((Box::new(SkriptAgent::neu(&t, self.cfg.skript_pause)), None))
            }
            Modus::Ollama => {
                let st = self.ollama_status();
                if !st.erreichbar {
                    return Err(format!(
                        "Ollama ist unter {} nicht erreichbar. Ollama starten oder „Demo ohne KI“ wählen.",
                        self.cfg.ollama_url
                    ));
                }
                if !st.modell_da {
                    return Err(format!("Modell {} fehlt. Einmalig laden: ollama pull {}", self.cfg.ollama_model, self.cfg.ollama_model));
                }
                Ok((Box::new(OllamaAgent::neu(&self.cfg.ollama_model, &self.cfg.ollama_url, self.cfg.num_ctx)), None))
            }
        }
    }

    /// Startet eine Prüfung mit einem eigenen Agenten (z. B. für die Laufzeitmessung).
    pub fn starten_mit(&self, fall_id: &str, frage: &str, agent: Box<dyn Agent>, quelle: Option<Aufzeichnung>) -> Result<SitzungRef, String> {
        let f = self.fall(fall_id).ok_or("Fall unbekannt.")?;
        if frage.trim().chars().count() < 10 {
            return Err("Auftrag zu kurz.".into());
        }
        let s = Sitzung::neu(&self.cfg.sitzungen, self.archiv.clone(), agent, quelle, f, frage, &self.cfg.analystin)?;
        if let Some(t) = &self.tresor {
            let mut g = sitzung::sitzung(&s);
            g.prot.melder = Some(t.anker_starten(g.dir.clone())?);
        }
        let id = sitzung::sitzung(&s).id.clone();
        self.live.lock().unwrap().insert(id, s.clone());
        sitzung::starten(&s);
        Ok(s)
    }

    pub fn starten(&self, fall_id: &str, frage: &str, modus: Modus, quelle: Option<&str>) -> Result<SitzungRef, String> {
        if modus == Modus::Skript && fall_id != BEISPIEL {
            return Err("„Demo ohne KI“ kennt nur den Beispielfall F-2026-0815. Für eigene Fälle Mistral lokal nutzen.".into());
        }
        if self.fall(fall_id).is_none() {
            return Err("Fall unbekannt.".into());
        }
        let (agent, auf) = self.neuer_agent(modus, quelle, fall_id)?;
        self.starten_mit(fall_id, frage, agent, auf)
    }

    pub fn siegel_stand(&self, sid: &str) -> SiegelStand {
        let Some(dir) = self.ordner(sid) else { return SiegelStand::Offen };
        match self.siegel.lock().unwrap().get(sid) {
            Some(None) => return SiegelStand::Laeuft,
            Some(Some(e)) => return SiegelStand::Fehler(e.clone()),
            None => {}
        }
        if let Some(s) = tresor::siegel_lesen(&dir) {
            SiegelStand::Versiegelt(s)
        } else if tresor::ist_abgeschlossen(&dir) {
            SiegelStand::Abgeschlossen
        } else {
            SiegelStand::Offen
        }
    }

    /// Schließt eine Sitzung endgültig ab (live oder aus dem Archiv) und versiegelt sie.
    pub fn abschliessen(&self, sid: &str, grund: &str) -> Result<(), String> {
        match self.live_sitzung(sid) {
            Some(s) => sitzung::sitzung(&s).abschliessen(grund)?,
            None => {
                let dir = self.ordner(sid).ok_or("Sitzung unbekannt.")?;
                let mut prot = crate::protokoll::Protokoll::oeffnen(dir.join("protokoll.jsonl"))?;
                tresor::abschliessen(&mut prot, &dir, grund)?;
            }
        }
        self.versiegeln(sid);
        Ok(())
    }

    /// Versiegelt im Hintergrund; nach einem Fehler wiederholbar.
    pub fn versiegeln(&self, sid: &str) {
        let (Some(t), Some(dir)) = (self.tresor.clone(), self.ordner(sid)) else { return };
        let (stand, sid) = (self.siegel.clone(), sid.to_string());
        {
            let mut g = stand.lock().unwrap();
            if g.get(&sid) == Some(&None) {
                return;
            }
            g.insert(sid.clone(), None);
        }
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.versiegeln(&dir))).unwrap_or_else(|_| Err("Interner Fehler".into()));
            let mut g = stand.lock().unwrap();
            match r {
                Ok(_) => g.remove(&sid),
                Err(e) => g.insert(sid, Some(e)),
            };
        });
    }

    pub fn live_sitzung(&self, sid: &str) -> Option<SitzungRef> {
        self.live.lock().unwrap().get(sid).cloned()
    }

    pub fn sitzungen(&self) -> Vec<ablage::SitzungZeile> {
        let live: BTreeMap<String, bool> = self
            .live_liste()
            .iter()
            .map(|s| {
                let s = sitzung::sitzung(s);
                (s.id.clone(), s.busy)
            })
            .collect();
        ablage::uebersicht(&self.cfg.sitzungen, &live)
    }
}
