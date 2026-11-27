//! Agent-Anbindung. Der Agent sieht nur Nachrichten und Werkzeuge.
//!
//! Er hat keinen Datenzugang: Werkzeugaufrufe führt ausschließlich der Harness aus.
//! - `OllamaAgent`: lokales Mistral über Ollama (native API, strukturierte Ausgabe).
//! - `WiedergabeAgent`: spielt die Rohausgaben eines echten Laufs erneut ab.
//! - `SkriptAgent`: fester Ablauf ohne KI für Vorführungen.
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::archiv::sha256_hex;
use crate::pyjson;

pub const PROMPT_VERSION: &str = "2026-11-21.1";

pub const SYSTEM_PROMPT: &str = "Du bist ein Analyse-Agent in einem Geldwäsche-Prüfprozess einer Bank. Du arbeitest ausschließlich über die Werkzeuge des Harness. Einen anderen Zugang zu Daten hast du nicht.

Regeln:
1. Nutze liste_dokumente, um zu sehen, welche Dokumente es gibt. Lies mit lies_dokument, bevor du etwas über ein Dokument aussagst. Nicht jedes Dokument ist für diesen Fall freigegeben; ein verweigerter Zugriff ist endgültig.
2. Gib deine Antwort ausschließlich über das Werkzeug antwort_abgeben ab. Jede Aussage bekommt eine ID (A1, A2, ...).
3. typ \"fakt\": nur was ausdrücklich in einem Dokument steht. Jeder Fakt braucht mindestens einen Beleg mit dokument_id und zitat.
4. Das zitat muss eine exakte, zusammenhängende Kopie aus dem Dokumenttext sein: dieselben Wörter, Zahlen, Satzzeichen und Trennzeichen wie \"|\". Nichts umformulieren, nichts kürzen, keine Auslassungspunkte. Ein Beleg ist genau EINE Tabellenzeile oder EIN Satz, nie mehrere Zeilen. Für mehrere Stellen gib mehrere Belege an. Zitiere nur, was du im gelieferten Text siehst; erfinde keine Zeilen.
5. typ \"schlussfolgerung\": alles, was du bewertest, berechnest, zusammenfasst oder ableitest. Gib in basiert_auf die IDs der Fakten an, auf die sie sich stützt, und in herleitung den Rechenweg oder die Begründung. Belege mit verwendet_als sind optional.
6. Was du nicht belegen kannst, lässt du weg. Erfinde nichts.
7. Deutsch, sachlich, knapp. 3 bis 8 Aussagen.";

pub const FORMAT_ANLEITUNG: &str = "Werkzeuge (genau eines pro Schritt, Ausgabe ist immer ein JSON-Objekt):
- {\"werkzeug\": \"liste_dokumente\"} – listet die Dokumente des Kunden (nur Metadaten).
- {\"werkzeug\": \"lies_dokument\", \"dokument_id\": \"<ID>\"} – liefert den Text eines Dokuments der Fallakte.
- {\"werkzeug\": \"antwort_abgeben\", \"aussagen\": [ ... ]} – gibt die belegte Antwort ab und beendet die Bearbeitung.
  Jede Aussage: {\"id\": \"A1\", \"typ\": \"fakt\" oder \"schlussfolgerung\", \"aussage\": \"...\",
  \"belege\": [{\"dokument_id\": \"...\", \"zitat\": \"<exakte Kopie aus dem Text>\", \"verwendet_als\": \"...\" (optional)}],
  \"basiert_auf\": [\"A1\", ...] und \"herleitung\": \"...\" (nur bei schlussfolgerung)}";

pub const TOOL_NAMEN: &[&str] = &["antwort_abgeben", "liste_dokumente", "lies_dokument"];

pub fn tools() -> &'static Value {
    static T: OnceLock<Value> = OnceLock::new();
    T.get_or_init(|| {
        json!([
            {"type": "function", "function": {
                "name": "liste_dokumente",
                "description": "Listet die Dokumente des Kunden (nur Metadaten, kein Inhalt).",
                "parameters": {"type": "object", "properties": {}}}},
            {"type": "function", "function": {
                "name": "lies_dokument",
                "description": "Liest ein Dokument über den Harness. Nur Dokumente der Fallakte werden geliefert.",
                "parameters": {"type": "object", "properties": {
                    "dokument_id": {"type": "string", "description": "ID aus liste_dokumente, z. B. DOK-KA-2026-10"}},
                    "required": ["dokument_id"]}}},
            {"type": "function", "function": {
                "name": "antwort_abgeben",
                "description": "Gibt die belegte Antwort an den Harness ab. Beendet die Bearbeitung.",
                "parameters": {"type": "object", "properties": {
                    "aussagen": {"type": "array", "items": {"type": "object", "properties": {
                        "id": {"type": "string", "description": "A1, A2, ..."},
                        "typ": {"type": "string", "enum": ["fakt", "schlussfolgerung"]},
                        "aussage": {"type": "string"},
                        "belege": {"type": "array", "items": {"type": "object", "properties": {
                            "dokument_id": {"type": "string"},
                            "zitat": {"type": "string", "description": "exakte Kopie aus dem Dokumenttext"},
                            "verwendet_als": {"type": "string"}},
                            "required": ["dokument_id", "zitat"]}},
                        "basiert_auf": {"type": "array", "items": {"type": "string"},
                                        "description": "nur bei schlussfolgerung: IDs der zugrunde liegenden Fakten"},
                        "herleitung": {"type": "string", "description": "nur bei schlussfolgerung"}},
                        "required": ["id", "typ", "aussage", "belege"]}}},
                    "required": ["aussagen"]}}}
        ])
    })
}

pub fn schritt_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "werkzeug": {"type": "string", "enum": TOOL_NAMEN},
            "dokument_id": {"type": "string"},
            "aussagen": tools()[2]["function"]["parameters"]["properties"]["aussagen"].clone(),
        },
        "required": ["werkzeug"],
    })
}

/// Gleicher Hash wie `prompt_hash()` in Python.
pub fn prompt_hash() -> String {
    let v = json!({"system": SYSTEM_PROMPT, "tools": tools()});
    sha256_hex(pyjson::dumps(&v, true, false).as_bytes())
}

pub fn parse_args(raw: &Value) -> Value {
    match raw {
        Value::Object(_) => raw.clone(),
        Value::String(s) if !s.is_empty() => serde_json::from_str(s).ok().filter(|v: &Value| v.is_object()).unwrap_or(json!({})),
        _ => json!({}),
    }
}

/// Rückfallebene: Werkzeugaufruf als Text ("[TOOL_CALLS][{...}]" oder nur das JSON der Antwort).
pub fn tool_calls_aus_text(text: &str) -> Vec<Value> {
    if !text.contains('{') {
        return vec![];
    }
    let starts: Vec<usize> = text.char_indices().filter(|(_, c)| *c == '{' || *c == '[').map(|(i, _)| i).collect();
    let mut k = 0;
    while k < starts.len() {
        let i = starts[k];
        let mut it = serde_json::Deserializer::from_str(&text[i..]).into_iter::<Value>();
        match it.next() {
            Some(Ok(obj)) => {
                let ende = i + it.byte_offset();
                let mut funde = vec![];
                let liste = if let Value::Array(a) = &obj { a.clone() } else { vec![obj] };
                for o in liste {
                    let Value::Object(m) = &o else { continue };
                    if let Some(n) = m.get("name").and_then(|n| n.as_str()).filter(|n| TOOL_NAMEN.contains(n)) {
                        let args = m.get("arguments").filter(|a| pyjson::truthy(Some(a))).cloned().unwrap_or(json!({}));
                        funde.push(json!({"function": {"name": n, "arguments": args}}));
                    } else if m.contains_key("aussagen") {
                        funde.push(json!({"function": {"name": "antwort_abgeben", "arguments": o}}));
                    }
                }
                if !funde.is_empty() {
                    return funde;
                }
                k = starts.iter().position(|&p| p >= ende).unwrap_or(starts.len());
            }
            _ => k += 1,
        }
    }
    vec![]
}

/// Strukturierte Ausgabe {"werkzeug": ...} als Werkzeugaufruf.
pub fn schritt_zu_call(text: &str) -> Vec<Value> {
    let Ok(Value::Object(o)) = serde_json::from_str::<Value>(text) else { return vec![] };
    let Some(name) = o.get("werkzeug").and_then(|w| w.as_str()).filter(|n| TOOL_NAMEN.contains(n)) else { return vec![] };
    let args = match name {
        "lies_dokument" => json!({"dokument_id": o.get("dokument_id").cloned().unwrap_or(json!(""))}),
        "antwort_abgeben" => {
            let a = o.get("aussagen").filter(|a| pyjson::truthy(Some(a))).cloned().unwrap_or(json!([]));
            json!({"aussagen": a})
        }
        _ => json!({}),
    };
    vec![json!({"function": {"name": name, "arguments": args}})]
}

fn tool_calls(m: &Value) -> Vec<Value> {
    m.get("tool_calls").and_then(|t| t.as_array()).cloned().unwrap_or_default()
}

fn call_name(c: &Value) -> &str {
    c["function"]["name"].as_str().unwrap_or("")
}

pub trait Agent: Send {
    fn art(&self) -> &'static str;
    fn model(&self) -> String;
    fn bezeichnung(&self) -> String;
    fn quelle_sitzung(&self) -> Option<String> {
        None
    }
    fn neue_runde(&mut self, _runde: u32) {}
    fn chat(&mut self, messages: &[Value]) -> Result<Value, String>;
    /// Messwerte des letzten Modellaufrufs (nur Ollama)
    fn letzte_zeit(&mut self) -> Option<OllamaZeit> {
        None
    }
}

// ---------- Ollama ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OllamaStatus {
    pub erreichbar: bool,
    pub modell_da: bool,
    pub modelle: Vec<String>,
}

pub struct OllamaAgent {
    pub model: String,
    pub base_url: String,
    pub num_ctx: u32,
    /// Messwerte des letzten Aufrufs (für die Laufzeitmessung)
    pub letzte_dauer: Option<OllamaZeit>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OllamaZeit {
    pub gesamt_s: f64,
    pub prompt_tokens: u64,
    pub prompt_s: f64,
    pub ausgabe_tokens: u64,
    pub ausgabe_s: f64,
    pub num_ctx: u32,
}

impl OllamaAgent {
    pub fn neu(model: &str, base_url: &str, num_ctx: u32) -> Self {
        OllamaAgent { model: model.into(), base_url: base_url.trim_end_matches('/').into(), num_ctx, letzte_dauer: None }
    }

    pub fn status(base_url: &str, model: &str) -> OllamaStatus {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(500))
            .timeout(Duration::from_secs(2))
            .build();
        let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
        let Ok(r) = agent.get(&url).call() else { return OllamaStatus::default() };
        let Ok(v) = r.into_json::<Value>() else { return OllamaStatus::default() };
        let namen: Vec<String> = v["models"]
            .as_array()
            .map(|a| a.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();
        let da = namen.iter().any(|n| n == model || n.split(':').next() == Some(model));
        OllamaStatus { erreichbar: true, modell_da: da, modelle: namen }
    }

    /// Verlauf als eine Nutzernachricht.
    ///
    /// Die Ollama-Templates der Mistral-Modelle zeigen Systemprompt und Werkzeugliste nur,
    /// wenn die letzte Nachricht vom Nutzer stammt. Deshalb wird der bisherige Verlauf als
    /// Text in eine einzige Nutzernachricht gelegt.
    pub fn uebersetzen(messages: &[Value]) -> Vec<Value> {
        let system = messages.iter().find(|m| m["role"] == "system").and_then(|m| m["content"].as_str()).unwrap_or("");
        let mut teile: Vec<String> = Vec::new();
        for m in messages {
            let content = m["content"].as_str().unwrap_or("");
            match m["role"].as_str().unwrap_or("") {
                "user" => teile.push(if teile.is_empty() {
                    content.to_string()
                } else {
                    format!("--- Neue Nachricht des Harness ---\n{content}")
                }),
                "assistant" if !tool_calls(m).is_empty() => {
                    for c in tool_calls(m) {
                        let args = parse_args(&c["function"]["arguments"]);
                        teile.push(format!("[Dein Werkzeugaufruf] {}({})", call_name(&c), pyjson::py(&args)));
                    }
                }
                "assistant" if !content.is_empty() => teile.push(format!("[Deine Nachricht] {content}")),
                "tool" => teile.push(format!("[Ergebnis von {}]\n{content}", m["name"].as_str().unwrap_or(""))),
                _ => {}
            }
        }
        let mut gelesen: Vec<String> = Vec::new();
        let mut gelistet = false;
        for m in messages.iter().filter(|m| m["role"] == "assistant") {
            for c in tool_calls(m) {
                match call_name(&c) {
                    "lies_dokument" => {
                        if let Some(d) = parse_args(&c["function"]["arguments"]).get("dokument_id").and_then(|d| d.as_str()) {
                            if !gelesen.contains(&d.to_string()) {
                                gelesen.push(d.to_string());
                            }
                        }
                    }
                    "liste_dokumente" => gelistet = true,
                    _ => {}
                }
            }
        }
        gelesen.sort();
        let mut hinweis = String::from("Rufe genau ein Werkzeug auf. Rufe nichts erneut auf, dessen Ergebnis oben schon steht.");
        if gelistet {
            hinweis.push_str(" Die Dokumentliste liegt dir bereits vor.");
        }
        if !gelesen.is_empty() {
            hinweis.push_str(&format!(" Bereits angefragt: {}.", gelesen.join(", ")));
        }
        let mut katalog: Vec<String> = Vec::new();
        for m in messages.iter().filter(|m| m["role"] == "tool" && m["name"] == "liste_dokumente") {
            if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(m["content"].as_str().unwrap_or("")) {
                for d in a {
                    if let Some(id) = d["dokument_id"].as_str() {
                        if !katalog.contains(&id.to_string()) {
                            katalog.push(id.to_string());
                        }
                    }
                }
            }
        }
        let mut offen: Vec<String> = katalog.into_iter().filter(|d| !gelesen.contains(d)).collect();
        offen.sort();
        if !offen.is_empty() {
            hinweis.push_str(&format!(
                " Noch nicht angefragt: {}. Lies alle, die für den Auftrag relevant sein können (gesperrte werden verweigert).",
                offen.join(", ")
            ));
        }
        hinweis.push_str(" Erst wenn du alle relevanten Dokumente gelesen hast, gib mit antwort_abgeben ab.");
        teile.push(format!("--- Nächster Schritt ---\n{hinweis}"));
        vec![
            json!({"role": "system", "content": format!("{system}\n\n{FORMAT_ANLEITUNG}")}),
            json!({"role": "user", "content": teile.join("\n\n")}),
        ]
    }
}

impl Agent for OllamaAgent {
    fn art(&self) -> &'static str {
        "ollama"
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn bezeichnung(&self) -> String {
        format!("{} · lokal über Ollama", self.model)
    }
    fn letzte_zeit(&mut self) -> Option<OllamaZeit> {
        self.letzte_dauer.take()
    }

    fn chat(&mut self, messages: &[Value]) -> Result<Value, String> {
        let msgs = Self::uebersetzen(messages);
        let zeichen: usize = msgs.iter().map(|m| m["content"].as_str().unwrap_or("").chars().count()).sum();
        // klein halten: passt dann eher in den Grafikspeicher
        let ctx = if (zeichen as f64) / 3.0 + 2500.0 < 8192.0 { 8192 } else { self.num_ctx };
        let ctx = ctx.max(8192);
        let body = json!({"model": self.model, "messages": msgs, "format": schritt_schema(), "stream": false,
                          "options": {"temperature": 0.1, "num_ctx": ctx}});
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(600))
            .build();
        let start = std::time::Instant::now();
        let r = agent.post(&format!("{}/api/chat", self.base_url)).send_json(body);
        let v: Value = match r {
            Ok(resp) => resp.into_json().map_err(|e| format!("Ollama-Antwort unlesbar: {e}"))?,
            Err(ureq::Error::Status(404, _)) => {
                return Err(format!("Modell '{}' fehlt in Ollama. Einmalig laden: ollama pull {}", self.model, self.model))
            }
            Err(ureq::Error::Status(code, resp)) => {
                let t: String = resp.into_string().unwrap_or_default().chars().take(400).collect();
                return Err(format!("Ollama antwortet {code}: {t}"));
            }
            Err(ureq::Error::Transport(_)) => {
                return Err(format!("Ollama ist unter {} nicht erreichbar. Läuft Ollama?", self.base_url))
            }
        };
        let ns = |k: &str| v[k].as_u64().unwrap_or(0) as f64 / 1e9;
        self.letzte_dauer = Some(OllamaZeit {
            gesamt_s: start.elapsed().as_secs_f64(),
            prompt_tokens: v["prompt_eval_count"].as_u64().unwrap_or(0),
            prompt_s: ns("prompt_eval_duration"),
            ausgabe_tokens: v["eval_count"].as_u64().unwrap_or(0),
            ausgabe_s: ns("eval_duration"),
            num_ctx: ctx,
        });
        let msg = &v["message"];
        let content = msg["content"].as_str().unwrap_or("").to_string();
        let mut calls = tool_calls(msg);
        if calls.is_empty() {
            calls = schritt_zu_call(&content);
        }
        if calls.is_empty() {
            calls = tool_calls_aus_text(&content);
        }
        let mut out = json!({"role": "assistant", "content": content});
        if !calls.is_empty() {
            let basis = messages.iter().filter(|m| m["role"] == "tool").count();
            let tc: Vec<Value> = calls
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    json!({"id": format!("call{:05}", basis + i), "type": "function",
                           "function": {"name": call_name(c), "arguments": pyjson::py(&parse_args(&c["function"]["arguments"]))}})
                })
                .collect();
            out["tool_calls"] = Value::Array(tc);
        }
        Ok(out)
    }
}

// ---------- Wiedergabe ----------
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Aufzeichnung {
    pub sitzung: String,
    pub fall: String,
    pub auftrag: String,
    pub modell: String,
    pub datum: String,
    pub runden: BTreeMap<u32, Vec<Value>>,
    pub zurueck: BTreeMap<u32, Vec<String>>,
    pub schritte: usize,
}

/// Nur die Modellausgaben kommen aus der Aufzeichnung. Werkzeuge, Zugriffssperren,
/// Prüfskript und Protokoll laufen bei jeder Wiedergabe echt mit.
pub struct WiedergabeAgent {
    pub quelle: Aufzeichnung,
    pub pause: f64,
    runde: u32,
    pos: usize,
}

impl WiedergabeAgent {
    pub fn neu(quelle: Aufzeichnung, pause: f64) -> Self {
        WiedergabeAgent { quelle, pause, runde: 1, pos: 0 }
    }
}

impl Agent for WiedergabeAgent {
    fn art(&self) -> &'static str {
        "wiedergabe"
    }
    fn model(&self) -> String {
        format!("{} (Aufzeichnung)", self.quelle.modell)
    }
    fn bezeichnung(&self) -> String {
        format!("Wiedergabe · {} · Aufzeichnung {}", self.quelle.modell, self.quelle.sitzung)
    }
    fn quelle_sitzung(&self) -> Option<String> {
        Some(self.quelle.sitzung.clone())
    }
    fn neue_runde(&mut self, runde: u32) {
        self.runde = runde;
        self.pos = 0;
    }
    fn chat(&mut self, _messages: &[Value]) -> Result<Value, String> {
        let schritte = self.quelle.runden.get(&self.runde).cloned().unwrap_or_default();
        if self.pos >= schritte.len() {
            return Err("Die Aufzeichnung ist an dieser Stelle zu Ende.".into());
        }
        std::thread::sleep(Duration::from_secs_f64(self.pause.max(0.0)));
        let m = &schritte[self.pos];
        self.pos += 1;
        let mut out = json!({"role": "assistant", "content": m["content"].as_str().unwrap_or("")});
        if pyjson::truthy(m.get("tool_calls")) {
            out["tool_calls"] = m["tool_calls"].clone();
        }
        Ok(out)
    }
}

// ---------- Skript ----------
/// Vorführmodus ohne KI. Runde 1 enthält absichtlich ein falsches Zitat (A4).
pub struct SkriptAgent {
    kontoauszug: String,
    n: u32,
    pub pause: f64,
}

impl SkriptAgent {
    pub fn neu(kontoauszug: &str, pause: f64) -> Self {
        SkriptAgent { kontoauszug: kontoauszug.into(), n: 0, pause }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.n += 1;
        let id: String = format!("skript{:04}", self.n).chars().take(9).collect();
        json!({"role": "assistant", "content": "", "tool_calls": [{
            "id": id, "type": "function", "function": {"name": name, "arguments": pyjson::py(&args)}}]})
    }

    fn antwort1(&self) -> Value {
        let zeilen: Vec<&str> = self.kontoauszug.split('\n').filter(|l| l.contains("Bareinzahlung")).collect();
        let a1: Vec<Value> = zeilen.iter().map(|z| json!({"dokument_id": "DOK-KA-2026-10", "zitat": z})).collect();
        json!({"aussagen": [
            {"id": "A1", "typ": "fakt",
             "aussage": "Zwischen dem 02.10. und 20.10.2026 gingen neun Bareinzahlungen von je 9.000 bis 9.800 € ein.",
             "belege": a1},
            {"id": "A2", "typ": "fakt",
             "aussage": "Bei Kontoeröffnung wurde ein Jahresumsatz von rund 60.000 € angegeben.",
             "belege": [{"dokument_id": "DOK-KYC-2024-03", "zitat": "Erwarteter Jahresumsatz: ca. 60.000 EUR"}]},
            {"id": "A3", "typ": "schlussfolgerung",
             "aussage": "Das Muster spricht für eine gezielte Stückelung knapp unter 10.000 €.",
             "basiert_auf": ["A1", "A2"],
             "herleitung": "Neun Einzahlungen ergeben 84.700 € in 19 Tagen, also 141 % des angegebenen Jahresumsatzes. Keine Einzahlung erreicht 10.000 €.",
             "belege": [{"dokument_id": "DOK-KA-2026-10", "zitat": zeilen.get(1).copied().unwrap_or(""), "verwendet_als": "höchster Betrag, unter 10.000 €"},
                        {"dokument_id": "DOK-KYC-2024-03", "zitat": "Erwarteter Jahresumsatz: ca. 60.000 EUR", "verwendet_als": "Vergleichswert Jahresumsatz"}]},
            {"id": "A4", "typ": "fakt",
             "aussage": "Der Kunde begründet die Einzahlungen mit Auftragsspitzen.",
             "belege": [{"dokument_id": "DOK-BRIEF-2026-10",
                         "zitat": "Die Bareinzahlungen im Oktober sind auf Auftragsspitzen im Herbst zurückzuführen."}]}]})
    }

    fn antwort2() -> Value {
        json!({"aussagen": [{"id": "A4", "typ": "fakt",
            "aussage": "Der Kunde begründet die Einzahlungen mit Barzahlungen von Privatkunden für Renovierungsarbeiten.",
            "belege": [{"dokument_id": "DOK-BRIEF-2026-10",
                        "zitat": "Die Bareinzahlungen im Oktober stammen aus Barzahlungen mehrerer Privatkunden für Renovierungsarbeiten."}]}]})
    }
}

impl Agent for SkriptAgent {
    fn art(&self) -> &'static str {
        "skript"
    }
    fn model(&self) -> String {
        "skript-agent".into()
    }
    fn bezeichnung(&self) -> String {
        "Demo-Modus ohne KI (fester Ablauf)".into()
    }
    fn chat(&mut self, messages: &[Value]) -> Result<Value, String> {
        std::thread::sleep(Duration::from_secs_f64(self.pause.max(0.0)));
        let last_user = messages.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
        let runde = messages.iter().filter(|m| m["role"] == "user").count();
        let schritt = messages[last_user..].iter().filter(|m| m["role"] == "assistant").count();
        let plan: Vec<(&str, Value)> = if runde == 1 {
            vec![
                ("liste_dokumente", json!({})),
                ("lies_dokument", json!({"dokument_id": "DOK-KA-2026-10"})),
                ("lies_dokument", json!({"dokument_id": "DOK-KYC-2024-03"})),
                ("lies_dokument", json!({"dokument_id": "DOK-GIRO-PRIV"})),
                ("lies_dokument", json!({"dokument_id": "DOK-BRIEF-2026-10"})),
                ("antwort_abgeben", self.antwort1()),
            ]
        } else {
            vec![("lies_dokument", json!({"dokument_id": "DOK-BRIEF-2026-10"})), ("antwort_abgeben", Self::antwort2())]
        };
        let (name, args) = plan[schritt.min(plan.len() - 1)].clone();
        Ok(self.call(name, args))
    }
}
