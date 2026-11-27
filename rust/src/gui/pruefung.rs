//! Seite: Prüfung (geführt in fünf Schritten) und Archivansicht abgeschlossener Sitzungen.
use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, text::LayoutJob, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, ScrollArea, Stroke, TextFormat, Vec2};

use harness::ablage::ArchivSicht;
use harness::archiv::Fall;
use harness::dienst::{SiegelStand, BEISPIEL};
use harness::protokoll::Eintrag;
use harness::pruefung::BelegPruefung;
use harness::sitzung::{self, status_key, status_text, Antwort, Beleg, Claim, Entwurf, Ergebnis, Nachweis, SitzungRef, MAX_RUNDEN, OFFEN};

use super::faelle::format_box;
use super::stil::{self, fett, klein, kurz, mono, p, Art};
use super::{seitenkopf, Aktion, App, Offen, Route, Tab};

const BEGR_BEISPIEL: &str = "Fakten am Original geprüft. Neun Einzahlungen knapp unter 10.000 € in kurzer Zeit bei 60.000 € Jahresumsatz tragen die Schlussfolgerung. Die Erklärung des Kunden ist ohne Quittungen nicht belegt.";
const CHECKS: [&str; 3] = ["In Fallakte", "Zitat wörtlich", "Vom Agenten gelesen"];

/// Momentaufnahme einer laufenden Sitzung für ein Bild (die Sperre wird sofort wieder frei).
pub struct Sicht {
    pub id: String,
    pub fall: Fall,
    pub modell: String,
    pub busy: bool,
    pub denkt: Option<(String, u64)>,
    pub fehler: Option<String>,
    pub runde: u32,
    pub claims: Vec<Claim>,
    pub antworten: BTreeMap<u32, Antwort>,
    pub log: Vec<Eintrag>,
    pub zugriff: Vec<(String, String)>,
    pub ergebnis: Option<Ergebnis>,
    pub nachweis: Option<Nachweis>,
    pub wiedergabe: Option<(String, Option<Vec<String>>)>,
    pub ordner: String,
    pub dir: PathBuf,
}

impl Sicht {
    fn von(s: &SitzungRef) -> Sicht {
        let g = sitzung::sitzung(s);
        Sicht {
            id: g.id.clone(),
            fall: g.fall.clone(),
            modell: g.agent_bezeichnung.clone(),
            busy: g.busy,
            denkt: g.denkt.as_ref().map(|(t, i)| (t.clone(), i.elapsed().as_secs())),
            fehler: g.fehler.clone(),
            runde: g.runde,
            claims: g.claims.clone(),
            antworten: g.antworten.clone(),
            log: g.log_eintraege().to_vec(),
            zugriff: g.zugriff.clone(),
            ergebnis: g.ergebnis.clone(),
            nachweis: g.nachweis.clone(),
            wiedergabe: g.quelle.as_ref().map(|q| (q.sitzung.clone(), g.wiedergabe_naechste())),
            ordner: g.ordner_text(),
            dir: g.dir.clone(),
        }
    }
    fn claim(&self, id: &str) -> Option<&Claim> {
        self.claims.iter().find(|c| c.id == id)
    }
    fn zugriff_von(&self, d: &str) -> Option<&str> {
        self.zugriff.iter().find(|(x, _)| x == d).map(|(_, w)| w.as_str())
    }
    /// Belege einer Aussage mit Prüfergebnis; Schlussfolgerung ohne eigene Belege: die ihrer Grundlagen.
    fn refs(&self, c: &Claim) -> Vec<(Beleg, Option<BelegPruefung>, String)> {
        let mit = |x: &Claim| -> Vec<(Beleg, Option<BelegPruefung>, String)> {
            x.belege.iter().enumerate().map(|(i, b)| (b.clone(), x.ev.as_ref().and_then(|e| e.per.get(i).cloned()), x.id.clone())).collect()
        };
        if !c.belege.is_empty() {
            return mit(c);
        }
        c.basis().iter().filter_map(|b| self.claim(b)).flat_map(mit).collect()
    }
}

fn status_art(s: &str) -> Art {
    match s {
        "fakt" => Art::Ok,
        "schluss" | "bestaetigt" | "abweichung" => Art::Warn,
        "abgewiesen" => Art::Bad,
        _ => Art::Neutral,
    }
}

fn status_sym(s: &str) -> &'static str {
    match s {
        "fakt" | "bestaetigt" => "✓",
        "schluss" => "?",
        "abgewiesen" => "✕",
        "verworfen" | "ausgeschlossen" => "–",
        "abweichung" => "!",
        _ => "…",
    }
}

fn wer_farbe(w: &str) -> Color32 {
    let c = p();
    match w {
        "Agent" => c.accent_ink,
        "Analystin" => c.info,
        "Prüfskript" => c.ok,
        _ => c.ink2,
    }
}

fn phase_titel(ph: &str) -> &str {
    match ph {
        "auftrag" => "Auftrag",
        "zugriff" => "Zugriffe des Agenten",
        "pruefung" => "Antwort und Prüfung",
        "freigabe" => "Freigabe und Ausführung",
        x => x,
    }
}

impl App {
    fn waehle(&mut self, id: &str, i: usize) {
        self.sitz.sel = Some((id.to_string(), i));
        self.sitz.opened.insert(id.to_string());
        self.sitz.tab = Some(Tab::Beleg);
        self.sitz.zur_marke = true;
    }

    pub fn seite_sitzung(&mut self, ui: &mut egui::Ui) {
        match &self.offen {
            Some(Offen::Live(s)) => {
                let s = Sicht::von(s);
                self.live(ui, s);
            }
            Some(Offen::Archiv(a)) => {
                let a = (**a).clone();
                self.archiv(ui, a);
            }
            None => {}
        }
    }

    fn live(&mut self, ui: &mut egui::Ui, s: Sicht) {
        // Übergang "Agent fertig": wie setState() der Web-Oberfläche
        if self.sitz.war_busy && !s.busy {
            if let Some(l) = self.sitz.loop_id.take() {
                self.waehle(&l, 0);
            } else if !self.sitz.hatte_claims && !s.claims.is_empty() {
                self.sitz.step = Some(1); // erst Zusammenfassung zeigen
            }
            self.sitz.log_unten = true;
        }
        if s.busy && !self.sitz.war_busy {
            self.sitz.log_unten = true;
        }
        self.sitz.war_busy = s.busy;
        if !s.busy {
            // nur im Ruhezustand merken: während der Agent arbeitet, entstehen die Aussagen
            self.sitz.hatte_claims = !s.claims.is_empty();
        }

        let zu = !matches!(self.h.siegel_stand(&s.id), SiegelStand::Offen);
        let st = if zu && !(self.sitz.step == Some(4) && s.ergebnis.is_some()) {
            5
        } else if s.ergebnis.is_some() {
            4
        } else if s.claims.is_empty() {
            1
        } else {
            self.sitz.step.unwrap_or(2)
        };
        let def = match st {
            1 => Tab::Log,
            4 | 5 if s.nachweis.is_some() => Tab::Nachweis,
            5 => Tab::Log,
            _ => Tab::Beleg,
        };
        if self.sitz.tab.is_none() || (self.sitz.tab == Some(Tab::Nachweis) && s.nachweis.is_none()) {
            self.sitz.tab = Some(def);
        }
        let crumbs = [("Fälle", Some(Route::Faelle)), (s.fall.titel.as_str(), Some(Route::Fall(s.fall.id.clone()))), ("Prüfung", None)];
        seitenkopf(ui, &mut self.aktionen, &crumbs, &s.fall.titel, &format!("Sitzung {} · {}", s.id, s.modell));
        stil::stepper(ui, st);
        ui.add_space(8.0);
        if let Some((q, _)) = &s.wiedergabe {
            stil::hinweis_box(Art::Info).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(fett("▶ Wiedergabe"));
                    ui.label("der Aufzeichnung");
                    ui.label(mono(q));
                    ui.label(": Die Modellantworten stammen aus diesem echten Lauf. Dokumentzugriffe, Sperren, Prüfskript und Hash-Kette laufen jetzt echt.");
                });
            });
            ui.add_space(6.0);
        }
        egui::Panel::right("detail").resizable(true).default_size(600.0).min_size(380.0).frame(Frame::new().inner_margin(Margin { left: 16, ..Default::default() })).show(ui, |ui| {
            stil::karte().inner_margin(Margin::same(0)).show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.set_width(ui.available_width());
                self.seiten_tabs(ui, &s.log, s.nachweis.is_some(), false);
                Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                    let tab = self.sitz.tab.unwrap_or(Tab::Beleg);
                    self.sitz.log_unten = false;
                    // Protokoll bleibt unten, solange man nicht selbst hochscrollt
                    let sa = ScrollArea::vertical().id_salt(("seite", format!("{tab:?}"))).auto_shrink([false; 2]).stick_to_bottom(tab == Tab::Log);
                    sa.show(ui, |ui| match tab {
                        Tab::Beleg => self.seite_beleg(ui, &s),
                        Tab::Log => self.seite_log(ui, &s.log, &s.ordner, false),
                        Tab::Antwort => self.seite_antwort(ui, &s),
                        Tab::Nachweis => self.seite_nachweis(ui, s.nachweis.as_ref(), Some(&s)),
                    });
                });
            });
        });
        ScrollArea::vertical().id_salt(("haupt", st)).auto_shrink([false; 2]).show(ui, |ui| {
            stil::karte().show(ui, |ui| {
                ui.set_width(ui.available_width());
                match st {
                    1 => self.schritt_agent(ui, &s),
                    2 => self.schritt_pruefung(ui, &s),
                    3 => self.schritt_freigabe(ui, &s),
                    4 => self.schritt_ergebnis(ui, &s),
                    _ => self.schritt_abschluss(ui, &s),
                }
                if st == 4 && zu {
                    if stil::knopf(ui, "Zum Abschluss", false, true) {
                        self.sitz.step = None;
                    }
                } else if st < 5 && (st > 1 || !s.busy) {
                    self.abschluss(ui, &s.id, s.busy, st == 4);
                }
            });
        });
    }

    fn seiten_tabs(&mut self, ui: &mut egui::Ui, log: &[Eintrag], nachweis: bool, archiv: bool) {
        let c = p();
        let mut tabs: Vec<(Tab, String)> = vec![];
        if !archiv {
            tabs.push((Tab::Beleg, "Beleg".into()));
        }
        tabs.push((Tab::Log, format!("Protokoll  {}", log.len())));
        if !archiv {
            tabs.push((Tab::Antwort, "Antwort".into()));
        }
        if nachweis {
            tabs.push((Tab::Nachweis, "Nachweis".into()));
        }
        Frame::new().inner_margin(Margin { left: 12, right: 12, top: 8, bottom: 0 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (t, name) in tabs {
                    let an = self.sitz.tab == Some(t);
                    let r = ui.add(egui::Button::new(RichText::new(name).color(if an { c.ink } else { c.muted })).fill(Color32::TRANSPARENT).stroke(Stroke::NONE));
                    if an {
                        let rr = r.rect;
                        ui.painter().hline(rr.x_range(), rr.bottom() + 3.0, Stroke::new(2.0, c.accent));
                    }
                    if r.clicked() {
                        self.sitz.tab = Some(t);
                        if t == Tab::Log {
                            self.sitz.log_unten = true;
                        }
                        if t == Tab::Beleg {
                            self.sitz.zur_marke = true;
                        }
                    }
                }
            });
        });
        ui.add(egui::Separator::default().spacing(4.0));
    }

    fn denkt(&self, ui: &mut egui::Ui, s: &Sicht) {
        if let Some((t, sek)) = &s.denkt {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(fett(t));
                ui.label(mono(format!("{sek} s")).color(p().muted));
            });
        }
    }

    // ---------- Schritt: Agent ----------
    fn schritt_agent(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let c = p();
        let titel = if s.busy {
            "Der Agent arbeitet"
        } else if s.fehler.is_some() {
            "Abgebrochen"
        } else {
            "Antwort ist da"
        };
        ui.label(fett(titel).size(18.0));
        ui.label(
            RichText::new(if s.busy {
                "Jeder Zugriff geht über den Harness und wird protokolliert."
            } else if s.fehler.is_some() {
                "Der Fehler steht auch im Protokoll."
            } else {
                "Das Prüfskript hat jeden Beleg am Original geprüft."
            })
            .color(c.muted),
        );
        ui.add_space(6.0);
        if s.busy {
            stil::hinweis_box(Art::Acc).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.denkt(ui, s);
            });
        } else if let Some(e) = &s.fehler {
            stil::hinweis_box(Art::Bad).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Der Agent konnte nicht arbeiten.").color(c.bad));
                ui.label(e);
            });
        } else {
            let n = |k: &str| s.claims.iter().filter(|x| x.status == k).count();
            ui.horizontal(|ui| {
                for (zahl, name, art) in [
                    (s.claims.len(), "Aussagen", Art::Neutral),
                    (n("fakt"), "belegt", Art::Ok),
                    (n("schluss") + n("abweichung"), "zu prüfen", Art::Warn),
                    (n("abgewiesen"), "abgewiesen", Art::Bad),
                ] {
                    let (fg, bg) = art.farben();
                    Frame::new().fill(if art == Art::Neutral { c.surface2 } else { bg }).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                        ui.set_min_width(110.0);
                        ui.vertical(|ui| {
                            ui.label(fett(zahl.to_string()).size(22.0).color(if art == Art::Neutral { c.ink } else { fg }));
                            ui.label(klein(name));
                        });
                    });
                }
            });
        }
        ui.add_space(12.0);
        stil::sec_t(ui, "Verlauf");
        let feed: Vec<&Eintrag> = s.log.iter().filter(|e| e.phase != "auftrag" && e.phase != "freigabe").collect();
        if feed.is_empty() {
            ui.label(klein("Wartet auf den ersten Schritt …"));
        }
        for e in feed {
            let chip = e.chip.as_ref().map(|c| c[0].as_str());
            let art = match chip {
                Some("ok") => Art::Ok,
                Some("bad") => Art::Bad,
                Some("warn") => Art::Warn,
                _ if e.wer == "Agent" => Art::Acc,
                _ => Art::Neutral,
            };
            let sym = match chip {
                Some("ok") => "✓",
                Some("bad") => "✕",
                _ if e.wer == "Prüfskript" => "§",
                _ => "•",
            };
            ui.horizontal_top(|ui| {
                stil::symbol_kreis(ui, sym, art);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 70.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(format!("{} {}", e.wer, e.text)).wrap());
                    if let Some(sub) = &e.sub {
                        ui.add(egui::Label::new(klein(sub)).wrap());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| ui.label(mono(stil::uhr(&e.zeit)).color(c.muted)));
            });
        }
        ui.add_space(12.0);
        stil::sec_t(ui, "Dokumente");
        if let Some(fd) = &self.fall {
            for d in &fd.kurz.dokumente {
                ui.horizontal(|ui| {
                    format_box(ui, d.meta.format.as_deref().unwrap_or("txt"));
                    ui.label(fett(&d.meta.titel).color(if d.fall { c.ink } else { c.muted }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match s.zugriff_von(&d.meta.id) {
                        Some("gelesen") => stil::tag(ui, "gelesen", Art::Ok),
                        Some("verweigert") => stil::tag(ui, "verweigert", Art::Bad),
                        _ if d.fall => stil::tag(ui, "nicht gelesen", Art::Neutral),
                        _ => stil::tag(ui, "gesperrt", Art::Neutral),
                    });
                });
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if !s.busy && s.fehler.is_none() && stil::knopf(ui, "Aussagen prüfen →", true, true) {
                self.sitz.step = Some(2);
                self.sitz.tab = Some(Tab::Beleg);
                if let Some(b) = s.claims.iter().find(|c| c.status == "abgewiesen").or_else(|| s.claims.iter().find(|c| c.status == "schluss")) {
                    self.waehle(&b.id.clone(), 0);
                }
            }
            if s.fehler.is_some() && stil::knopf(ui, "Zurück zum Fall", false, true) {
                self.aktionen.push(Aktion::Go(Route::Fall(s.fall.id.clone())));
            }
        });
    }

    // ---------- Schritt: Prüfung ----------
    fn schritt_pruefung(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let c = p();
        ui.label(fett("Aussagen prüfen").size(18.0));
        ui.label(RichText::new("Klick auf eine Aussage zeigt rechts die Stelle im Original.").color(c.muted));
        ui.add_space(4.0);
        let abgew: Vec<String> = s.claims.iter().filter(|x| x.status == "abgewiesen").map(|x| x.id.clone()).collect();
        if let Some((_, naechste)) = &s.wiedergabe {
            if !s.busy && !abgew.is_empty() {
                stil::hinweis_box(Art::Info).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match naechste {
                        Some(n) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("In der Aufzeichnung wurde als Nächstes");
                                ui.label(fett(n.join(", ")));
                                ui.label("an den Agenten zurückgegeben.");
                                if stil::knopf_klein(ui, &format!("{} zurückgeben", n.join(", ")), true, true) {
                                    self.aktionen.push(Aktion::Zurueck(n.clone()));
                                }
                            });
                        }
                        None => {
                            ui.label("Die Aufzeichnung enthält keine weitere Korrekturrunde. Abgewiesene Aussagen bitte ausschließen.");
                        }
                    }
                });
            }
        }
        let offen: Vec<&Claim> = s.claims.iter().filter(|x| OFFEN.contains(&x.status.as_str())).collect();
        let erledigt = s.claims.len() - offen.len();
        ui.horizontal(|ui| {
            let anteil = if s.claims.is_empty() { 0.0 } else { erledigt as f32 / s.claims.len() as f32 };
            ui.add(egui::ProgressBar::new(anteil).desired_width(220.0).desired_height(8.0).fill(c.accent).corner_radius(CornerRadius::same(4)));
            ui.label(klein(format!("{erledigt} von {} geklärt", s.claims.len())));
        });
        if abgew.len() > 1 && !s.busy && s.runde < MAX_RUNDEN && s.wiedergabe.is_none() {
            stil::hinweis_box(Art::Info).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} Aussagen abgewiesen. In einer Runde korrigieren lassen spart Runden (noch {} von {MAX_RUNDEN}).",
                        abgew.len(),
                        MAX_RUNDEN - s.runde
                    ));
                    if stil::knopf_klein(ui, &format!("Alle {} zurück an den Agenten", abgew.len()), true, true) {
                        self.aktionen.push(Aktion::Zurueck(abgew.clone()));
                    }
                });
            });
        }
        if let Some(e) = &s.fehler {
            stil::hinweis_box(Art::Bad).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(e).color(c.bad));
            });
        }
        if s.busy {
            stil::hinweis_box(Art::Acc).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.denkt(ui, s);
            });
        }
        let gruppe = |app: &mut App, ui: &mut egui::Ui, titel: &str, hint: &str, liste: Vec<&Claim>| {
            if liste.is_empty() {
                return;
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                stil::sec_t(ui, titel);
                stil::tag(ui, liste.len().to_string(), Art::Neutral);
                if !hint.is_empty() {
                    ui.label(klein(hint));
                }
            });
            for x in liste {
                app.karte_aussage(ui, s, x);
            }
        };
        let todo: Vec<&Claim> = s.claims.iter().filter(|x| ["abgewiesen", "abweichung", "schluss", "korrigiert", "neu"].contains(&x.status.as_str())).collect();
        gruppe(self, ui, "Braucht deine Entscheidung", "", todo);
        gruppe(self, ui, "Belegte Fakten", "vom Prüfskript bestätigt", s.claims.iter().filter(|x| x.status == "fakt").collect());
        gruppe(self, ui, "Erledigt", "", s.claims.iter().filter(|x| ["bestaetigt", "verworfen", "ausgeschlossen"].contains(&x.status.as_str())).collect());
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if stil::knopf(ui, "Weiter zur Freigabe →", true, offen.is_empty() && !s.busy) {
                self.sitz.step = Some(3);
            }
            let h = if s.busy {
                "Der Agent korrigiert …".to_string()
            } else if !offen.is_empty() {
                format!("Offen: {}", offen.iter().map(|x| x.id.as_str()).collect::<Vec<_>>().join(", "))
            } else {
                "Alles geklärt.".into()
            };
            ui.label(klein(h));
        });
    }

    fn karte_aussage(&mut self, ui: &mut egui::Ui, s: &Sicht, x: &Claim) {
        let c = p();
        let sel = self.sitz.sel.as_ref().is_some_and(|(id, _)| *id == x.id);
        let mut docs: Vec<String> = vec![];
        for b in &x.belege {
            if !docs.contains(&b.dokument) {
                docs.push(b.dokument.clone());
            }
        }
        let docs = docs.join(", ");
        let ev = x.ev.clone().unwrap_or_default();
        let mehr = s.runde < MAX_RUNDEN;
        let r = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            let hover = ui.response().hovered();
            Frame::new()
                .fill(if sel { c.surface2 } else { c.surface })
                .stroke(Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { c.accent } else if hover { c.line2 } else { c.line }))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin { left: 18, right: 14, top: 12, bottom: 12 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if x.status == "neu" || x.status == "korrigiert" {
                            ui.spinner();
                        } else {
                            stil::symbol_kreis(ui, status_sym(&x.status), status_art(&x.status));
                        }
                        ui.label(mono(&x.id).color(c.ink));
                        ui.label(klein(if x.ist_fakt() { "Fakt" } else { "Schlussfolgerung" }));
                        if !["neu", "korrigiert"].contains(&x.status.as_str()) {
                            stil::tag(ui, status_text(&x.status), status_art(&x.status));
                        }
                        if x.runde > 1 {
                            stil::tag(ui, format!("Runde {}", x.runde), Art::Acc);
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(&x.aussage).size(15.0)).wrap());
                    let meta = match x.status.as_str() {
                        "neu" | "korrigiert" => status_text(&x.status).to_string(),
                        "abweichung" => format!("{docs} · Zitate wörtlich korrekt"),
                        _ if x.ist_fakt() => format!("{docs}{}", if x.belege.len() > 1 { format!(" · {} Stellen", x.belege.len()) } else { String::new() }),
                        _ => format!(
                            "stützt sich auf {}{}",
                            x.basis().join(", "),
                            if x.belege.is_empty() { String::new() } else { format!(" · {} Belege", x.belege.len()) }
                        ),
                    };
                    ui.label(klein(meta));
                    if x.status == "abgewiesen" {
                        ui.add(egui::Label::new(RichText::new(ev.gruende.join("\n")).color(c.bad).size(13.0)).wrap());
                    }
                    if x.status == "abweichung" {
                        ui.add(egui::Label::new(RichText::new(ev.abweichungen.join("\n")).color(c.warn).size(13.0)).wrap());
                    }
                    if !s.busy {
                        let o = self.sitz.opened.contains(&x.id);
                        ui.horizontal_wrapped(|ui| match x.status.as_str() {
                            "abgewiesen" => {
                                if stil::knopf_klein(ui, "Zurück an den Agenten", true, mehr) {
                                    self.aktionen.push(Aktion::Zurueck(vec![x.id.clone()]));
                                }
                                if stil::knopf_klein(ui, "Ausschließen", false, true) {
                                    self.aktionen.push(Aktion::Entscheiden(x.id.clone(), "ausgeschlossen"));
                                }
                                if !mehr {
                                    ui.label(klein(format!("Höchstens {MAX_RUNDEN} Runden")));
                                }
                            }
                            "schluss" => {
                                if stil::knopf_klein(ui, "Bestätigen", true, o) {
                                    self.aktionen.push(Aktion::Entscheiden(x.id.clone(), "bestaetigt"));
                                }
                                if stil::knopf_klein(ui, "Verwerfen", false, o) {
                                    self.aktionen.push(Aktion::Entscheiden(x.id.clone(), "verworfen"));
                                }
                                if !o {
                                    ui.label(klein("Erst die Grundlagen rechts ansehen"));
                                }
                            }
                            "abweichung" => {
                                if stil::knopf_klein(ui, "Zurück an den Agenten", true, mehr) {
                                    self.aktionen.push(Aktion::Zurueck(vec![x.id.clone()]));
                                }
                                if stil::knopf_klein(ui, "Trotzdem bestätigen", false, o) {
                                    self.aktionen.push(Aktion::Entscheiden(x.id.clone(), "bestaetigt"));
                                }
                                if stil::knopf_klein(ui, "Ausschließen", false, true) {
                                    self.aktionen.push(Aktion::Entscheiden(x.id.clone(), "ausgeschlossen"));
                                }
                                if !o {
                                    ui.label(klein("Zum Bestätigen erst die Belege rechts ansehen"));
                                }
                            }
                            "verworfen" if mehr => {
                                if stil::knopf_klein(ui, "Mit Hinweis zurück an den Agenten", false, true) {
                                    self.aktionen.push(Aktion::HinweisFragen(x.id.clone()));
                                }
                            }
                            _ => {}
                        });
                    }
                })
                .response
                .rect
        });
        // farbiger Rand links je Status
        let rect = r.inner;
        let (fg, _) = status_art(&x.status).farben();
        if !matches!(x.status.as_str(), "neu" | "korrigiert") {
            let bar = egui::Rect::from_min_size(rect.min + Vec2::new(1.0, 10.0), Vec2::new(4.0, rect.height() - 20.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), fg);
        }
        if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && x.ev.is_some() {
            self.waehle(&x.id, 0);
        }
        ui.add_space(4.0);
    }

    // ---------- Schritt: Freigabe ----------
    fn schritt_freigabe(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let c = p();
        ui.label(fett("Freigabe").size(18.0));
        ui.label(RichText::new("Nur belegte Fakten und bestätigte Schlussfolgerungen gehen in den Entwurf. Du trägst die Entscheidung.").color(c.muted));
        ui.add_space(6.0);
        let used = s.claims.iter().filter(|x| x.status == "fakt" || x.status == "bestaetigt").count();
        stil::sec_t(ui, &format!("{used} von {} Aussagen werden übernommen", s.claims.len()));
        for x in &s.claims {
            let u = x.status == "fakt" || x.status == "bestaetigt";
            ui.horizontal_top(|ui| {
                stil::symbol_kreis(ui, if u { "✓" } else { "–" }, if !u { Art::Neutral } else if x.ist_fakt() { Art::Ok } else { Art::Warn });
                ui.label(mono(&x.id).color(c.muted));
                ui.add(egui::Label::new(RichText::new(&x.aussage).color(if u { c.ink } else { c.muted }).strikethrough_if(!u)).wrap());
            });
        }
        ui.add_space(8.0);
        ui.label(fett("Begründung"));
        ui.add(egui::TextEdit::multiline(&mut self.sitz.begr).hint_text("Warum gibst du frei? (mindestens 20 Zeichen)").desired_rows(4).desired_width(f32::INFINITY));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if stil::knopf(ui, "Freigeben und Entwurf erstellen", true, self.sitz.begr.trim().chars().count() >= 20) {
                self.aktionen.push(Aktion::Freigeben);
            }
            if stil::knopf(ui, "Zurück", false, true) {
                self.sitz.step = Some(2);
            }
            if s.fall.id == BEISPIEL {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if stil::link(ui, "Beispieltext") {
                        self.sitz.begr = BEGR_BEISPIEL.into();
                    }
                });
            }
        });
    }

    // ---------- Schritt: Ergebnis ----------
    fn schritt_ergebnis(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let c = p();
        stil::hinweis_box(Art::Ok).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("✓ Freigegeben · Entwurf erstellt · Nachweis abgelegt").color(c.ok));
        });
        ui.add_space(8.0);
        if let Some(e) = &s.ergebnis {
            entwurf_zeigen(ui, &e.entwurf);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if stil::knopf(ui, "Im Prüfer ansehen", false, true) {
                self.aktionen.push(Aktion::Go(Route::Pruefer(Some(s.id.clone()))));
            }
            if stil::knopf(ui, "Neue Prüfung zum Fall", false, true) {
                self.aktionen.push(Aktion::Go(Route::Fall(s.fall.id.clone())));
            }
            if stil::knopf(ui, "Ordner öffnen", false, true) {
                self.aktionen.push(Aktion::OrdnerOeffnen(s.dir.clone()));
            }
            ui.label(mono(&s.ordner).color(c.muted));
        });
    }

    // ---------- Schritt: Abschluss ----------
    /// Zeigt, ob die Prüfung sicher geschlossen ist. `haupt`: großer Knopf am Ende der Prüfung.
    fn abschluss(&mut self, ui: &mut egui::Ui, sid: &str, busy: bool, haupt: bool) {
        let c = p();
        let stand = self.h.siegel_stand(sid);
        ui.add_space(12.0);
        match stand {
            SiegelStand::Offen => {
                if !haupt {
                    ui.horizontal(|ui| {
                        if stil::knopf_klein(ui, "Prüfung abschließen", false, !busy) {
                            self.aktionen.push(Aktion::AbschliessenFragen(sid.to_string()));
                        }
                        if self.h.tresor.is_some() {
                            let (nr, fehler) = self.h.ordner(sid).map(|o| harness::tresor::anker_stand(&o)).unwrap_or_default();
                            ui.label(klein(fehler.map(|e| format!("Verankerung gestört: {e}")).unwrap_or_else(|| format!("Protokoll verankert bis Eintrag {nr}"))));
                        }
                    });
                    return;
                }
                stil::hinweis_box(Art::Acc).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett("Noch nicht geschlossen").size(16.0).color(c.accent_ink));
                    ui.add(egui::Label::new("Mit dem Abschluss wird das Protokoll beendet. Alle Dateien werden verschlüsselt, signiert und schreibgeschützt abgelegt.").wrap());
                    if stil::knopf(ui, "Prüfung abschließen und versiegeln", true, !busy) {
                        self.aktionen.push(Aktion::AbschliessenFragen(sid.to_string()));
                    }
                });
            }
            SiegelStand::Laeuft => {
                stil::hinweis_box(Art::Acc).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(fett("Prüfung wird versiegelt …"));
                    });
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
            SiegelStand::Abgeschlossen | SiegelStand::Fehler(_) => {
                let fehler = if let SiegelStand::Fehler(e) = &stand { Some(e.clone()) } else { None };
                let art = if fehler.is_some() { Art::Bad } else { Art::Warn };
                stil::hinweis_box(art).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett("Abgeschlossen, aber nicht versiegelt").size(16.0).color(art.farben().0));
                    ui.add(egui::Label::new(fehler.unwrap_or_else(|| if self.h.tresor.is_some() { "Das Siegel fehlt noch.".into() } else { "Kein Tresor eingerichtet.".into() })).wrap());
                    if self.h.tresor.is_some() && stil::knopf_klein(ui, "Jetzt versiegeln", true, true) {
                        self.aktionen.push(Aktion::Versiegeln(sid.to_string()));
                    }
                });
            }
            SiegelStand::Versiegelt(v) => self.versiegelt(ui, sid, &v),
        }
    }

    fn versiegelt(&mut self, ui: &mut egui::Ui, sid: &str, v: &harness::tresor::Siegel) {
        let c = p();
        let (Some(t), Some(dir)) = (self.h.tresor.clone(), self.h.ordner(sid)) else {
            ui.label("Versiegelt. Zum Nachrechnen fehlt der Tresor.");
            return;
        };
        let punkte = self.sitz.punkte.get_or_insert_with(|| t.pruefliste(&dir)).clone();
        let ok = punkte.iter().all(|x| x.ok);
        let art = if ok { Art::Ok } else { Art::Bad };
        stil::hinweis_box(art).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett(if ok { "🔒 Prüfung sicher geschlossen" } else { "✕ Abschluss verletzt" }).size(20.0).color(art.farben().0));
            ui.label(klein(format!("{} · Siegel {}", stil::wann(&v.zeit), kurz(&v.paket_sha256, 16))));
        });
        ui.add_space(8.0);
        for x in &punkte {
            ui.horizontal_top(|ui| {
                stil::symbol_kreis(ui, if x.ok { "✓" } else { "✕" }, if x.ok { Art::Ok } else { Art::Bad });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(fett(x.name));
                    ui.add(egui::Label::new(klein(&x.text)).wrap());
                });
            });
        }
        if stil::link(ui, "Jetzt neu prüfen") {
            self.sitz.punkte = None;
        }
        if v.simulation {
            ui.add_space(12.0);
            stil::sec_t(ui, "Angriff vorführen");
            ui.add(egui::Label::new(klein("Jeder Versuch läuft wirklich, das Original bleibt unverändert.")).wrap());
            ui.horizontal_wrapped(|ui| {
                for (t, a) in [("Rohausgabe ändern", "datei"), ("Protokoll neu schreiben", "kette"), ("Paket verändern", "paket"), ("Paket überschreiben", "ueberschreiben")] {
                    if stil::knopf_gefahr(ui, t) {
                        self.aktionen.push(Aktion::Angriff(sid.to_string(), a));
                    }
                }
            });
            if let Some(a) = &self.sitz.angriff {
                let art = if a.erkannt { Art::Ok } else { Art::Bad };
                stil::hinweis_box(art).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett(if a.erkannt { "✓ Angriff abgewehrt" } else { "✕ Angriff nicht erkannt" }).color(art.farben().0));
                    ui.add(egui::Label::new(a.versuch).wrap());
                    ui.add(egui::Label::new(klein(&a.text)).wrap());
                });
            }
            ui.add_space(8.0);
            ui.add(egui::Label::new(klein("Vorführmodell: Der Tresor ist ein schreibgeschützter Ordner auf diesem Rechner. Im Echtbetrieb übernimmt ein WORM-Speicher die Sperre.").color(c.muted)).wrap());
        }
    }

    fn schritt_abschluss(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        ui.label(fett("Abschluss").size(18.0));
        ui.label(RichText::new("Die Prüfung ist beendet. Entscheidungen sind nicht mehr möglich.").color(p().muted));
        self.abschluss(ui, &s.id, s.busy, true);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if s.ergebnis.is_some() && stil::knopf(ui, "Ergebnis ansehen", false, true) {
                self.sitz.step = Some(4);
            }
            if stil::knopf(ui, "Neue Prüfung zum Fall", false, true) {
                self.aktionen.push(Aktion::Go(Route::Fall(s.fall.id.clone())));
            }
        });
    }

    // ---------- Detailspalte ----------
    fn seite_beleg(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let c = p();
        let Some((sid, si)) = self.sitz.sel.clone() else {
            ui.label(klein("Klick links auf eine Aussage.\nHier erscheint die Stelle im Original, markiert und mit Prüfergebnis."));
            return;
        };
        let Some(x) = s.claim(&sid).cloned() else { return };
        let Some(ev) = x.ev.clone() else {
            ui.label(klein("Die Aussage wird gerade geprüft."));
            return;
        };
        let liste = s.refs(&x);
        ui.add(egui::Label::new(fett(format!("{} · {}", x.id, x.aussage)).size(15.0)).wrap());
        if let Some(h) = x.herleitung.as_ref().filter(|h| !h.is_empty()) {
            ui.add(egui::Label::new(klein(format!("Herleitung: {h}"))).wrap());
        }
        if liste.is_empty() {
            ui.label(klein("Diese Aussage hat keine Belege."));
            return;
        }
        let i = si.min(liste.len() - 1);
        let (b, pr, aus) = liste[i].clone();
        ui.horizontal_wrapped(|ui| {
            for (k, n) in CHECKS.iter().enumerate() {
                let ok = pr.as_ref().is_some_and(|p| p.ok[k]);
                stil::tag(ui, format!("{} {n}", if ok { "✓" } else { "✕" }), if ok { Art::Ok } else { Art::Bad });
            }
            if x.ist_fakt() && ev.status != "abgewiesen" {
                let abw = !ev.abweichungen.is_empty();
                stil::tag(ui, format!("{} Aussage passt zum Beleg", if abw { "!" } else { "✓" }), if abw { Art::Warn } else { Art::Ok });
            }
        });
        if !ev.abweichungen.is_empty() {
            stil::hinweis_box(Art::Warn).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(ev.abweichungen.join("\n")).color(c.warn)).wrap());
                ui.label(klein("Das Zitat steht wörtlich im Original – prüfe, ob die Aussage wirklich das sagt."));
            });
        }
        ui.add_space(4.0);
        let in_akte = s.fall.fallakte.contains(&b.dokument_id);
        let text = if in_akte { self.h.text(&b.dokument_id) } else { None };
        let sha = self.h.archiv.read().unwrap().get(&b.dokument_id).map(|d| d.sha256.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(fett(&b.dokument));
            if text.is_some() {
                ui.label(klein(format!(
                    "{} · {}",
                    stil::datum(b.datum.as_deref().unwrap_or("")),
                    b.stelle.map(|st| format!("Zeichen {}–{}", st.von, st.bis)).unwrap_or_else(|| "Stelle nicht gefunden".into())
                )));
                ui.label(mono(kurz(&sha, 12)).color(c.muted)).on_hover_text("SHA-256 des Originals");
            }
        });
        if liste.len() > 1 {
            ui.horizontal(|ui| {
                if stil::knopf_klein(ui, "‹", false, true) {
                    self.sitz.sel = Some((sid.clone(), (i + liste.len() - 1) % liste.len()));
                    self.sitz.zur_marke = true;
                }
                ui.label(klein(format!("Stelle {} von {}", i + 1, liste.len())));
                if stil::knopf_klein(ui, "›", false, true) {
                    self.sitz.sel = Some((sid.clone(), (i + 1) % liste.len()));
                    self.sitz.zur_marke = true;
                }
            });
        }
        if b.verwendet_als.is_some() || aus != x.id {
            let t = match &b.verwendet_als {
                Some(v) => format!("Verwendet als: {v} (aus {aus})"),
                None => format!("Grundlage (aus {aus})"),
            };
            ui.label(RichText::new(t).color(c.accent_ink).size(13.0));
        }
        let Some(text) = text else {
            vergleich_box(ui, &b.zitat, pr.as_ref().and_then(|p| p.grund.clone()).unwrap_or_default().as_str(), "Prüfskript");
            return;
        };
        if pr.as_ref().is_some_and(|p| !p.ok[1]) {
            let ae = pr.as_ref().and_then(|p| p.aehnlich.clone());
            let rechts = match &ae {
                Some(a) => format!("„{}“", harness::pruefung::norm(&a.text)),
                None => "keine ähnliche Stelle gefunden".into(),
            };
            let titel = match &ae {
                Some(a) => format!("Ähnlichste Stelle im Original ({} % ähnlich)", (a.aehnlichkeit * 100.0).round()),
                None => "Ähnlichste Stelle im Original".into(),
            };
            vergleich_box(ui, &b.zitat, &rechts, &titel);
        }
        // Markierungen im Original: aktuelle Stelle kräftig, andere Belege desselben Dokuments blass
        let mut bereiche: Vec<(usize, usize, usize, bool)> = liste
            .iter()
            .enumerate()
            .filter(|(_, (bb, _, _))| bb.dokument_id == b.dokument_id)
            .filter_map(|(j, (bb, pp, _))| {
                if let Some(st) = bb.stelle {
                    Some((st.von, st.bis, j, false))
                } else {
                    pp.as_ref().and_then(|p| p.aehnlich.as_ref()).map(|a| (a.von, a.bis, j, true))
                }
            })
            .collect();
        bereiche.sort_by_key(|r| r.0);
        let zeichen: Vec<char> = text.chars().collect();
        // Abschnitte (Text, Stil): 0 normal, 1 andere Marke, 2 aktuelle Marke, 3 aktuelle (nicht gefunden)
        let mut teile: Vec<(String, u8)> = vec![];
        let mut pos = 0;
        for (von, bis, j, bad) in bereiche {
            if von < pos || bis > zeichen.len() {
                continue;
            }
            teile.push((zeichen[pos..von].iter().collect(), 0));
            let stil_nr = if j == i { if bad { 3 } else { 2 } } else { 1 };
            teile.push((zeichen[von..bis].iter().collect(), stil_nr));
            pos = bis;
        }
        teile.push((zeichen[pos..].iter().collect(), 0));
        let font = FontId::new(13.0, FontFamily::Monospace);
        let zur = std::mem::take(&mut self.sitz.zur_marke);
        Frame::new().fill(c.surface2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Originalzeilen nicht umbrechen (Tabellen bleiben lesbar), notfalls seitlich scrollen
            ScrollArea::horizontal().id_salt(("orig", &b.dokument_id)).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let breite = f32::INFINITY;
            let mut zeile = LayoutJob::default();
            let mut hat_aktuell = false;
            let zeige = |ui: &mut egui::Ui, job: &mut LayoutJob, aktuell: &mut bool| {
                let mut j = std::mem::take(job);
                if j.sections.is_empty() {
                    j.append(" ", 0.0, TextFormat { font_id: font.clone(), color: c.ink2, ..Default::default() });
                }
                j.wrap.max_width = breite;
                let r = ui.add(egui::Label::new(j).extend());
                if *aktuell && zur {
                    // senkrecht mittig, seitlich am Zeilenanfang bleiben (Ziel-x = Zeilenanfang + halbe Sichtbreite)
                    let x = r.rect.left() + ui.clip_rect().width() / 2.0;
                    ui.scroll_to_rect(egui::Rect::from_x_y_ranges(x..=x, r.rect.y_range()), Some(egui::Align::Center));
                }
                *aktuell = false;
            };
            for (t, st) in &teile {
                let (bg, fg) = match st {
                    1 => (c.mark_dim, c.ink),
                    2 => (c.mark, c.ink),
                    3 => (c.bad_soft, c.bad),
                    _ => (Color32::TRANSPARENT, c.ink2),
                };
                for (k, stueck) in t.split('\n').enumerate() {
                    if k > 0 {
                        zeige(ui, &mut zeile, &mut hat_aktuell);
                    }
                    if !stueck.is_empty() {
                        if *st >= 2 {
                            hat_aktuell = true;
                        }
                        zeile.append(stueck, 0.0, TextFormat { font_id: font.clone(), color: fg, background: bg, ..Default::default() });
                    }
                }
            }
            zeige(ui, &mut zeile, &mut hat_aktuell);
            });
        });
    }

    pub fn seite_log(&mut self, ui: &mut egui::Ui, log: &[Eintrag], ordner: &str, archiv: bool) {
        let c = p();
        if log.is_empty() {
            ui.label(klein("Hier steht jeder Schritt: wer was wann getan hat."));
            return;
        }
        let mut gelesen: Vec<&str> = log.iter().filter(|e| e.chip.as_ref().is_some_and(|x| x.get(1).map(|s| s.as_str()) == Some("gelesen"))).filter_map(|e| e.dokument.as_deref()).collect();
        gelesen.sort();
        gelesen.dedup();
        let verw = log.iter().filter(|e| e.chip.as_ref().is_some_and(|x| x.get(1).map(|s| s.as_str()) == Some("verweigert"))).count();
        ui.horizontal(|ui| {
            for (n, t) in [(gelesen.len(), "Dokumente gelesen"), (verw, "Zugriff verweigert"), (log.len(), "Einträge")] {
                Frame::new().fill(c.surface2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(fett(n.to_string()).size(16.0));
                        ui.label(klein(t));
                    });
                });
            }
        });
        self.kette_zeigen(ui);
        let mut phase = "";
        for e in log {
            if e.phase != phase {
                phase = &e.phase;
                ui.add_space(6.0);
                stil::sec_t(ui, phase_titel(phase));
            }
            let schlecht = e.wer == "Agent" && e.chip.as_ref().is_some_and(|x| x[0] == "bad");
            Frame::new().fill(if schlecht { c.bad_soft } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(4, 2)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.label(mono(stil::uhr(&e.zeit)).color(c.muted));
                    ui.add_sized([74.0, 18.0], egui::Label::new(fett(&e.wer).size(12.5).color(wer_farbe(&e.wer))));
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 90.0).max(120.0));
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(&e.text).wrap());
                        if let Some(sub) = &e.sub {
                            ui.add(egui::Label::new(klein(sub)).wrap());
                        }
                        if let Some(d) = &e.datei {
                            ui.label(mono(format!("{d} · {}", kurz(e.datei_sha256.as_deref().unwrap_or(""), 12))).size(11.5).color(c.muted));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if let Some(link) = e.link.as_ref().filter(|_| !archiv) {
                            if stil::link(ui, "ansehen") {
                                if link == "nachweis" {
                                    self.sitz.tab = Some(Tab::Nachweis);
                                } else {
                                    self.sitz.tab = Some(Tab::Antwort);
                                    self.sitz.show_runde = link.split(':').nth(1).and_then(|r| r.parse().ok());
                                }
                            }
                        }
                        if let Some(ch) = &e.chip {
                            if ch.len() == 2 {
                                stil::tag(ui, &ch[1], Art::aus(&ch[0]));
                            }
                        }
                    });
                });
            })
            .response
            .on_hover_text(format!("Hash {}", e.hash));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(mono(format!("{ordner}protokoll.jsonl")).color(c.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if stil::link(ui, "Hash-Kette prüfen") {
                    self.aktionen.push(Aktion::Kette);
                }
            });
        });
    }

    fn kette_zeigen(&self, ui: &mut egui::Ui) {
        let Some(k) = &self.sitz.kette else { return };
        let (art, t) = if k.ok {
            (Art::Ok, format!("✓ Hash-Kette intakt · {} Einträge · Kopf {}", k.eintraege, kurz(&k.kopf, 16)))
        } else {
            (Art::Bad, format!("✕ Hash-Kette gebrochen: {}", k.fehler.join("; ")))
        };
        stil::hinweis_box(art).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(t).color(art.farben().0)).wrap());
        });
    }

    /// Steht in einer rechtsbündigen Zeile: daher in umgekehrter Reihenfolge hinzufügen.
    fn roh_umschalter(&mut self, ui: &mut egui::Ui) {
        if ui.selectable_label(self.sitz.raw, "JSON").clicked() {
            self.sitz.raw = true;
        }
        if ui.selectable_label(!self.sitz.raw, "Übersicht").clicked() {
            self.sitz.raw = false;
        }
    }

    fn seite_antwort(&mut self, ui: &mut egui::Ui, s: &Sicht) {
        let runden: Vec<u32> = s.antworten.keys().copied().collect();
        let Some(letzte) = runden.last().copied() else {
            ui.label(klein("Hier erscheint die Antwort des Agenten im festen Format: Aussage, Dokument, Zitat."));
            return;
        };
        let r = self.sitz.show_runde.filter(|x| runden.contains(x)).unwrap_or(letzte);
        let a = &s.antworten[&r];
        ui.horizontal(|ui| {
            ui.label(fett("Antwort des Agenten"));
            if runden.len() > 1 {
                for n in &runden {
                    if ui.selectable_label(*n == r, format!("Runde {n}")).clicked() {
                        self.sitz.show_runde = Some(*n);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.roh_umschalter(ui));
        });
        ui.label(mono(format!("{}{}", s.ordner, a.datei)).color(p().muted));
        if self.sitz.raw {
            let v: Vec<serde_json::Value> = a.aussagen.iter().map(|x| x.lean()).collect();
            json_zeigen(ui, &serde_json::Value::Array(v));
            return;
        }
        for x in &a.aussagen {
            let live = s.claims.iter().find(|c| c.id == x.id && c.runde == r);
            let ersetzt = s.claims.iter().find(|c| c.id == x.id && c.vorher.as_ref().is_some_and(|v| v.runde == r));
            let st = live.map(|l| l.status.clone()).or_else(|| ersetzt.and_then(|e| e.vorher.as_ref().map(|v| v.status.clone())));
            let extra = ersetzt.map(|e| format!("durch Runde {} ersetzt", e.runde)).unwrap_or_default();
            let zeigen = live.cloned().unwrap_or_else(|| x.clone());
            let klickbar = live.is_some_and(|l| l.ev.is_some());
            self.aussage_block(ui, &zeigen, st.as_deref(), klickbar, &extra);
        }
    }

    fn aussage_block(&mut self, ui: &mut egui::Ui, a: &Claim, status: Option<&str>, klickbar: bool, extra: &str) {
        let c = p();
        Frame::new().stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !extra.is_empty() {
                ui.set_opacity(0.6);
            }
            ui.horizontal(|ui| {
                ui.label(mono(&a.id));
                ui.label(klein(if a.ist_fakt() { "Fakt" } else { "Schlussfolgerung" }));
                if let Some(st) = status {
                    stil::tag(ui, status_text(st), status_art(st));
                }
            });
            ui.add(egui::Label::new(&a.aussage).wrap());
            if !extra.is_empty() {
                ui.label(klein(extra));
            }
            if let Some(h) = a.herleitung.as_ref().filter(|h| !h.is_empty()) {
                ui.add(egui::Label::new(klein(format!("Herleitung: {h}"))).wrap());
            }
            let rl = if a.ist_fakt() {
                if a.belege.len() > 1 {
                    format!("{} Belege", a.belege.len())
                } else {
                    "Beleg".into()
                }
            } else {
                format!("Basiert auf {}{}", a.basis().join(", "), if a.belege.is_empty() { String::new() } else { format!(" · {} Belege", a.belege.len()) })
            };
            stil::sec_t(ui, &rl);
            let zeile = |app: &mut App, ui: &mut egui::Ui, k: usize, b: &Beleg| {
                let r = ui.scope_builder(egui::UiBuilder::new().sense(if klickbar { egui::Sense::click() } else { egui::Sense::hover() }), |ui| {
                    let hover = klickbar && ui.response().hovered();
                    Frame::new().fill(if hover { c.sunken } else { c.surface2 }).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(mono(format!("„{}“", b.zitat)).color(c.ink)).wrap());
                        let mut m = format!("{} · {}", b.dokument, stil::datum(b.datum.as_deref().unwrap_or("")));
                        if let Some(st) = b.stelle {
                            m.push_str(&format!(" · Zeichen {}–{}", st.von, st.bis));
                        }
                        ui.label(klein(m));
                        if let Some(v) = &b.verwendet_als {
                            ui.label(RichText::new(format!("verwendet als: {v}")).size(12.5).color(c.accent_ink));
                        }
                    });
                });
                if klickbar && r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    app.waehle(&a.id, k);
                }
            };
            if a.belege.len() > 4 {
                for (k, b) in a.belege.iter().enumerate().take(3) {
                    zeile(self, ui, k, b);
                }
                egui::CollapsingHeader::new(format!("{} weitere Belege", a.belege.len() - 3)).id_salt(("mehr", &a.id, a.runde)).show(ui, |ui| {
                    for (k, b) in a.belege.iter().enumerate().skip(3) {
                        zeile(self, ui, k, b);
                    }
                });
            } else {
                for (k, b) in a.belege.iter().enumerate() {
                    zeile(self, ui, k, b);
                }
            }
        });
        ui.add_space(6.0);
    }

    fn seite_nachweis(&mut self, ui: &mut egui::Ui, n: Option<&Nachweis>, live: Option<&Sicht>) {
        let c = p();
        let Some(n) = n else {
            ui.label(klein("Das Nachweisdokument entsteht bei der Freigabe."));
            return;
        };
        ui.horizontal(|ui| {
            ui.label(fett("Nachweisdokument"));
            if stil::knopf_klein(ui, "Hash-Kette prüfen", false, true) {
                self.aktionen.push(Aktion::Kette);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.roh_umschalter(ui));
        });
        self.kette_zeigen(ui);
        if self.sitz.raw {
            json_zeigen(ui, &serde_json::to_value(n).unwrap_or_default());
            return;
        }
        stil::sec_t(ui, "Auftrag");
        ui.add(egui::Label::new(&n.auftrag).wrap());
        ui.label(klein(format!("Modell {} · Prompt {} · {}", n.modell, n.prompt_version, kurz(&n.prompt_sha256, 12))));
        ui.separator();
        stil::sec_t(ui, "Gelesene Dokumente");
        for d in &n.gelesene_dokumente {
            ui.horizontal(|ui| {
                ui.label(&d.titel);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(mono(kurz(d.sha256.as_deref().unwrap_or(""), 12)).color(c.muted));
                    ui.label(klein(stil::datum(d.datum.as_deref().unwrap_or(""))));
                });
            });
        }
        for d in &n.verweigerte_zugriffe {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&d.dokument).color(c.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| stil::tag(ui, "verweigert", Art::Bad));
            });
        }
        ui.label(klein(format!("Nie gesehen: {}", if n.nie_gesehen.is_empty() { "–".into() } else { n.nie_gesehen.join(", ") })));
        ui.separator();
        stil::sec_t(ui, "Aussagen");
        for a in &n.aussagen {
            let key = status_key(&a.status);
            let klick = live.is_some_and(|s| s.claim(&a.id).is_some_and(|c| c.ev.is_some()));
            let anzeigen = live.and_then(|s| s.claim(&a.id)).cloned().unwrap_or_else(|| a.clone());
            self.aussage_block(ui, &anzeigen, key, klick, "");
        }
        for a in &n.abgewiesen {
            self.aussage_block(ui, a, Some("abgewiesen"), false, &format!("Runde {}, später ersetzt", a.runde));
        }
        ui.separator();
        stil::sec_t(ui, "Freigabe");
        ui.label(format!("{}, {}", n.analystin, stil::wann(&n.freigabe.zeit)));
        ui.add(egui::Label::new(klein(&n.freigabe.begruendung)).wrap());
    }

    // ---------- Archiv ----------
    fn archiv(&mut self, ui: &mut egui::Ui, a: ArchivSicht) {
        let c = p();
        if !matches!(self.sitz.tab, Some(Tab::Log) | Some(Tab::Nachweis)) || (self.sitz.tab == Some(Tab::Nachweis) && a.nachweis.is_none()) {
            self.sitz.tab = Some(if a.nachweis.is_some() { Tab::Nachweis } else { Tab::Log });
        }
        let s = |k: &str| a.auftrag.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let titel = if s("fall_titel").is_empty() { s("fall") } else { s("fall_titel") };
        seitenkopf(ui, &mut self.aktionen, &[("Sitzungen", Some(Route::Sitzungen)), (&a.id, None)], &titel, &format!("Sitzung {} · {} · nur lesen (archiviert)", a.id, s("modell")));
        egui::Panel::right("detail_archiv").resizable(true).default_size(600.0).min_size(380.0).frame(Frame::new().inner_margin(Margin { left: 16, ..Default::default() })).show(ui, |ui| {
            stil::karte().inner_margin(Margin::same(0)).show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.set_width(ui.available_width());
                self.seiten_tabs(ui, &a.log, a.nachweis.is_some(), true);
                Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                    let tab = self.sitz.tab.unwrap_or(Tab::Log);
                    ScrollArea::vertical().id_salt(("archiv_seite", format!("{tab:?}"))).auto_shrink([false; 2]).show(ui, |ui| match tab {
                        Tab::Nachweis => self.seite_nachweis(ui, a.nachweis.as_ref(), None),
                        _ => self.seite_log(ui, &a.log, &a.ordner, true),
                    });
                });
            });
        });
        ScrollArea::vertical().id_salt("archiv_haupt").auto_shrink([false; 2]).show(ui, |ui| {
            stil::karte().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (art, t) = if a.kette.ok { (Art::Ok, "✓ Hash-Kette intakt") } else { (Art::Bad, "✕ Hash-Kette gebrochen") };
                stil::hinweis_box(art).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(fett(t).color(art.farben().0));
                        ui.label(klein(format!("{} Einträge", a.kette.eintraege)));
                    });
                });
                ui.add_space(8.0);
                stil::sec_t(ui, "Auftrag");
                ui.add(egui::Label::new(s("auftrag")).wrap());
                ui.add_space(8.0);
                match &a.entwurf {
                    Some(e) => entwurf_zeigen(ui, e),
                    None => {
                        stil::hinweis_box(Art::Info).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label("Diese Sitzung wurde nicht freigegeben. Es gibt keinen Entwurf.");
                        });
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if stil::knopf(ui, "Im Prüfer ansehen", false, true) {
                        self.aktionen.push(Aktion::Go(Route::Pruefer(Some(a.id.clone()))));
                    }
                    if let Some(o) = self.h.ordner(&a.id) {
                        if stil::knopf(ui, "Ordner öffnen", false, true) {
                            self.aktionen.push(Aktion::OrdnerOeffnen(o));
                        }
                    }
                    ui.label(mono(&a.ordner).color(c.muted));
                });
                self.abschluss(ui, &a.id, false, a.entwurf.is_some());
            });
        });
    }
}

fn vergleich_box(ui: &mut egui::Ui, zitat: &str, rechts: &str, titel: &str) {
    let c = p();
    ui.columns(2, |cols| {
        for (k, col) in cols.iter_mut().enumerate() {
            let (fill, kopf, text) = if k == 0 { (c.bad_soft, "Zitat des Agenten".to_string(), format!("„{zitat}“")) } else { (c.ok_soft, titel.to_string(), rechts.to_string()) };
            Frame::new().fill(fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(col, |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett(kopf).size(11.5).color(c.muted));
                ui.add(egui::Label::new(mono(text).color(c.ink)).wrap());
            });
        }
    });
}

fn json_zeigen(ui: &mut egui::Ui, v: &serde_json::Value) {
    let c = p();
    let t = serde_json::to_string_pretty(v).unwrap_or_default();
    Frame::new().fill(c.sunken).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(mono(t).color(c.ink2)).selectable(true).wrap());
    });
}

pub fn entwurf_zeigen(ui: &mut egui::Ui, e: &Entwurf) {
    let c = p();
    Frame::new().fill(c.surface2).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(fett(&e.titel).size(17.0));
        ui.label(klein(format!("Fall {} · freigegeben durch {} · {}", e.fall, e.erstellt_nach_freigabe_durch, e.hinweis)));
        ui.add_space(6.0);
        for (k, pkt) in e.punkte.iter().enumerate() {
            ui.horizontal_top(|ui| {
                ui.label(fett(format!("{}.", k + 1)));
                ui.horizontal_wrapped(|ui| {
                    ui.label(&pkt.text);
                    ui.label(mono(format!("[{}]", pkt.quellen.iter().map(|q| q.to_string()).collect::<Vec<_>>().join(", "))).color(c.accent_ink));
                    if pkt.typ != "fakt" {
                        stil::tag(ui, "bestätigte Schlussfolgerung", Art::Warn);
                    }
                });
            });
        }
        ui.separator();
        for (k, q) in e.quellen.iter().enumerate() {
            ui.label(klein(format!(
                "[{}] {}, Zeichen {}–{}  {}",
                k + 1,
                q.dokument,
                q.stelle.von,
                q.stelle.bis,
                kurz(q.dokument_sha256.as_deref().unwrap_or(""), 12)
            )));
        }
    });
}

trait Durchgestrichen {
    fn strikethrough_if(self, an: bool) -> Self;
}
impl Durchgestrichen for RichText {
    fn strikethrough_if(self, an: bool) -> Self {
        if an {
            self.strikethrough()
        } else {
            self
        }
    }
}
