//! Abschluss und Versiegelung einer Sitzung.
//!
//! 1. Verankern: während der Prüfung wird das Ende der Hash-Kette laufend signiert abgelegt.
//! 2. Abschließen: ein Manifest bindet ALLE Dateien (auch die Rohausgaben) an die Kette.
//! 3. Versiegeln: Paket auf diesem Rechner verschlüsseln, signieren, Zeitstempel holen, ablegen.
//!
//! Der Harness kann nur schreiben. Frist und Sperrmodus kommen vom Bucket, nicht von hier.
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use md5::Md5;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::archiv::sha256_hex;
use crate::protokoll::{datei_hash, jetzt, pruefe_kette, Protokoll};

const MANIFEST: &str = "abschluss_manifest";
/// Entstehen neben oder nach dem Paket und gehören nicht hinein.
const AUSSEN: &[&str] = &["verankerung.jsonl", "siegel.json", "tresor_id.txt"];

#[derive(Clone, Default)]
pub struct TresorCfg {
    pub art: String,
    pub ordner: PathBuf,
    pub url: String,
    pub bucket: String,
    pub region: String,
    pub key: String,
    pub secret: String,
    pub token: String,
    pub empfaenger: String,
    pub ca: String,
    pub cert: String,
    pub cert_key: String,
    pub tsa: String,
}

impl std::fmt::Debug for TresorCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TresorCfg {{ art: {}, url: {}, bucket: {}, Zugangsdaten: *** }}", self.art, self.url, self.bucket)
    }
}

pub trait Speicher: Send + Sync {
    /// Legt ein Objekt ab und gibt seine Versions-ID zurück.
    fn ablegen(&self, key: &str, data: &[u8]) -> Result<String, String>;
}

// ---------- Simulation ----------
struct Ordner(PathBuf);

impl Speicher for Ordner {
    fn ablegen(&self, key: &str, data: &[u8]) -> Result<String, String> {
        let p = self.0.join(key);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut f = OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        f.write_all(data).map_err(|e| e.to_string())?;
        drop(f);
        let mut r = fs::metadata(&p).map_err(|e| e.to_string())?.permissions();
        r.set_readonly(true);
        let _ = fs::set_permissions(&p, r);
        Ok("simulation".into())
    }
}

// ---------- S3 ----------
struct S3 {
    cfg: TresorCfg,
    http: ureq::Agent,
}

type HmacSha = Hmac<Sha256>;
fn hmac(k: &[u8], d: &str) -> Vec<u8> {
    let mut m = <HmacSha as Mac>::new_from_slice(k).expect("HMAC");
    m.update(d.as_bytes());
    m.finalize().into_bytes().to_vec()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// AWS Signature V4. `kopf`: zu signierende Header, kleingeschrieben.
pub fn sigv4(methode: &str, pfad: &str, kopf: &BTreeMap<String, String>, body_sha: &str, key: &str, secret: &str, region: &str, zeit: &str) -> String {
    let canon: String = kopf.iter().map(|(k, v)| format!("{k}:{}\n", v.trim())).collect();
    let namen = kopf.keys().cloned().collect::<Vec<_>>().join(";");
    let anfrage = format!("{methode}\n{pfad}\n\n{canon}\n{namen}\n{body_sha}");
    let tag = &zeit[..8];
    let scope = format!("{tag}/{region}/s3/aws4_request");
    let sts = format!("AWS4-HMAC-SHA256\n{zeit}\n{scope}\n{}", sha256_hex(anfrage.as_bytes()));
    let k = hmac(&hmac(&hmac(&hmac(format!("AWS4{secret}").as_bytes(), tag), region), "s3"), "aws4_request");
    format!("AWS4-HMAC-SHA256 Credential={key}/{scope},SignedHeaders={namen},Signature={}", hex(&hmac(&k, &sts)))
}

impl Speicher for S3 {
    fn ablegen(&self, key: &str, data: &[u8]) -> Result<String, String> {
        let c = &self.cfg;
        let b64 = base64::engine::general_purpose::STANDARD;
        let basis = c.url.trim_end_matches('/');
        let host = basis.split("://").nth(1).unwrap_or("").to_string();
        let pfad = format!("/{}/{key}", c.bucket);
        let body_sha = sha256_hex(data);
        let zeit = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let mut kopf: BTreeMap<String, String> = BTreeMap::new();
        kopf.insert("content-md5".into(), b64.encode(Md5::digest(data)));
        kopf.insert("host".into(), host);
        kopf.insert("x-amz-checksum-sha256".into(), b64.encode(Sha256::digest(data)));
        kopf.insert("x-amz-content-sha256".into(), body_sha.clone());
        kopf.insert("x-amz-date".into(), zeit.clone());
        if !c.token.is_empty() {
            kopf.insert("x-amz-security-token".into(), c.token.clone());
        }
        let auth = sigv4("PUT", &pfad, &kopf, &body_sha, &c.key, &c.secret, &c.region, &zeit);
        let mut r = self.http.put(&format!("{basis}{pfad}")).set("authorization", &auth);
        for (k, v) in kopf.iter().filter(|(k, _)| *k != "host") {
            r = r.set(k, v);
        }
        match r.send_bytes(data) {
            Ok(a) if a.status() == 200 => match a.header("x-amz-version-id").filter(|v| !v.is_empty() && *v != "null") {
                Some(v) => Ok(v.to_string()),
                None => Err("Speicher meldet keine Versions-ID: Bucket ohne Versionierung, also ohne Objektlock".into()),
            },
            Ok(a) => Err(format!("Speicher antwortet {}", a.status())),
            Err(ureq::Error::Status(s, a)) => {
                let t: String = a.into_string().unwrap_or_default().chars().take(200).collect();
                Err(format!("Speicher antwortet {s}: {t}"))
            }
            Err(e) => Err(format!("Speicher nicht erreichbar: {e}")),
        }
    }
}

/// Klartext-HTTP nur zum eigenen Rechner (Test).
fn url_pruefen(url: &str) -> Result<(), String> {
    if url.starts_with("https://") {
        return Ok(());
    }
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("Ungültige Adresse: {url}"))?;
    let host = rest.split('/').next().unwrap_or("");
    let host = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    if host == "127.0.0.1" || host == "localhost" {
        Ok(())
    } else {
        Err(format!("{url}: unverschlüsselt ist nur für 127.0.0.1 erlaubt, sonst https verwenden"))
    }
}

fn http_agent(c: &TresorCfg) -> Result<ureq::Agent, String> {
    let mut b = ureq::AgentBuilder::new().redirects(0).timeout_connect(Duration::from_secs(5)).timeout(Duration::from_secs(60));
    if !c.cert.is_empty() && c.ca.is_empty() {
        return Err("Client-Zertifikat braucht auch HARNESS_TRESOR_CA".into());
    }
    if !c.ca.is_empty() {
        let pem = |p: &str| fs::read(p).map_err(|e| format!("{p}: {e}"));
        let certs = |raw: Vec<u8>| rustls_pemfile::certs(&mut Cursor::new(raw)).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string());
        let mut wurzel = rustls::RootCertStore::empty();
        for z in certs(pem(&c.ca)?)? {
            wurzel.add(z).map_err(|e| e.to_string())?;
        }
        let bau = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(wurzel);
        let tls = if c.cert.is_empty() {
            bau.with_no_client_auth()
        } else {
            let key = rustls_pemfile::private_key(&mut Cursor::new(pem(&c.cert_key)?)).map_err(|e| e.to_string())?.ok_or("Kein privater Schlüssel in HARNESS_TRESOR_CLIENT_KEY")?;
            bau.with_client_auth_cert(certs(pem(&c.cert)?)?, key).map_err(|e| e.to_string())?
        };
        b = b.tls_config(Arc::new(tls));
    }
    Ok(b.build())
}

// ---------- Tresor ----------
pub struct Tresor {
    speicher: Box<dyn Speicher>,
    empfaenger: age::x25519::Recipient,
    geraet: SigningKey,
    http: ureq::Agent,
    tsa: String,
    pub simulation: bool,
    /// Nur im Vorführmodus: Ordner und Prüferschlüssel liegen auf diesem Rechner.
    demo: Option<Demo>,
}

struct Demo {
    ordner: PathBuf,
    schluessel: age::x25519::Identity,
}

/// Neue Schlüsseldatei; unter Linux nur für den eigenen Nutzer lesbar (0600).
pub fn geheim_anlegen(p: &Path) -> Result<fs::File, String> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Prüferschlüssel der Vorführung (im Echtbetrieb liegt er nur bei der Revision).
fn demo_schluessel(ordner: &Path) -> Result<age::x25519::Identity, String> {
    use age::secrecy::ExposeSecret;
    let p = ordner.join("demo-pruefer.key");
    if let Ok(t) = fs::read_to_string(&p) {
        return t.trim().parse().map_err(|_| format!("{} ist beschädigt", p.display()));
    }
    fs::create_dir_all(ordner).map_err(|e| format!("{}: {e}", ordner.display()))?;
    let i = age::x25519::Identity::generate();
    let mut f = geheim_anlegen(&p)?;
    f.write_all(i.to_string().expose_secret().as_bytes()).map_err(|e| e.to_string())?;
    Ok(i)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Anker {
    pub tresor_id: String,
    pub nr: i64,
    pub kopf: String,
    pub zeit: String,
    pub geraet: String,
    pub signatur: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Siegel {
    pub tresor_id: String,
    pub paket: String,
    pub paket_sha256: String,
    pub kopf: String,
    pub eintraege: usize,
    pub zeit: String,
    pub geraet: String,
    pub signatur: String,
    /// Versions-ID des Pakets im Speicher
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub zeitstempel: bool,
    #[serde(default)]
    pub simulation: bool,
}

fn anker_text(a: &Anker) -> String {
    format!("KI-Harness-Anker-1\n{}\n{}\n{}\n{}", a.tresor_id, a.nr, a.kopf, a.zeit)
}
fn siegel_text(s: &Siegel) -> String {
    format!("KI-Harness-Siegel-1\n{}\n{}\n{}\n{}\n{}", s.tresor_id, s.paket_sha256, s.kopf, s.eintraege, s.zeit)
}

fn signatur_ok(geraet: &str, text: &str, sig: &str) -> bool {
    let un = |h: &str| -> Option<Vec<u8>> {
        if h.len() % 2 != 0 || !h.is_ascii() {
            return None;
        }
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).ok()).collect()
    };
    (|| {
        let k: [u8; 32] = un(geraet)?.try_into().ok()?;
        let s: [u8; 64] = un(sig)?.try_into().ok()?;
        VerifyingKey::from_bytes(&k).ok()?.verify(text.as_bytes(), &Signature::from_bytes(&s)).ok()
    })()
    .is_some()
}

pub fn anker_ok(a: &Anker, geraet: &str) -> bool {
    a.geraet == geraet && signatur_ok(geraet, &anker_text(a), &a.signatur)
}
pub fn siegel_ok(s: &Siegel, geraet: &str) -> bool {
    s.geraet == geraet && signatur_ok(geraet, &siegel_text(s), &s.signatur)
}

fn geraeteschluessel(daten: &Path) -> Result<SigningKey, String> {
    let p = daten.join("geraet.key");
    if let Ok(b) = fs::read(&p) {
        let a: [u8; 32] = b.try_into().map_err(|_| format!("{} ist beschädigt", p.display()))?;
        return Ok(SigningKey::from_bytes(&a));
    }
    let mut a = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut a);
    let mut f = geheim_anlegen(&p)?;
    f.write_all(&a).map_err(|e| e.to_string())?;
    Ok(SigningKey::from_bytes(&a))
}

impl Tresor {
    /// `None`: kein Tresor eingerichtet.
    pub fn neu(c: &TresorCfg, daten: &Path) -> Result<Option<Tresor>, String> {
        let http = match c.art.as_str() {
            "" | "aus" => return Ok(None),
            "ordner" | "s3" => http_agent(c)?,
            x => return Err(format!("HARNESS_TRESOR={x} unbekannt (aus, ordner, s3)")),
        };
        let demo = if c.art == "ordner" && c.empfaenger.is_empty() {
            Some(Demo { ordner: c.ordner.clone(), schluessel: demo_schluessel(&c.ordner)? })
        } else {
            None
        };
        let empfaenger = demo.as_ref().map(|d| Ok(d.schluessel.to_public())).unwrap_or_else(|| c.empfaenger.parse()).map_err(|_| "HARNESS_TRESOR_EMPFAENGER fehlt oder ist kein age-Schlüssel (age1…)".to_string())?;
        if !c.tsa.is_empty() {
            url_pruefen(&c.tsa)?;
        }
        let simulation = c.art == "ordner";
        let speicher: Box<dyn Speicher> = if simulation {
            Box::new(Ordner(c.ordner.clone()))
        } else {
            url_pruefen(&c.url)?;
            let gut = |s: &str| !s.is_empty() && s.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || "-.".contains(x));
            if !gut(&c.bucket) || c.url.trim_end_matches('/').split("://").nth(1).is_none_or(|h| h.contains('/')) {
                return Err("S3-Adresse (ohne Pfad) oder Bucket-Name ungültig".into());
            }
            if c.key.is_empty() || c.secret.is_empty() {
                return Err("S3-Zugangsdaten fehlen (AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY)".into());
            }
            Box::new(S3 { cfg: c.clone(), http: http.clone() })
        };
        Ok(Some(Tresor { speicher, empfaenger, geraet: geraeteschluessel(daten)?, http, tsa: c.tsa.clone(), simulation, demo }))
    }

    pub fn geraet_id(&self) -> String {
        hex(self.geraet.verifying_key().as_bytes())
    }

    fn signiere(&self, t: &str) -> String {
        hex(&self.geraet.sign(t.as_bytes()).to_bytes())
    }

    fn verankern(&self, tid: &str, nr: i64, kopf: &str) -> Result<String, String> {
        let mut a = Anker { tresor_id: tid.into(), nr, kopf: kopf.into(), zeit: jetzt(), geraet: self.geraet_id(), signatur: String::new() };
        a.signatur = self.signiere(&anker_text(&a));
        let raw = serde_json::to_vec_pretty(&a).map_err(|e| e.to_string())?;
        self.speicher.ablegen(&format!("anker/{tid}/{nr:05}-{}.json", zufall(4)), &raw)
    }

    /// Hintergrund-Thread: legt immer das neueste Kettenende ab. Ein späterer Kopf schließt alle früheren ein.
    pub fn anker_starten(self: &Arc<Self>, dir: PathBuf) -> Result<Sender<(i64, String)>, String> {
        let tid = tresor_id(&dir)?;
        let (tx, rx) = channel::<(i64, String)>();
        let t = self.clone();
        std::thread::spawn(move || {
            let mut offen: Option<(i64, String)> = None;
            let mut ende = false;
            while !ende {
                match rx.recv_timeout(Duration::from_secs(if offen.is_some() { 15 } else { 3600 })) {
                    Ok(x) => offen = Some(x),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => ende = true,
                }
                while let Ok(x) = rx.try_recv() {
                    offen = Some(x);
                }
                let Some((nr, kopf)) = offen.clone() else { continue };
                let r = t.verankern(&tid, nr, &kopf);
                anker_notiz(&dir, nr, &kopf, &r);
                if r.is_ok() {
                    offen = None;
                }
            }
        });
        Ok(tx)
    }

    /// Verschlüsselt, signiert und legt eine abgeschlossene Sitzung ab. Wiederholbar nach Fehlern.
    pub fn versiegeln(&self, dir: &Path) -> Result<Siegel, String> {
        if let Some(s) = siegel_lesen(dir) {
            return Ok(s);
        }
        let kette = ordner_pruefen(dir)?;
        let tid = tresor_id(dir)?;
        let paket = age::encrypt(&self.empfaenger, &packen(dir)?).map_err(|e| format!("Verschlüsselung: {e}"))?;
        let name = format!("sitzung/{tid}/{}", zufall(4));
        let mut s = Siegel {
            tresor_id: tid.clone(),
            paket: format!("{name}.age"),
            paket_sha256: sha256_hex(&paket),
            kopf: kette.kopf.clone(),
            eintraege: kette.eintraege,
            zeit: jetzt(),
            geraet: self.geraet_id(),
            simulation: self.simulation,
            ..Default::default()
        };
        s.signatur = self.signiere(&siegel_text(&s));
        let tsr = if self.tsa.is_empty() { None } else { Some(zeitstempel(&self.http, &self.tsa, &Sha256::digest(&paket).into())?) };
        self.verankern(&tid, kette.eintraege as i64, &kette.kopf)?;
        s.version = self.speicher.ablegen(&s.paket, &paket)?;
        if let Some(t) = &tsr {
            self.speicher.ablegen(&format!("{name}.tsr"), t)?;
            s.zeitstempel = true;
        }
        let raw = serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())?;
        self.speicher.ablegen(&format!("{name}.siegel.json"), &raw)?;
        fs::write(dir.join("siegel.json"), raw).map_err(|e| e.to_string())?;
        Ok(s)
    }
}

fn zufall(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex(&b)
}

/// Zufälliger Name im Speicher: Sitzungs- und Fallnummer bleiben im Haus.
fn tresor_id(dir: &Path) -> Result<String, String> {
    let p = dir.join("tresor_id.txt");
    if let Ok(t) = fs::read_to_string(&p) {
        let t = t.trim().to_string();
        if t.len() == 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(t);
        }
        return Err("tresor_id.txt ist beschädigt".into());
    }
    let t = zufall(16);
    fs::write(&p, &t).map_err(|e| e.to_string())?;
    Ok(t)
}

fn anker_notiz(dir: &Path, nr: i64, kopf: &str, r: &Result<String, String>) {
    let mut v = json!({"nr": nr, "kopf": kopf, "zeit": jetzt()});
    match r {
        Ok(x) => v["version"] = json!(x),
        Err(e) => v["fehler"] = json!(e),
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("verankerung.jsonl")) {
        let _ = writeln!(f, "{v}");
    }
}

/// Letzter verankerter Eintrag und der letzte Fehler, falls der neueste Versuch scheiterte.
pub fn anker_stand(dir: &Path) -> (i64, Option<String>) {
    let mut nr = 0;
    let mut fehler = None;
    for l in fs::read_to_string(dir.join("verankerung.jsonl")).unwrap_or_default().lines() {
        let v: Value = serde_json::from_str(l).unwrap_or_default();
        fehler = v["fehler"].as_str().map(String::from);
        if fehler.is_none() {
            nr = v["nr"].as_i64().unwrap_or(0).max(nr);
        }
    }
    (nr, fehler)
}

pub fn siegel_lesen(dir: &Path) -> Option<Siegel> {
    serde_json::from_str(&fs::read_to_string(dir.join("siegel.json")).ok()?).ok()
}

pub fn ist_abgeschlossen(dir: &Path) -> bool {
    crate::ablage::json_datei(dir, MANIFEST).is_some()
}

fn dateien(dir: &Path) -> Result<Vec<String>, String> {
    let mut v = vec![];
    for e in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let n = e.file_name().to_string_lossy().to_string();
        if !e.file_type().map_err(|e| e.to_string())?.is_file() {
            return Err(format!("Unerwarteter Ordner oder Verweis in der Sitzung: {n}"));
        }
        if !AUSSEN.contains(&n.as_str()) {
            v.push(n);
        }
    }
    v.sort();
    Ok(v)
}

/// Letzter Schritt der Kette: Manifest über alle Dateien, danach keine weiteren Einträge.
pub fn abschliessen(prot: &mut Protokoll, dir: &Path, grund: &str) -> Result<(), String> {
    if ist_abgeschlossen(dir) {
        return Err("Sitzung ist bereits abgeschlossen.".into());
    }
    let k = pruefe_kette(&prot.path);
    if !k.ok || k.kopf != prot.kopf() {
        return Err(format!("Hash-Kette ist nicht intakt, kein Abschluss möglich: {}", k.fehler.join("; ")));
    }
    let namen = dateien(dir)?;
    let mut liste = serde_json::Map::new();
    for n in namen.iter().filter(|n| *n != "protokoll.jsonl") {
        liste.insert(n.clone(), json!(datei_hash(&dir.join(n)).ok_or_else(|| format!("{n} nicht lesbar"))?));
    }
    let nr = namen.iter().filter_map(|n| n.split('_').next()?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
    let fname = format!("{nr:02}_{MANIFEST}.json");
    let m = json!({"grund": grund, "eintraege_vor_abschluss": k.eintraege, "kopf_vor_abschluss": k.kopf, "dateien": liste});
    fs::write(dir.join(&fname), serde_json::to_string_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
    let h = datei_hash(&dir.join(&fname)).ok_or("Manifest nicht lesbar")?;
    prot.add(
        "freigabe",
        "Harness",
        "schließt die Sitzung ab",
        vec![("sub", json!(format!("{grund} · {} Dateien im Manifest", liste.len()))), ("datei", json!(fname)), ("datei_sha256", json!(h))],
    );
    Ok(())
}

/// Kette, Manifest und Dateibestand müssen genau zusammenpassen.
pub fn ordner_pruefen(dir: &Path) -> Result<crate::protokoll::Kette, String> {
    let k = pruefe_kette(&dir.join("protokoll.jsonl"));
    if !k.ok {
        return Err(format!("Hash-Kette gebrochen: {}", k.fehler.join("; ")));
    }
    let letzter = crate::ablage::eintraege(dir).pop().ok_or("Protokoll ist leer")?;
    let mname = letzter.datei.filter(|d| d.ends_with(&format!("_{MANIFEST}.json"))).ok_or("Die Sitzung ist nicht abgeschlossen (letzter Eintrag ist kein Abschluss)")?;
    let m: Value = serde_json::from_str(&fs::read_to_string(dir.join(&mname)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let soll = m["dateien"].as_object().ok_or("Manifest unlesbar")?;
    let ist: Vec<String> = dateien(dir)?.into_iter().filter(|n| *n != "protokoll.jsonl" && *n != mname).collect();
    if let Some(n) = ist.iter().find(|n| !soll.contains_key(*n)) {
        return Err(format!("{n} steht nicht im Manifest"));
    }
    for (n, h) in soll {
        match (ist.contains(n)).then(|| datei_hash(&dir.join(n))).flatten() {
            None => return Err(format!("{n} fehlt")),
            Some(x) if Some(x.as_str()) != h.as_str() => return Err(format!("{n} wurde verändert")),
            _ => {}
        }
    }
    Ok(k)
}

fn packen(dir: &Path) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    for n in dateien(dir)? {
        z.start_file(&n, o).map_err(|e| e.to_string())?;
        z.write_all(&fs::read(dir.join(&n)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

// ---------- Zeitstempel (RFC 3161) ----------
const SHA256_OID: &[u8] = &[0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00];

fn der(tag: u8, inhalt: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    let n = inhalt.len();
    if n < 128 {
        v.push(n as u8);
    } else {
        v.extend([0x82, (n >> 8) as u8, n as u8]);
    }
    v.extend(inhalt);
    v
}

/// Nach außen geht nur dieser Hash. Geprüft werden Status, Hash und Nonce; die Signatur
/// der Stelle prüft die Revision (z. B. `openssl ts -verify`).
fn zeitstempel(http: &ureq::Agent, url: &str, hash: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    nonce[0] = (nonce[0] & 0x7f) | 0x40;
    let imprint = der(0x30, &[SHA256_OID, &der(0x04, hash)].concat());
    let non = der(0x02, &nonce);
    let req = der(0x30, &[&[0x02, 0x01, 0x01][..], &imprint, &non, &[0x01, 0x01, 0xff]].concat());
    let r = http.post(url).set("content-type", "application/timestamp-query").send_bytes(&req).map_err(|e| format!("Zeitstempelstelle: {e}"))?;
    let mut t = Vec::new();
    r.into_reader().take(1 << 20).read_to_end(&mut t).map_err(|e| e.to_string())?;
    let start = match t.get(1) {
        Some(&l) if l < 128 => 2,
        Some(&l) => 2 + (l & 0x7f) as usize,
        None => return Err("Zeitstempel: leere Antwort".into()),
    };
    // PKIStatusInfo ::= SEQUENCE { status INTEGER (0 = erteilt, 1 = mit Änderungen) … }
    let ok = t[0] == 0x30 && t.get(start) == Some(&0x30) && t.get(start + 2..start + 4) == Some(&[0x02, 0x01][..]) && matches!(t.get(start + 4), Some(0 | 1));
    let hat = |x: &[u8]| t.windows(x.len()).any(|w| w == x);
    if !ok || !hat(&der(0x04, hash)) || !hat(&non) {
        return Err("Zeitstempel abgelehnt oder passt nicht zur Anfrage".into());
    }
    Ok(t)
}

// ---------- Prüfung durch die Revision ----------
/// Entschlüsselt ein Paket nach `ziel` (leerer Ordner) und prüft Siegel, Kette, Manifest und Anker.
pub fn paket_pruefen(paket: &[u8], siegel: &Siegel, anker: &[Anker], geraet: &str, identitaet: &age::x25519::Identity, ziel: &Path) -> Result<String, String> {
    if !siegel_ok(siegel, geraet) {
        return Err("Signatur des Siegels ist falsch oder stammt von einem anderen Gerät".into());
    }
    if sha256_hex(paket) != siegel.paket_sha256 {
        return Err("Paket wurde verändert (Hash passt nicht zum Siegel)".into());
    }
    let klar = age::decrypt(identitaet, paket).map_err(|e| format!("Entschlüsselung: {e}"))?;
    if fs::create_dir_all(ziel).and_then(|_| fs::read_dir(ziel)).map_err(|e| e.to_string())?.next().is_some() {
        return Err("Zielordner ist nicht leer".into());
    }
    let mut z = zip::ZipArchive::new(Cursor::new(klar)).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let n = f.name().to_string();
        if n.contains(['/', '\\', ':']) || n.contains("..") {
            return Err(format!("Unzulässiger Dateiname im Paket: {n}"));
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b).map_err(|e| e.to_string())?;
        fs::write(ziel.join(&n), b).map_err(|e| e.to_string())?;
    }
    let k = ordner_pruefen(ziel)?;
    if k.kopf != siegel.kopf || k.eintraege != siegel.eintraege {
        return Err("Hash-Kette im Paket passt nicht zum Siegel".into());
    }
    let log = crate::ablage::eintraege(ziel);
    let mut letzter = 0;
    for a in anker {
        if !anker_ok(a, geraet) || a.tresor_id != siegel.tresor_id {
            return Err(format!("Anker {} hat keine gültige Signatur für diese Sitzung", a.nr));
        }
        let e = log.iter().find(|e| e.nr == a.nr);
        if e.map(|e| &e.hash) != Some(&a.kopf) {
            return Err(format!("Anker {} widerspricht der Kette: Protokoll wurde nach dem Verankern neu geschrieben", a.nr));
        }
        letzter = letzter.max(a.nr);
    }
    if letzter != siegel.eintraege as i64 {
        return Err("Der Anker zum letzten Eintrag fehlt".into());
    }
    Ok(format!("{} Einträge, {} Anker, Kette, Manifest und Siegel stimmen", k.eintraege, anker.len()))
}

// ---------- Vorführung: Abschluss zeigen und angreifen ----------
#[derive(Clone, Debug)]
pub struct Pruefpunkt {
    pub name: &'static str,
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Angriff {
    pub versuch: &'static str,
    pub erkannt: bool,
    pub text: String,
}

impl Tresor {
    fn anker_laden(&self, d: &Demo, tid: &str) -> Vec<Anker> {
        fs::read_dir(d.ordner.join("anker").join(tid))
            .map(|r| r.flatten().filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok()).collect())
            .unwrap_or_default()
    }

    fn demo_paket(&self, d: &Demo, paket: &[u8], s: &Siegel) -> Result<String, String> {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        paket_pruefen(paket, s, &self.anker_laden(d, &s.tresor_id), &self.geraet_id(), &d.schluessel, &tmp.path().join("paket"))
    }

    /// Rechnet jeden Punkt des Abschlusses wirklich nach.
    pub fn pruefliste(&self, dir: &Path) -> Vec<Pruefpunkt> {
        let Some(s) = siegel_lesen(dir) else { return vec![] };
        let mut v = vec![];
        let mut p = |name, r: Result<String, String>| {
            let ok = r.is_ok();
            v.push(Pruefpunkt { name, ok, text: r.unwrap_or_else(|e| e) });
        };
        let k = pruefe_kette(&dir.join("protokoll.jsonl"));
        p("Protokoll geschlossen", match (k.ok, k.kopf == s.kopf) {
            (true, true) => Ok(format!("{} Einträge, der letzte ist der Abschluss", k.eintraege)),
            (true, false) => Err("Kette ist in sich stimmig, passt aber nicht zum Siegel: neu geschrieben".into()),
            _ => Err(k.fehler.join("; ")),
        });
        p("Alle Dateien gebunden", ordner_pruefen(dir).map(|_| format!("{} Dateien, auch die Rohausgaben des Modells", dateien(dir).map(|d| d.len()).unwrap_or(0))));
        p("Signatur gültig", if siegel_ok(&s, &self.geraet_id()) { Ok(format!("Gerät {}…", &s.geraet[..12])) } else { Err("Signatur passt nicht".into()) });
        let Some(d) = &self.demo else {
            p("Im Tresor abgelegt", Ok(format!("Version {}", s.version)));
            return v;
        };
        let datei = d.ordner.join(&s.paket);
        p("Verschlüsseltes Paket unverändert", fs::read(&datei).map_err(|_| "Paket fehlt im Tresor".into()).and_then(|b| self.demo_paket(d, &b, &s)));
        p("Tresor schreibgeschützt", match fs::metadata(&datei) {
            Ok(m) if m.permissions().readonly() => Ok("Simulation; im Echtbetrieb Objektlock".into()),
            _ => Err("Schreibschutz fehlt".into()),
        });
        v
    }

    /// Greift eine KOPIE an (Ausnahme „ueberschreiben“: öffnet die echte Datei zum Schreiben, ändert aber nichts).
    pub fn angreifen(&self, dir: &Path, art: &str) -> Result<Angriff, String> {
        let s = siegel_lesen(dir).ok_or("Die Sitzung ist noch nicht versiegelt.")?;
        let d = self.demo.as_ref().ok_or("Nur im Vorführmodus.")?;
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let kopie = tmp.path().join("sitzung");
        crate::ablage::kopiere(dir, &kopie).map_err(|e| e.to_string())?;
        let als = |versuch, r: Result<String, String>| match r {
            Ok(t) => Angriff { versuch, erkannt: false, text: t },
            Err(t) => Angriff { versuch, erkannt: true, text: t },
        };
        Ok(match art {
            "datei" => {
                let n = dateien(&kopie)?.into_iter().find(|n| n == "agent_rohausgaben.jsonl").ok_or("Keine Rohausgaben")?;
                let mut f = OpenOptions::new().append(true).open(kopie.join(n)).map_err(|e| e.to_string())?;
                f.write_all(b"{}\n").map_err(|e| e.to_string())?;
                let allein = pruefe_kette(&kopie.join("protokoll.jsonl")).ok;
                als("Rohausgabe des Modells nachträglich ergänzt", ordner_pruefen(&kopie).map(|_| "nicht erkannt".into())).mit(if allein { "Die Hash-Kette allein hätte es nicht bemerkt." } else { "" })
            }
            "kette" => {
                let p = kopie.join("protokoll.jsonl");
                let mut prev = crate::protokoll::GENESIS.to_string();
                let mut out = String::new();
                for (i, l) in fs::read_to_string(&p).map_err(|e| e.to_string())?.lines().enumerate() {
                    let mut e: serde_json::Map<String, Value> = serde_json::from_str(l).map_err(|e| e.to_string())?;
                    if i == 0 {
                        e.insert("text".into(), "gefälscht".into());
                    }
                    e.insert("prev_hash".into(), prev.into());
                    prev = crate::protokoll::eintrag_hash(&e);
                    e.insert("hash".into(), prev.clone().into());
                    out.push_str(&format!("{}\n", crate::pyjson::py(&Value::Object(e))));
                }
                fs::write(&p, out).map_err(|e| e.to_string())?;
                let k = pruefe_kette(&p);
                let r = if k.kopf == s.kopf { Ok("nicht erkannt".into()) } else { Err("Das Kettenende passt nicht zum signierten Siegel".into()) };
                als("Protokoll gefälscht und alle Hashes neu berechnet", r).mit(if k.ok { "Die Hash-Kette allein sah intakt aus." } else { "" })
            }
            "paket" => {
                let mut b = fs::read(d.ordner.join(&s.paket)).map_err(|e| e.to_string())?;
                let m = b.len() / 2;
                b[m] ^= 1;
                als("Ein einziges Bit im Paket verändert", self.demo_paket(d, &b, &s))
            }
            "ueberschreiben" => {
                let r = OpenOptions::new().write(true).open(d.ordner.join(&s.paket)).map(|_| "Datei ließ sich öffnen".to_string());
                als("Abgelegtes Paket überschreiben", r.map_err(|_| "Zugriff verweigert, das Paket ist schreibgeschützt (Simulation)".into()))
            }
            _ => return Err("Unbekannter Angriff.".into()),
        })
    }
}

impl Angriff {
    fn mit(mut self, zusatz: &str) -> Self {
        if !zusatz.is_empty() {
            self.text = format!("{}. {zusatz}", self.text.trim_end_matches('.'));
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sigv4_wie_aws_beispiel() {
        // Offizielles Beispiel "GET Object" aus der AWS-Dokumentation
        let leer = sha256_hex(b"");
        let mut k = BTreeMap::new();
        k.insert("host".to_string(), "examplebucket.s3.amazonaws.com".to_string());
        k.insert("range".into(), "bytes=0-9".into());
        k.insert("x-amz-content-sha256".into(), leer.clone());
        k.insert("x-amz-date".into(), "20130524T000000Z".into());
        let a = sigv4("GET", "/test.txt", &k, &leer, "AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "us-east-1", "20130524T000000Z");
        assert!(a.ends_with("f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"), "{a}");
    }
    #[test]
    fn unverschluesselt_nur_lokal() {
        assert!(url_pruefen("http://127.0.0.1:9000").is_ok());
        assert!(url_pruefen("https://s3.bank.test").is_ok());
        assert!(url_pruefen("http://s3.bank.test").is_err());
        assert!(url_pruefen("http://127.0.0.1.angreifer.test").is_err());
        assert!(url_pruefen("http://127.0.0.1@angreifer.test:80").is_err());
    }
}
