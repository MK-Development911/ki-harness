//! Dokumentenarchiv: die einzige Quelle für Originale.
//!
//! Texte werden beim Laden einmal normalisiert (Zeilenenden, Unicode NFC) und gehasht.
//! Alle Positionsangaben beziehen sich auf genau diesen Text (in Zeichen, nicht Bytes,
//! wie in der Python-Version). Hochgeladene Dateien (TXT, PDF, DOCX) werden einmal in Text
//! umgewandelt; die Originaldatei bleibt daneben liegen und ist über ihren Hash verbunden.
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

pub const FORMATE: &[&str] = &["txt", "md", "csv", "pdf", "docx"];

/// Eingebauter Beispielfall, falls neben der .exe kein Ordner `archiv/` liegt.
pub const EINGEBAUT: &[(&str, &str)] = &[
    ("archiv.json", include_str!("../../archiv/archiv.json")),
    ("kontoauszug_2026-10.txt", include_str!("../../archiv/kontoauszug_2026-10.txt")),
    ("kyc_akte_2024-03-14.txt", include_str!("../../archiv/kyc_akte_2024-03-14.txt")),
    ("kundenbrief_2026-10-27.txt", include_str!("../../archiv/kundenbrief_2026-10-27.txt")),
    ("girokonto_privat_jk.txt", include_str!("../../archiv/girokonto_privat_jk.txt")),
    ("kreditakte_2025.txt", include_str!("../../archiv/kreditakte_2025.txt")),
    ("vm_2023-117.txt", include_str!("../../archiv/vm_2023-117.txt")),
];

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Leerraum wie Pythons `str.isspace()`.
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

pub fn aufraeumen(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let t: String = t.nfc().collect();
    let t = t.split('\n').map(|l| l.trim_end_matches(py_space)).collect::<Vec<_>>().join("\n");
    let re = Regex::new(r"\n{3,}").unwrap();
    re.replace_all(&t, "\n\n").trim_matches('\n').to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Dok {
    pub id: String,
    #[serde(default)]
    pub titel: String,
    #[serde(default)]
    pub datei: String,
    #[serde(default)]
    pub datum: String,
    #[serde(default)]
    pub herkunft: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kunde: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grund: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_sha256: Option<String>,
    #[serde(skip)]
    pub text: String,
    #[serde(skip)]
    pub sha256: String,
}

/// Metadaten wie `Archiv.meta()` in Python (ohne Text).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DokMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub titel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datei: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datum: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub herkunft: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_sha256: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fall {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub titel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kunde: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analystin: Option<String>,
    #[serde(default)]
    pub alarm: String,
    #[serde(default)]
    pub eingebaut: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erstellt: Option<String>,
    #[serde(default)]
    pub fallakte: Vec<String>,
    #[serde(default)]
    pub katalog: Vec<String>,
    #[serde(default)]
    pub dokumente: Vec<String>,
    #[serde(default)]
    pub gruende: BTreeMap<String, String>,
}

impl Fall {
    pub fn grund(&self, doc_id: &str) -> Option<String> {
        self.gruende.get(doc_id).cloned()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Upload {
    pub meta: DokMeta,
    pub zeichen: usize,
    pub vorschau: String,
}

#[derive(Clone, Debug, Default)]
pub struct DokWahl {
    pub id: String,
    pub titel: String,
    pub freigegeben: bool,
    pub grund: String,
}

#[derive(Deserialize)]
struct Manifest {
    faelle: BTreeMap<String, Fall>,
    dokumente: Vec<Dok>,
}

pub struct Archiv {
    pub daten: PathBuf,
    pub docs: BTreeMap<String, Dok>,
    pub faelle: BTreeMap<String, Fall>,
}

impl Archiv {
    /// `seed`: Ordner mit `archiv.json`; fehlt er, wird der eingebaute Beispielfall genutzt.
    pub fn laden(seed: &Path, daten: &Path) -> Result<Self, String> {
        fs::create_dir_all(daten.join("dokumente")).map_err(|e| format!("{}: {e}", daten.display()))?;
        let lies = |name: &str| -> Result<String, String> {
            let p = seed.join(name);
            if p.exists() {
                fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))
            } else {
                EINGEBAUT
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, t)| t.to_string())
                    .ok_or_else(|| format!("Archivdatei {name} fehlt"))
            }
        };
        let manifest: Manifest =
            serde_json::from_str(&lies("archiv.json")?).map_err(|e| format!("archiv.json: {e}"))?;
        let mut a = Archiv { daten: daten.to_path_buf(), docs: BTreeMap::new(), faelle: BTreeMap::new() };
        for d in manifest.dokumente {
            let text = lies(&d.datei)?;
            a.add(d, &text);
        }
        let mut metas: Vec<PathBuf> = fs::read_dir(daten.join("dokumente"))
            .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path().join("meta.json")).filter(|p| p.exists()).collect())
            .unwrap_or_default();
        metas.sort();
        for m in metas {
            let Ok(raw) = fs::read_to_string(&m) else { continue };
            let Ok(d) = serde_json::from_str::<Dok>(&raw) else { continue };
            let text = fs::read_to_string(m.parent().unwrap().join("text.txt")).unwrap_or_default();
            a.add(d, &text);
        }
        for (fid, mut f) in manifest.faelle {
            if f.dokumente.is_empty() {
                f.dokumente = f.katalog.clone();
            }
            f.id = fid.clone();
            f.eingebaut = true;
            f.gruende = f
                .dokumente
                .iter()
                .filter_map(|d| a.docs.get(d).and_then(|x| x.grund.clone()).map(|g| (d.clone(), g)))
                .collect();
            a.faelle.insert(fid, f);
        }
        let p = daten.join("faelle.json");
        if let Ok(raw) = fs::read_to_string(&p) {
            let eigene: Vec<Fall> = serde_json::from_str(&raw).map_err(|e| format!("faelle.json: {e}"))?;
            for f in eigene {
                a.faelle.insert(f.id.clone(), f);
            }
        }
        Ok(a)
    }

    fn add(&mut self, mut d: Dok, text: &str) {
        d.text = aufraeumen(text);
        d.sha256 = sha256_hex(d.text.as_bytes());
        self.docs.insert(d.id.clone(), d);
    }

    pub fn get(&self, id: &str) -> Option<&Dok> {
        self.docs.get(id)
    }

    pub fn meta(&self, id: &str) -> DokMeta {
        let d = &self.docs[id];
        DokMeta {
            id: d.id.clone(),
            titel: d.titel.clone(),
            datei: Some(d.datei.clone()),
            datum: Some(d.datum.clone()),
            herkunft: Some(d.herkunft.clone()),
            format: d.format.clone(),
            sha256: Some(d.sha256.clone()),
            original_sha256: d.original_sha256.clone(),
        }
    }

    // ---------- Upload ----------
    pub fn hochladen(&mut self, dateiname: &str, data: &[u8]) -> Result<Upload, String> {
        let (text, fmt) = extrahiere(dateiname, data)?;
        if text.trim().chars().count() < 20 {
            return Err("Kein Text gefunden. Gescannte PDFs (nur Bild) werden nicht unterstützt.".into());
        }
        let orig = sha256_hex(data);
        let id = format!("DOK-U-{}", orig[..8].to_uppercase());
        if !self.docs.contains_key(&id) {
            let ordner = self.daten.join("dokumente").join(&id);
            fs::create_dir_all(&ordner).map_err(|e| e.to_string())?;
            let pfad = Path::new(dateiname);
            let ext = pfad.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            fs::write(ordner.join(format!("original.{ext}")), data).map_err(|e| e.to_string())?;
            fs::write(ordner.join("text.txt"), &text).map_err(|e| e.to_string())?;
            let name = pfad.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let stem = pfad.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let d = Dok {
                id: id.clone(),
                titel: stem.replace('_', " "),
                datei: name,
                datum: chrono::Local::now().format("%Y-%m-%d").to_string(),
                herkunft: format!("Upload ({})", fmt.to_uppercase()),
                format: Some(fmt.clone()),
                original_sha256: Some(orig.clone()),
                ..Default::default()
            };
            let meta = serde_json::to_string_pretty(&d).map_err(|e| e.to_string())?;
            fs::write(ordner.join("meta.json"), meta).map_err(|e| e.to_string())?;
            self.add(d, &text);
        }
        let d = &self.docs[&id];
        Ok(Upload { meta: self.meta(&id), zeichen: d.text.chars().count(), vorschau: d.text.chars().take(600).collect() })
    }

    // ---------- Fälle ----------
    pub fn fall_anlegen(&mut self, titel: &str, alarm: &str, analystin: &str, dokumente: &[DokWahl]) -> Result<Fall, String> {
        if titel.trim().chars().count() < 3 {
            return Err("Titel fehlt.".into());
        }
        if dokumente.is_empty() {
            return Err("Mindestens ein Dokument hochladen.".into());
        }
        if !dokumente.iter().any(|d| d.freigegeben) {
            return Err("Mindestens ein Dokument muss in der Fallakte liegen.".into());
        }
        for d in dokumente {
            if !self.docs.contains_key(&d.id) || !d.id.starts_with("DOK-U-") {
                return Err(format!("Dokument {} unbekannt.", d.id));
            }
        }
        for d in dokumente {
            let neu = d.titel.trim();
            let doc = self.docs.get_mut(&d.id).unwrap();
            if !neu.is_empty() && neu != doc.titel {
                doc.titel = neu.to_string();
                let p = self.daten.join("dokumente").join(&d.id).join("meta.json");
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(mut m) = serde_json::from_str::<serde_json::Value>(&raw) {
                        m["titel"] = serde_json::Value::String(neu.to_string());
                        let _ = fs::write(&p, serde_json::to_string_pretty(&m).unwrap_or(raw));
                    }
                }
            }
        }
        // Uhrzeit in der ID: nie doppelt, auch nicht nach dem Löschen eines Falls
        let mut fid = format!("F-{}", chrono::Local::now().format("%Y-%m%d-%H%M%S"));
        while self.faelle.contains_key(&fid) {
            fid.push('x');
        }
        let ids: Vec<String> = dokumente.iter().map(|d| d.id.clone()).collect();
        let alarm = alarm.trim();
        let fall = Fall {
            id: fid.clone(),
            titel: titel.trim().to_string(),
            alarm: if alarm.is_empty() { "Kein Alarmtext angegeben.".into() } else { alarm.to_string() },
            analystin: Some(analystin.to_string()),
            eingebaut: false,
            erstellt: Some(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()),
            fallakte: dokumente.iter().filter(|d| d.freigegeben).map(|d| d.id.clone()).collect(),
            katalog: ids.clone(),
            dokumente: ids,
            gruende: dokumente
                .iter()
                .filter(|d| !d.freigegeben)
                .map(|d| {
                    let g = d.grund.trim();
                    (d.id.clone(), if g.is_empty() { "nicht für diesen Fall freigegeben".into() } else { g.to_string() })
                })
                .collect(),
            kunde: None,
        };
        self.faelle.insert(fid, fall.clone());
        self.faelle_speichern()?;
        Ok(fall)
    }

    pub fn fall_loeschen(&mut self, fid: &str) -> Result<(), String> {
        match self.faelle.get(fid) {
            Some(f) if !f.eingebaut => {}
            _ => return Err("Eingebaute Fälle können nicht gelöscht werden.".into()),
        }
        self.faelle.remove(fid);
        self.faelle_speichern()
    }

    fn faelle_speichern(&self) -> Result<(), String> {
        let eigene: Vec<&Fall> = self.faelle.values().filter(|f| !f.eingebaut).collect();
        let raw = serde_json::to_string_pretty(&eigene).map_err(|e| e.to_string())?;
        fs::write(self.daten.join("faelle.json"), raw).map_err(|e| e.to_string())
    }
}

// ---------- Text aus Dateien ----------
pub fn extrahiere(dateiname: &str, data: &[u8]) -> Result<(String, String), String> {
    let ext = Path::new(dateiname).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !FORMATE.contains(&ext.as_str()) {
        let e = if ext.is_empty() { "?".to_string() } else { format!(".{ext}") };
        return Err(format!("Format {e} wird nicht unterstützt (TXT, MD, CSV, PDF, DOCX)."));
    }
    let text = match ext.as_str() {
        "pdf" => pdf_text(data)?,
        "docx" => docx_text(data)?,
        _ => {
            let roh = data.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(data);
            match std::str::from_utf8(roh) {
                Ok(s) => s.to_string(),
                Err(_) => encoding_rs::WINDOWS_1252.decode(data).0.into_owned(),
            }
        }
    };
    Ok((aufraeumen(&text), ext))
}

fn pdf_text(data: &[u8]) -> Result<String, String> {
    let data = data.to_vec();
    // pdf-extract kann bei kaputten Dateien abbrechen: Fehler statt Absturz
    match std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem(&data)) {
        Ok(Ok(t)) => Ok(t),
        Ok(Err(e)) => Err(format!("Datei konnte nicht gelesen werden: {e}")),
        Err(_) => Err("Datei konnte nicht gelesen werden: PDF-Struktur nicht lesbar".into()),
    }
}

/// Absätze und Tabellenzeilen (Zellen mit " | ") wie python-docx.
fn docx_text(data: &[u8]) -> Result<String, String> {
    use quick_xml::events::Event;
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("Datei konnte nicht gelesen werden: {e}"))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| "Datei konnte nicht gelesen werden: word/document.xml fehlt".to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    let mut r = quick_xml::Reader::from_str(&xml);
    let mut teile: Vec<String> = Vec::new();
    let mut absatz: Option<String> = None;
    let mut in_t = false;
    let mut tbl = 0usize;
    let mut zeile: Vec<String> = Vec::new();
    let mut zelle: Option<Vec<String>> = None;
    let mut span = 1usize;
    loop {
        let ev = r.read_event().map_err(|e| format!("DOCX nicht lesbar: {e}"))?;
        let (start, leer) = match &ev {
            Event::Start(e) => (Some(e.clone()), false),
            Event::Empty(e) => (Some(e.clone()), true),
            _ => (None, false),
        };
        if let Some(e) = start {
            {
                let name = e.name();
                match name.as_ref() {
                    b"w:p" => {
                        if leer {
                            if tbl == 0 {
                                teile.push(String::new());
                            } else if let Some(z) = zelle.as_mut() {
                                z.push(String::new());
                            }
                        } else if absatz.is_none() {
                            absatz = Some(String::new());
                        }
                    }
                    b"w:t" if !leer => in_t = true,
                    b"w:tab" => {
                        if let Some(a) = absatz.as_mut() {
                            a.push('\t');
                        }
                    }
                    b"w:br" | b"w:cr" => {
                        if let Some(a) = absatz.as_mut() {
                            a.push('\n');
                        }
                    }
                    b"w:tbl" => tbl += 1,
                    b"w:tr" if tbl == 1 => zeile.clear(),
                    b"w:tc" if tbl == 1 => {
                        zelle = Some(Vec::new());
                        span = 1;
                    }
                    b"w:gridSpan" if tbl == 1 => {
                        for at in e.attributes().flatten() {
                            if at.key.as_ref() == b"w:val" {
                                span = String::from_utf8_lossy(&at.value).parse().unwrap_or(1).max(1);
                            }
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        match ev {
            Event::Text(t) => {
                if in_t {
                    if let Some(a) = absatz.as_mut() {
                        a.push_str(&t.unescape().map(|c| c.into_owned()).unwrap_or_default());
                    }
                }
            }
            Event::End(e) => match e.name().as_ref() {
                b"w:t" => in_t = false,
                b"w:p" => {
                    if let Some(a) = absatz.take() {
                        if tbl == 0 {
                            teile.push(a);
                        } else if tbl == 1 {
                            if let Some(z) = zelle.as_mut() {
                                z.push(a);
                            }
                        }
                    }
                }
                b"w:tc" if tbl == 1 => {
                    if let Some(z) = zelle.take() {
                        let t = z.join("\n").trim_matches(py_space).to_string();
                        for _ in 0..span {
                            zeile.push(t.clone());
                        }
                    }
                }
                b"w:tr" if tbl == 1 => teile.push(zeile.join(" | ")),
                b"w:tbl" => tbl = tbl.saturating_sub(1),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(teile.join("\n"))
}
