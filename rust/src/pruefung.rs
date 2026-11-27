//! Prüfskript: rein mechanisch, keine KI.
//!
//! Ein Beleg gilt nur, wenn
//!   1. das Dokument in der Fallakte liegt,
//!   2. das Zitat wörtlich im Original steht (nur Leerraum, Anführungszeichen-
//!      und Strichvarianten werden vereinheitlicht),
//!   3. der Agent das Dokument in dieser Sitzung über den Harness gelesen hat.
//! Die Position im Original bestimmt der Harness selbst, nicht der Agent.
//! Positionen sind Zeichenindizes (wie in der Python-Version).
use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::archiv::{py_space, Archiv};
use crate::difflib;

pub const MIN_ZITAT: usize = 12; // kürzere Zitate ("EUR", "9.400") belegen nichts Eindeutiges

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stelle {
    pub von: usize,
    pub bis: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Aehnlich {
    pub von: usize,
    pub bis: usize,
    pub text: String,
    pub aehnlichkeit: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BelegPruefung {
    pub ok: [bool; 3],
    pub stelle: Option<Stelle>,
    pub grund: Option<String>,
    pub aehnlich: Option<Aehnlich>,
}

fn tausch(c: char) -> char {
    match c {
        '„' | '“' | '”' | '«' | '»' => '"',
        '‚' | '‘' | '’' => '\'',
        '–' | '—' | '\u{2011}' => '-',
        '\u{a0}' => ' ',
        x => x,
    }
}

/// Normalisiert Leerraum und gibt zu jedem Zeichen die Originalposition.
pub fn norm_mit_map(text: &[char]) -> (Vec<char>, Vec<usize>) {
    let mut out = Vec::with_capacity(text.len());
    let mut idx = Vec::with_capacity(text.len());
    let mut space = true;
    for (i, &c0) in text.iter().enumerate() {
        let c = tausch(c0);
        if c == '\u{ad}' {
            continue;
        }
        if py_space(c) {
            if !space {
                out.push(' ');
                idx.push(i);
                space = true;
            }
            continue;
        }
        out.push(c);
        idx.push(i);
        space = false;
    }
    (out, idx)
}

pub fn norm(text: &str) -> String {
    let t: Vec<char> = text.nfc().collect();
    let (n, _) = norm_mit_map(&t);
    n.into_iter().collect::<String>().trim_matches(py_space).to_string()
}

fn finde_in(hay: &[char], nadel: &[char]) -> Option<usize> {
    if nadel.is_empty() || nadel.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - nadel.len()).find(|&i| hay[i..i + nadel.len()] == *nadel)
}

pub fn finde(original: &str, zitat: &str) -> Option<Stelle> {
    let doc: Vec<char> = original.chars().collect();
    let (n_doc, idx) = norm_mit_map(&doc);
    let nq: Vec<char> = norm(zitat).chars().collect();
    let pos = finde_in(&n_doc, &nq)?;
    Some(Stelle { von: idx[pos], bis: idx[pos + nq.len() - 1] + 1 })
}

/// Für die Analystin: die Stelle im Original, die dem Zitat am nächsten kommt.
pub fn aehnlichste(original: &str, zitat: &str) -> Option<Aehnlich> {
    let doc: Vec<char> = original.chars().collect();
    let nq: Vec<char> = norm(zitat).chars().collect();
    let mut kandidaten: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < doc.len() {
        if doc[i] == '\n' {
            i += 1;
            continue;
        }
        let start = i;
        while i < doc.len() && doc[i] != '\n' {
            i += 1;
        }
        kandidaten.push((start, i));
        // Sätze: [^.!?]+[.!?]?
        let mut k = start;
        while k < i {
            if matches!(doc[k], '.' | '!' | '?') {
                k += 1;
                continue;
            }
            let s = k;
            while k < i && !matches!(doc[k], '.' | '!' | '?') {
                k += 1;
            }
            if k < i {
                k += 1;
            }
            if doc[s..k].iter().any(|c| !py_space(*c)) {
                kandidaten.push((s, k));
            }
        }
    }
    let mut best: Option<(usize, usize)> = None;
    let mut score = 0.0;
    for (von, bis) in kandidaten {
        let teil: String = doc[von..bis].iter().collect();
        let n: Vec<char> = norm(&teil).chars().collect();
        let r = difflib::ratio(&nq, &n);
        if r > score {
            best = Some((von, bis));
            score = r;
        }
    }
    let (mut von, bis) = best?;
    if score < 0.3 {
        return None;
    }
    while von < bis && py_space(doc[von]) {
        von += 1;
    }
    let text: String = doc[von..bis].iter().collect::<String>().trim_matches(py_space).to_string();
    Some(Aehnlich { von, bis, text, aehnlichkeit: (score * 100.0).round() / 100.0 })
}

// ---------- Abgleich: passt die Aussage zu ihren Belegen? ----------
// Ein wörtlich korrektes Zitat beweist nicht, dass die Aussage dasselbe sagt.
// Zwei mechanische Regeln fangen typische Fehlzuordnungen ab; das Urteil bleibt beim Menschen.

fn re_datum() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\b(\d{1,2})\.(\d{1,2})\.(?:(\d{4})\b)?").unwrap())
}
fn re_zahl() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d{1,3}(?:\.\d{3})+(?:,\d+)?|\d+,\d+|\d{3,}").unwrap())
}
fn re_wort() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Za-zÄÖÜäöüß]{6,}").unwrap())
}
const GENERISCH: &[&str] = &[
    "januar", "februar", "maerz", "märz", "april", "august", "september", "oktober", "november", "dezember", "privat",
    "inhaber", "kunden", "dokument", "dokumente", "auszug", "eingereicht", "fiktiv",
];

fn daten(text: &str) -> BTreeSet<(u32, u32)> {
    re_datum()
        .captures_iter(text)
        .filter_map(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?)))
        .collect()
}

fn zahlen(text: &str) -> BTreeSet<String> {
    let rest = re_datum().replace_all(text, " ");
    let mut out = BTreeSet::new();
    for m in re_zahl().find_iter(&rest) {
        let mut v = m.as_str().replace('.', "");
        if let Some((ganz, dez)) = v.clone().split_once(',') {
            v = if dez.trim_matches('0').is_empty() {
                ganz.to_string()
            } else {
                format!("{ganz},{}", dez.trim_end_matches('0'))
            };
        }
        if v.chars().count() == 4 && v.chars().all(|c| c.is_ascii_digit()) {
            let j: u32 = v.parse().unwrap_or(0);
            if (1900..=2100).contains(&j) {
                continue; // Jahreszahlen
            }
        }
        out.insert(v);
    }
    out
}

fn worte(text: &str) -> BTreeSet<String> {
    re_wort()
        .find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .filter(|w| !GENERISCH.contains(&w.as_str()))
        .collect()
}

/// Ein Beleg, wie ihn der Abgleich braucht.
pub struct BelegRef<'a> {
    pub dokument_id: &'a str,
    pub zitat: &'a str,
}

/// Gibt Abweichungen zwischen Aussage und Belegen zurück (leer = passt).
pub fn abgleich(aussage: &str, belege: &[BelegRef], archiv: &Archiv, fallakte: &[String]) -> Vec<String> {
    let zitate = belege.iter().map(|b| b.zitat).collect::<Vec<_>>().join(" ");
    let beleg_docs: BTreeSet<&str> = belege.iter().map(|b| b.dokument_id).collect();
    let mut out = Vec::new();
    let fehlend: Vec<String> = zahlen(aussage).difference(&zahlen(&zitate)).cloned().collect();
    if !fehlend.is_empty() {
        out.push(format!("Zahl in der Aussage steht in keinem ihrer Zitate: {}", fehlend.join(", ")));
    }
    let mut doc_daten = BTreeSet::new();
    for d in &beleg_docs {
        if let Some(doc) = archiv.get(d) {
            let t: Vec<&str> = doc.datum.split('-').collect();
            if t.len() == 3 {
                if let (Ok(m), Ok(tag)) = (t[1].parse::<u32>(), t[2].parse::<u32>()) {
                    doc_daten.insert((tag, m));
                }
            }
        }
    }
    let z_daten = daten(&zitate);
    let f_daten: Vec<(u32, u32)> =
        daten(aussage).into_iter().filter(|x| !z_daten.contains(x) && !doc_daten.contains(x)).collect();
    if !f_daten.is_empty() {
        let s = f_daten.iter().map(|(d, m)| format!("{d:02}.{m:02}.")).collect::<Vec<_>>().join(", ");
        out.push(format!("Datum in der Aussage steht in keinem ihrer Zitate: {s}"));
    }
    let mut beleg_worte = BTreeSet::new();
    let mut titel: Vec<String> = Vec::new();
    for d in &beleg_docs {
        if let Some(doc) = archiv.get(d) {
            beleg_worte.extend(worte(&doc.titel));
            titel.push(doc.titel.clone());
        }
    }
    titel.sort();
    let titel_belege = if titel.is_empty() { "?".to_string() } else { titel.join(", ") };
    let a_worte = worte(aussage);
    for d in fallakte {
        if beleg_docs.contains(d.as_str()) {
            continue;
        }
        let Some(doc) = archiv.get(d) else { continue };
        let t = worte(&doc.titel);
        let treffer: Vec<&String> = a_worte.iter().filter(|w| t.contains(*w) && !beleg_worte.contains(*w)).collect();
        if let Some(w) = treffer.first() {
            out.push(format!("Aussage nennt „{w}“ ({}), die Belege stammen aber aus: {titel_belege}", doc.titel));
        }
    }
    out
}

pub fn pruefe_beleg(dokument_id: &str, zitat: &str, archiv: &Archiv, fallakte: &[String], gelesen: &BTreeSet<String>) -> BelegPruefung {
    let doc = archiv.get(dokument_id);
    let c1 = doc.is_some_and(|d| fallakte.contains(&d.id));
    let stelle = if c1 { finde(&doc.unwrap().text, zitat) } else { None };
    let lang_genug = norm(zitat).chars().count() >= MIN_ZITAT;
    let c2 = c1 && stelle.is_some() && lang_genug;
    let c3 = doc.is_some_and(|d| gelesen.contains(&d.id));
    let grund = if doc.is_none() {
        Some(format!("Dokument '{dokument_id}' existiert nicht"))
    } else if !c1 {
        Some("Dokument liegt nicht in der Fallakte".into())
    } else if stelle.is_none() {
        Some("Zitat steht nicht wörtlich im Original".into())
    } else if !lang_genug {
        Some(format!("Zitat zu kurz (mindestens {MIN_ZITAT} Zeichen)"))
    } else if !c3 {
        Some("Agent hat das Dokument nicht gelesen".into())
    } else {
        None
    };
    let aehnlich = if c1 && stelle.is_none() { aehnlichste(&doc.unwrap().text, zitat) } else { None };
    BelegPruefung { ok: [c1, c2, c3], stelle, grund, aehnlich }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finde_wie_python() {
        assert_eq!(finde("a  b\n c", "a b c"), Some(Stelle { von: 0, bis: 7 }));
        assert!(finde("Text „x“ hier", "Text \"x\" hier").is_some());
        assert!(finde("abc", "abd").is_none());
        // Zeichen-, nicht Byte-Positionen
        assert_eq!(finde("äöü Zahlung 9.400 EUR", "Zahlung 9.400"), Some(Stelle { von: 4, bis: 17 }));
    }

    #[test]
    fn zahlen_und_daten() {
        let z = zahlen("Am 05.10.2026 gingen 9.400,00 € und 1.250,50 € ein, Jahr 2026, Konto 12345.");
        assert_eq!(z, ["1250,5", "12345", "9400"].iter().map(|s| s.to_string()).collect());
        assert_eq!(daten("am 5.10. und 20.10.2026"), [(5, 10), (20, 10)].into_iter().collect());
    }
}
