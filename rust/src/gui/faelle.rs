//! Seiten: Fälle, Neuer Fall, Fall (Auftrag).
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, Vec2};

use harness::archiv::DokWahl;
use harness::dienst::{Modus, BEISPIEL};

use super::stil::{self, fett, klein, kurz, mono, p, Art};
use super::{seitenkopf, Aktion, App, Route};

pub const FRAGE_BEISPIEL: &str = "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten. Belege jede Aussage mit einer Stelle aus der Fallakte.";
pub const FRAGE_STANDARD: &str = "Prüfe den Alarm. Belege jede Aussage mit einer Stelle aus der Fallakte.";

struct ModusZeile {
    modus: Modus,
    ok: bool,
    hinweis: String,
}

/// Formatkürzel als farbiges Kästchen (PDF, DOCX, TXT).
pub fn format_box(ui: &mut egui::Ui, f: &str) {
    let c = p();
    let (fg, bg) = match f {
        "pdf" => (c.bad, c.bad_soft),
        "docx" => (c.info, c.info_soft),
        _ => (c.muted, c.sunken),
    };
    Frame::new().fill(bg).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.set_min_width(30.0);
        ui.label(stil::fett(f.to_uppercase()).size(10.5).color(fg));
    });
}

impl App {
    pub fn seite_faelle(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().id_salt("faelle").auto_shrink([false; 2]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(fett("Fälle").size(24.0));
                    ui.label(RichText::new("Wähle einen Fall und beauftrage den Agenten. Jede Aussage wird am Original geprüft.").color(p().muted));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if stil::knopf(ui, "+ Neuer Fall", true, true) {
                        self.aktionen.push(Aktion::Go(Route::Neu));
                    }
                });
            });
            ui.add_space(12.0);
            if self.faelle.is_empty() {
                stil::karte().show(ui, |ui| {
                    ui.label(fett("Noch keine Fälle"));
                    ui.label("Lege einen Fall an und lade Dokumente hoch.");
                });
                return;
            }
            let breite = ui.available_width();
            let spalten = ((breite / 380.0).floor() as usize).clamp(1, 4);
            let w = (breite - (spalten as f32 - 1.0) * 16.0) / spalten as f32;
            let faelle = self.faelle.clone();
            for reihe in faelle.chunks(spalten) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for f in reihe {
                        let r = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                            let hover = ui.response().hovered();
                            stil::karte().stroke(Stroke::new(1.0, if hover { p().accent } else { p().line })).show(ui, |ui| ui.vertical(|ui| {
                                ui.set_width(w - 44.0);
                                ui.set_min_height(150.0);
                                ui.label(mono(&f.fall.id).color(p().muted));
                                ui.label(fett(&f.fall.titel).size(16.5));
                                ui.add(egui::Label::new(RichText::new(&f.fall.alarm).color(p().ink2)).wrap());
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    let frei = f.dokumente.iter().filter(|d| d.fall).count();
                                    let gesp = f.dokumente.len() - frei;
                                    stil::tag(ui, format!("{frei} in Fallakte"), Art::Ok);
                                    if gesp > 0 {
                                        stil::tag(ui, format!("{gesp} gesperrt"), Art::Neutral);
                                    }
                                    if f.fall.eingebaut {
                                        stil::tag(ui, "Beispiel", Art::Acc);
                                    }
                                    if !f.aktive_sitzungen.is_empty() {
                                        stil::tag(ui, "Prüfung offen", Art::Warn);
                                    }
                                });
                            }));
                        });
                        if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.aktionen.push(Aktion::Go(Route::Fall(f.fall.id.clone())));
                        }
                    }
                });
                ui.add_space(16.0);
            }
        });
    }

    // ---------- Neuer Fall ----------
    pub fn seite_neu(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().id_salt("neu").auto_shrink([false; 2]).show(ui, |ui| {
            ui.set_max_width(920.0);
            seitenkopf(ui, &mut self.aktionen, &[("Fälle", Some(Route::Faelle)), ("Neuer Fall", None)], "Neuer Fall", "Dokumente hochladen und festlegen, was der Agent lesen darf.");
            stil::karte().show(ui, |ui| {
                ui.label(fett("Titel"));
                ui.add(egui::TextEdit::singleline(&mut self.neu.titel).hint_text("z. B. Handelshaus Rhein-Main GmbH – Zahlungsdurchlauf").desired_width(f32::INFINITY));
                ui.add_space(6.0);
                ui.label(fett("Alarm aus dem Monitoring"));
                ui.add(egui::TextEdit::multiline(&mut self.neu.alarm).hint_text("Was ist aufgefallen?").desired_rows(3).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                ui.label(fett("Dokumente"));
                let c = p();
                let r = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                    let hover = ui.response().hovered() || ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
                    Frame::new()
                        .fill(if hover { c.accent_soft } else { c.surface2 })
                        .stroke(Stroke::new(1.5, if hover { c.accent } else { c.line2 }))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(22))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("⇪").size(22.0).color(c.accent));
                                ui.label(fett("Dateien hierher ziehen oder klicken"));
                                ui.label(klein("TXT, PDF, DOCX · Text wird beim Upload erkannt, gehasht und als Original archiviert"));
                            });
                        });
                });
                if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.aktionen.push(Aktion::DateienWaehlen);
                }
                ui.add_space(6.0);
                let mut weg = None;
                for (i, d) in self.neu.docs.iter_mut().enumerate() {
                    Frame::new().stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            if d.laedt {
                                ui.spinner();
                                ui.vertical(|ui| {
                                    ui.label(fett(&d.datei));
                                    ui.label(klein("wird gelesen und gehasht …"));
                                });
                                return;
                            }
                            if let Some(e) = &d.fehler {
                                stil::symbol_kreis(ui, "!", Art::Bad);
                                ui.vertical(|ui| {
                                    ui.label(fett(&d.datei));
                                    ui.label(RichText::new(e).color(c.bad));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                    if stil::knopf_klein(ui, "Entfernen", false, true) {
                                        weg = Some(i);
                                    }
                                });
                                return;
                            }
                            let Some(info) = d.info.clone() else { return };
                            format_box(ui, info.meta.format.as_deref().unwrap_or("txt"));
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - 40.0);
                                ui.add(egui::TextEdit::singleline(&mut d.titel).desired_width(f32::INFINITY));
                                ui.label(klein(format!(
                                    "{} · {} Zeichen · {}",
                                    d.datei,
                                    info.zeichen,
                                    kurz(info.meta.original_sha256.as_deref().unwrap_or(""), 12)
                                )));
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(d.freigegeben, "In Fallakte").clicked() {
                                        d.freigegeben = true;
                                    }
                                    if ui.selectable_label(!d.freigegeben, "Gesperrt").clicked() {
                                        d.freigegeben = false;
                                    }
                                    if !d.freigegeben {
                                        ui.add(egui::TextEdit::singleline(&mut d.grund).hint_text("Grund der Sperre").desired_width(220.0));
                                    }
                                    if stil::link(ui, if d.zeig { "Text ausblenden" } else { "Erkannten Text ansehen" }) {
                                        d.zeig = !d.zeig;
                                    }
                                });
                                if d.zeig {
                                    let mut t = info.vorschau.clone();
                                    if info.zeichen > info.vorschau.chars().count() {
                                        t.push_str("\n…");
                                    }
                                    Frame::new().fill(c.sunken).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(mono(t));
                                    });
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                if stil::knopf_klein(ui, "✕", false, true) {
                                    weg = Some(i);
                                }
                            });
                        });
                    });
                }
                if let Some(i) = weg {
                    self.neu.docs.remove(i);
                }
                ui.add_space(8.0);
                let busy = self.neu.docs.iter().any(|d| d.laedt);
                let frei = self.neu.docs.iter().any(|d| d.info.is_some() && d.freigegeben);
                let titel_ok = self.neu.titel.trim().chars().count() >= 3;
                let ok = titel_ok && frei && !busy;
                ui.horizontal(|ui| {
                    if stil::knopf(ui, "Fall anlegen", true, ok) {
                        self.aktionen.push(Aktion::FallAnlegen);
                    }
                    let h = if busy {
                        "Dokumente werden gelesen …"
                    } else if self.neu.docs.is_empty() {
                        "Mindestens ein Dokument hochladen."
                    } else if !frei {
                        "Mindestens ein Dokument muss in der Fallakte liegen."
                    } else if !titel_ok {
                        "Titel fehlt."
                    } else {
                        ""
                    };
                    ui.label(klein(h));
                });
            });
            ui.add_space(10.0);
            ui.label(klein("Beispielfälle zum Vorführen liegen im Ordner „beispielfaelle“; jede FALL.md enthält Titel, Alarm, Auftrag und welche Datei gesperrt wird."));
        });
    }

    pub fn fall_anlegen(&mut self) {
        let docs: Vec<DokWahl> = self
            .neu
            .docs
            .iter()
            .filter_map(|d| d.info.as_ref().map(|i| DokWahl { id: i.meta.id.clone(), titel: d.titel.clone(), freigegeben: d.freigegeben, grund: d.grund.clone() }))
            .collect();
        match self.h.fall_anlegen(&self.neu.titel, &self.neu.alarm, &docs) {
            Ok(f) => {
                self.neu = Default::default();
                self.toast(format!("Fall {} angelegt.", f.id));
                self.go(Route::Fall(f.id));
            }
            Err(e) => self.toast(e),
        }
    }

    // ---------- Fall: Auftrag ----------
    fn modi(&self, fid: &str, aufz: usize) -> Vec<ModusZeile> {
        let o = self.ollama();
        let ollama_ok = o.as_ref().is_some_and(|s| s.erreichbar && s.modell_da);
        let m = &self.h.cfg.ollama_model;
        let hinweis = match &o {
            None => "wird geprüft …".to_string(),
            Some(s) if !s.erreichbar => "Ollama läuft nicht".into(),
            Some(s) if !s.modell_da => format!("Modell fehlt: ollama pull {m}"),
            _ => format!("{m} · auf diesem Rechner"),
        };
        vec![
            ModusZeile { modus: Modus::Ollama, ok: ollama_ok, hinweis },
            ModusZeile {
                modus: Modus::Skript,
                ok: fid == BEISPIEL,
                hinweis: if fid == BEISPIEL { "fester Ablauf, nur Fall F-2026-0815".into() } else { "nur für den Beispielfall".into() },
            },
            ModusZeile {
                modus: Modus::Wiedergabe,
                ok: aufz > 0,
                hinweis: if aufz > 0 {
                    format!("{aufz} Aufzeichnung{} · schnell, gleiches Ergebnis", if aufz > 1 { "en" } else { "" })
                } else {
                    "noch kein echter Lauf zu diesem Fall".into()
                },
            },
        ]
    }

    fn standard_modus(&self, modi: &[ModusZeile]) -> Option<Modus> {
        let wunsch = match self.h.cfg.standard_modus.as_str() {
            "skript" => Modus::Skript,
            "wiedergabe" => Modus::Wiedergabe,
            _ => Modus::Ollama,
        };
        modi.iter().find(|m| m.modus == wunsch && m.ok).or_else(|| modi.iter().find(|m| m.ok)).map(|m| m.modus)
    }

    pub fn seite_fall(&mut self, ui: &mut egui::Ui) {
        let Some(fd) = &self.fall else { return };
        let f = fd.kurz.clone();
        let aufz = fd.aufzeichnungen.clone();
        let fid = f.fall.id.clone();
        let modi = self.modi(&fid, aufz.len());
        if !self.fall_ui.modus.is_some_and(|m| modi.iter().any(|x| x.modus == m && x.ok)) {
            self.fall_ui.modus = self.standard_modus(&modi);
        }
        let modus = self.fall_ui.modus;
        if modus == Some(Modus::Wiedergabe) && !aufz.iter().any(|a| Some(&a.sitzung) == self.fall_ui.quelle.get(&fid)) {
            if let Some(a) = aufz.first() {
                self.fall_ui.quelle.insert(fid.clone(), a.sitzung.clone());
            }
        }
        let quelle = if modus == Some(Modus::Wiedergabe) { aufz.iter().find(|a| Some(&a.sitzung) == self.fall_ui.quelle.get(&fid)).cloned() } else { None };
        let c = p();
        let sub = if f.fall.eingebaut {
            format!("{fid} · Beispielfall")
        } else {
            format!("{fid} · angelegt {}", stil::wann(f.fall.erstellt.as_deref().unwrap_or("")))
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| seitenkopf(ui, &mut self.aktionen, &[("Fälle", Some(Route::Faelle)), (&fid, None)], &f.fall.titel, &sub));
            if !f.fall.eingebaut {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if stil::knopf_klein(ui, "Fall löschen", false, true) {
                        self.aktionen.push(Aktion::FallLoeschenFragen);
                    }
                });
            }
        });
        stil::stepper(ui, 0);
        ui.add_space(12.0);

        // rechts: Dokumente des Falls und Originaltext
        let sel = self.fall_ui.dok_sel.get(&fid).cloned().or_else(|| f.dokumente.iter().find(|d| d.fall).map(|d| d.meta.id.clone()));
        egui::Panel::right("fall_docs").resizable(true).default_size(520.0).min_size(340.0).frame(Frame::new().inner_margin(Margin { left: 16, ..Default::default() })).show(ui, |ui| {
            stil::karte().inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height());
                stil::sec_t(ui, "Dokumente des Falls");
                for d in &f.dokumente {
                    let an = Some(&d.meta.id) == sel.as_ref();
                    let r = ui.scope_builder(egui::UiBuilder::new().sense(if d.fall { egui::Sense::click() } else { egui::Sense::hover() }), |ui| {
                        Frame::new()
                            .stroke(Stroke::new(1.0, if an { c.accent } else { c.line }))
                            .fill(if d.fall { c.surface } else { c.surface2 })
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    format_box(ui, d.meta.format.as_deref().unwrap_or("txt"));
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(fett(&d.meta.titel).color(if d.fall { c.ink } else { c.muted }));
                                        let mut t = stil::datum(d.meta.datum.as_deref().unwrap_or(""));
                                        if !d.fall {
                                            t.push_str(&format!(" · {}", d.grund.clone().unwrap_or_else(|| "gesperrt".into())));
                                        }
                                        ui.label(klein(t));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if d.fall {
                                            stil::tag(ui, "für Agent frei", Art::Ok);
                                        } else {
                                            stil::tag(ui, "gesperrt", Art::Neutral);
                                        }
                                    });
                                });
                            });
                    });
                    if d.fall && r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.fall_ui.dok_sel.insert(fid.clone(), d.meta.id.clone());
                    }
                }
                if let Some(cur) = f.dokumente.iter().find(|d| Some(&d.meta.id) == sel.as_ref()) {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(fett(&cur.meta.titel));
                        ui.label(klein(stil::datum(cur.meta.datum.as_deref().unwrap_or(""))));
                        ui.label(mono(kurz(cur.meta.sha256.as_deref().unwrap_or(""), 12)).color(c.muted)).on_hover_text("SHA-256 des Textes");
                    });
                    let text = self.h.text(&cur.meta.id).unwrap_or_default();
                    Frame::new().fill(c.surface2).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ScrollArea::both().id_salt("fall_text").auto_shrink([false; 2]).show(ui, |ui| {
                            ui.add(egui::Label::new(mono(text).color(c.ink2)).extend());
                        });
                    });
                }
            });
        });

        // links: Auftrag
        ScrollArea::vertical().id_salt("fall_auftrag").auto_shrink([false; 2]).show(ui, |ui| {
            stil::karte().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Auftrag an den Agenten").size(18.0));
                ui.label(RichText::new("Der Agent liest nur über den Harness und muss jede Aussage wörtlich belegen.").color(c.muted));
                ui.add_space(6.0);
                stil::hinweis_box(Art::Warn).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(fett("⚠ Alarm:").color(c.warn));
                        ui.label(&f.fall.alarm);
                    });
                });
                if let Some(sid) = f.aktive_sitzungen.last() {
                    ui.add_space(4.0);
                    stil::hinweis_box(Art::Info).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label("Es gibt eine offene Prüfung zu diesem Fall.");
                            if stil::link(ui, "Fortsetzen") {
                                self.aktionen.push(Aktion::Go(Route::Sitzung(sid.clone())));
                            }
                        });
                    });
                }
                ui.add_space(8.0);
                ui.label(fett("Auftrag"));
                let standard = if fid == BEISPIEL { FRAGE_BEISPIEL } else { FRAGE_STANDARD };
                if let Some(q) = &quelle {
                    let mut t = q.auftrag.clone();
                    ui.add(egui::TextEdit::multiline(&mut t).desired_rows(4).desired_width(f32::INFINITY).interactive(false));
                } else {
                    let t = self.fall_ui.auftrag.entry(fid.clone()).or_insert_with(|| standard.to_string());
                    ui.add(egui::TextEdit::multiline(t).desired_rows(4).desired_width(f32::INFINITY));
                }
                ui.add_space(8.0);
                ui.label(fett("Modell"));
                ui.horizontal_wrapped(|ui| {
                    for m in &modi {
                        let an = Some(m.modus) == modus;
                        let r = ui.add_enabled_ui(m.ok, |ui| {
                            ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                                Frame::new()
                                    .stroke(Stroke::new(if an { 1.5 } else { 1.0 }, if an { c.accent } else { c.line2 }))
                                    .fill(if an { c.accent_soft } else { c.surface })
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(230.0);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(if an { "◉" } else { "○" }).color(if an { c.accent } else { c.muted }));
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.label(fett(m.modus.titel()).color(if m.ok { c.ink } else { c.muted }));
                                                ui.add(egui::Label::new(klein(&m.hinweis)).wrap());
                                            });
                                        });
                                    });
                            })
                            .response
                        });
                        if m.ok && r.inner.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.fall_ui.modus = Some(m.modus);
                        }
                    }
                });
                if let Some(q) = &quelle {
                    ui.add_space(6.0);
                    ui.label(fett("Aufzeichnung"));
                    let label = |a: &harness::agent::Aufzeichnung| {
                        format!("{} · {} · {} Runde{} · {}", stil::wann(&a.datum), a.modell, a.runden.len(), if a.runden.len() > 1 { "n" } else { "" }, a.sitzung)
                    };
                    egui::ComboBox::from_id_salt("quelle").width(ui.available_width().min(620.0)).selected_text(label(q)).show_ui(ui, |ui| {
                        for a in &aufz {
                            if ui.selectable_label(a.sitzung == q.sitzung, label(a)).clicked() {
                                self.fall_ui.quelle.insert(fid.clone(), a.sitzung.clone());
                            }
                        }
                    });
                    ui.add(egui::Label::new(klein("Die Antworten des Modells kommen aus diesem echten Lauf. Dokumentzugriffe, Sperren, Prüfskript und Hash-Kette laufen bei der Wiedergabe echt mit. Der Auftrag ist der aus der Aufzeichnung.")).wrap());
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if stil::knopf(ui, "Prüfung starten", true, modus.is_some()) {
                        self.aktionen.push(Aktion::Starten);
                    }
                    let h = match modus {
                        Some(Modus::Ollama) => "Alle Daten bleiben auf diesem Rechner.".to_string(),
                        Some(Modus::Skript) => "Fester Ablauf ohne KI, gleiche Prüfung.".into(),
                        Some(Modus::Wiedergabe) => "Etwa 1 Sekunde pro Agentenschritt.".into(),
                        None => format!("Kein Modell bereit. Ollama starten und „ollama pull {}“ ausführen.", self.h.cfg.ollama_model),
                    };
                    ui.label(klein(h));
                });
            });
        });
        let _ = Vec2::ZERO;
    }

    pub fn starten(&mut self) {
        let Some(fd) = &self.fall else { return };
        let fid = fd.kurz.fall.id.clone();
        let Some(modus) = self.fall_ui.modus else { return };
        let (frage, quelle) = if modus == Modus::Wiedergabe {
            let q = self.fall_ui.quelle.get(&fid).cloned();
            let a = fd.aufzeichnungen.iter().find(|a| Some(&a.sitzung) == q.as_ref()).or(fd.aufzeichnungen.first());
            (a.map(|a| a.auftrag.clone()).unwrap_or_default(), a.map(|a| a.sitzung.clone()))
        } else {
            (self.fall_ui.auftrag.get(&fid).cloned().unwrap_or_default(), None)
        };
        match self.h.starten(&fid, frage.trim(), modus, quelle.as_deref()) {
            Ok(s) => {
                let id = harness::sitzung::sitzung(&s).id.clone();
                self.sitz = Default::default();
                self.go(Route::Sitzung(id));
            }
            Err(e) => self.toast(e),
        }
    }
}
