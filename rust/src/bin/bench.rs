//! Mess- und Vergleichsprogramm (Konsole).
//!
//!   harness-bench vergleich <ausgabe.json>
//!       Rechnet die Hash-Kette aller Sitzungen nach und spielt jede gültige Aufzeichnung
//!       ab (in einer Kopie). Ergebnis als JSON, zum Vergleich mit der Python-Version.
//!
//!   harness-bench messen <fall> <modell> [num_ctx] <ausgabe.jsonl>
//!       Echter Lauf mit Ollama: Runde 1, danach einmal alle abgewiesenen oder
//!       abweichenden Aussagen zurück. Misst Zeit je Schritt und Zitiergenauigkeit.
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use harness::agent::OllamaAgent;
use harness::dienst::{finde_root, Harness, Konfig, Modus};
use harness::protokoll::pruefe_kette;
use harness::sitzung::{self, SitzungRef};

fn warte(s: &SitzungRef, max: Duration) -> Result<(), String> {
    let t = Instant::now();
    while sitzung::sitzung(s).busy {
        if t.elapsed() > max {
            return Err("Zeitüberschreitung".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn zustand(s: &SitzungRef) -> Value {
    let g = sitzung::sitzung(s);
    json!({
        "runde": g.runde,
        "fehler": g.fehler,
        "zugriff": g.zugriff.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "claims": g.claims.iter().map(|c| {
            let ev = c.ev.clone().unwrap_or_default();
            json!({"id": c.id, "typ": c.typ, "status": c.status,
                   "stellen": c.belege.iter().map(|b| b.stelle.map(|s| json!([s.von, s.bis])).unwrap_or(Value::Null)).collect::<Vec<_>>(),
                   "gruende": ev.gruende, "abweichungen": ev.abweichungen,
                   "aehnlich": ev.per.iter().map(|p| p.aehnlich.as_ref().map(|a| json!([a.von, a.bis, a.aehnlichkeit])).unwrap_or(Value::Null)).collect::<Vec<_>>()})
        }).collect::<Vec<_>>(),
        "log": g.log_eintraege().iter().map(|e| json!([e.wer, e.text, e.sub])).collect::<Vec<_>>(),
    })
}

fn kopiere(von: &Path, nach: &Path) {
    fs::create_dir_all(nach).unwrap();
    for e in fs::read_dir(von).unwrap().flatten() {
        if e.path().is_dir() {
            kopiere(&e.path(), &nach.join(e.file_name()));
        } else {
            fs::copy(e.path(), nach.join(e.file_name())).unwrap();
        }
    }
}

fn vergleich(out: &str) {
    let root = finde_root();
    let echt = Konfig::laden(root.clone()).sitzungen;
    let tmp = tempfile::tempdir().unwrap();
    kopiere(&echt, &tmp.path().join("sitzungen"));
    let mut cfg = Konfig::laden(root);
    cfg.tresor.art = "aus".into();
    cfg.sitzungen = tmp.path().join("sitzungen");
    cfg.pause = 0.0;
    let h = Harness::neu(cfg).unwrap();

    let mut ketten = serde_json::Map::new();
    let mut ordner: Vec<_> = fs::read_dir(&echt).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    ordner.sort();
    for o in &ordner {
        let k = pruefe_kette(&o.join("protokoll.jsonl"));
        ketten.insert(o.file_name().unwrap().to_string_lossy().into(), json!({"ok": k.ok, "eintraege": k.eintraege, "kopf": k.kopf, "fehler": k.fehler}));
    }
    let mut wiedergaben = serde_json::Map::new();
    let faelle: Vec<String> = h.archiv.read().unwrap().faelle.keys().cloned().collect();
    for f in faelle {
        for a in h.aufzeichnungen(&f) {
            let t = Instant::now();
            let s = h.starten(&f, &a.auftrag, Modus::Wiedergabe, Some(&a.sitzung)).unwrap();
            warte(&s, Duration::from_secs(30)).unwrap();
            let mut r = 2;
            while let Some(ids) = a.zurueck.get(&r) {
                sitzung::zurueck(&s, ids, "").unwrap();
                warte(&s, Duration::from_secs(30)).unwrap();
                r += 1;
            }
            let mut z = zustand(&s);
            z["ms"] = json!(t.elapsed().as_millis());
            wiedergaben.insert(a.sitzung.clone(), z);
        }
    }
    let v = json!({"ketten": ketten, "wiedergaben": wiedergaben, "prompt_sha256": harness::agent::prompt_hash()});
    fs::write(out, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    println!("{} Sitzungen, {} Wiedergaben -> {out}", v["ketten"].as_object().unwrap().len(), v["wiedergaben"].as_object().unwrap().len());
}

fn vorladen(url: &str, modell: &str) -> f64 {
    let t = Instant::now();
    let _ = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .build()
        .post(&format!("{url}/api/generate"))
        .send_json(json!({"model": modell, "prompt": "", "keep_alive": "15m"}));
    t.elapsed().as_secs_f64()
}

fn messen(fall: &str, modell: &str, ctx: u32, out: &str) {
    let root = finde_root();
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = Konfig::laden(root);
    cfg.tresor.art = "aus".into();
    cfg.sitzungen = tmp.path().join("sitzungen");
    let url = cfg.ollama_url.clone();
    let h = Harness::neu(cfg).unwrap();
    let laden = vorladen(&url, modell);
    let frage = if fall == harness::dienst::BEISPIEL {
        "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten. Belege jede Aussage mit einer Stelle aus der Fallakte."
    } else {
        "Prüfe den Alarm. Belege jede Aussage mit einer Stelle aus der Fallakte."
    };
    let t0 = Instant::now();
    let s = h.starten_mit(fall, frage, Box::new(OllamaAgent::neu(modell, &url, ctx)), None).unwrap();
    let _ = warte(&s, Duration::from_secs(3600));
    let runde1 = t0.elapsed().as_secs_f64();
    let z1 = zustand(&s);
    let zurueck: Vec<String> = sitzung::sitzung(&s)
        .claims
        .iter()
        .filter(|c| c.status == "abgewiesen" || c.status == "abweichung")
        .map(|c| c.id.clone())
        .collect();
    let mut runde2 = None;
    if !zurueck.is_empty() && sitzung::sitzung(&s).fehler.is_none() {
        let t = Instant::now();
        if sitzung::zurueck(&s, &zurueck, "").is_ok() {
            let _ = warte(&s, Duration::from_secs(3600));
            runde2 = Some(t.elapsed().as_secs_f64());
        }
    }
    let g = sitzung::sitzung(&s);
    let belege: Vec<bool> = g.claims.iter().flat_map(|c| c.ev.iter().flat_map(|e| e.per.iter().map(|p| p.ok[1]))).collect();
    let z1_claims = z1["claims"].as_array().cloned().unwrap_or_default();
    let z1_belege: usize = z1_claims.iter().map(|c| c["stellen"].as_array().map(|a| a.len()).unwrap_or(0)).sum();
    let z1_ok: usize = z1_claims.iter().map(|c| c["stellen"].as_array().map(|a| a.iter().filter(|x| !x.is_null()).count()).unwrap_or(0)).sum();
    let zeile = json!({
        "fall": fall, "modell": modell, "num_ctx": ctx, "laden_s": laden,
        "runde1_s": runde1, "runde2_s": runde2, "fehler": g.fehler,
        "runde1": {"aussagen": z1_claims.len(), "belege": z1_belege, "belege_woertlich": z1_ok,
                   "status": z1_claims.iter().map(|c| json!([c["id"], c["status"]])).collect::<Vec<_>>()},
        "ende": {"status": g.claims.iter().map(|c| json!([c.id, c.status])).collect::<Vec<_>>(),
                 "belege": belege.len(), "belege_woertlich": belege.iter().filter(|b| **b).count()},
        "schritte": g.zeiten,
    });
    let mut f = fs::OpenOptions::new().create(true).append(true).open(out).unwrap();
    writeln!(f, "{}", zeile).unwrap();
    println!("{fall} · {modell} · ctx {ctx}: Runde 1 {runde1:.0} s, Runde 2 {runde2:?} s, Fehler {:?}", g.fehler);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("vergleich") if a.len() == 3 => vergleich(&a[2]),
        Some("messen") if a.len() == 5 => messen(&a[2], &a[3], 8192, &a[4]),
        Some("messen") if a.len() == 6 => messen(&a[2], &a[3], a[4].parse().unwrap_or(8192), &a[5]),
        _ => eprintln!("Aufruf: harness-bench vergleich <aus.json> | messen <fall> <modell> [num_ctx] <aus.jsonl>"),
    }
}
