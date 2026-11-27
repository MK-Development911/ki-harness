//! Seiten: Sitzungsübersicht und Prüfer (nur Hashes, Zeiten, Rollen, Dateiverweise).
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke};

use super::stil::{self, fett, klein, kurz, mono, p, Art};
use super::{Aktion, App, Route};

impl App {
    pub fn seite_sitzungen(&mut self, ui: &mut egui::Ui) {
        let c = p();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(fett("Sitzungen").size(24.0));
                ui.label(RichText::new("Jede Prüfung hat einen eigenen Ordner mit Protokoll, Antworten und Nachweis.").color(c.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if stil::knopf_klein(ui, "Aktualisieren", false, true) {
                    self.aktionen.push(Aktion::Go(Route::Sitzungen));
                }
            });
        });
        ui.add_space(10.0);
        let liste = self.liste.clone();
        stil::karte().inner_margin(Margin::same(0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if liste.is_empty() {
                Frame::new().inner_margin(Margin::same(22)).show(ui, |ui| {
                    ui.label(fett("Noch keine Sitzungen"));
                    ui.label("Starte eine Prüfung über einen Fall.");
                });
                return;
            }
            ScrollArea::vertical().id_salt("sitzungen").auto_shrink([false; 2]).show(ui, |ui| {
                Frame::new().inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                    egui::Grid::new("sitzungen_grid").num_columns(7).striped(true).spacing([18.0, 10.0]).min_col_width(60.0).show(ui, |ui| {
                        for k in ["Start", "Fall", "Auftrag", "Modell", "Status", "Übernommen", "Hash-Kette"] {
                            ui.label(fett(k.to_uppercase()).size(11.0).color(c.muted));
                        }
                        ui.end_row();
                        for s in &liste {
                            stil::zeile(ui, mono(stil::wann(s.start.as_deref().unwrap_or(""))));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                if stil::link(ui, &s.fall_titel) {
                                    self.aktionen.push(Aktion::Go(Route::Sitzung(s.id.clone())));
                                }
                                stil::zeile(ui, mono(&s.id).size(11.5).color(c.muted));
                            });
                            ui.add_sized([320.0, 18.0], egui::Label::new(RichText::new(&s.auftrag).size(13.0)).truncate()).on_hover_text(&s.auftrag);
                            stil::zeile(ui, RichText::new(&s.modell).size(13.0));
                            let art = match s.status.as_str() {
                                "versiegelt" | "abgeschlossen" => Art::Ok,
                                "freigegeben" => Art::Warn,
                                "läuft" => Art::Acc,
                                "offen" => Art::Warn,
                                _ => Art::Neutral,
                            };
                            stil::tag(ui, if s.status == "versiegelt" { "✓ versiegelt" } else { &s.status }, art);
                            ui.label(match (s.uebernommen, s.aussagen) {
                                (Some(u), Some(a)) => format!("{u} von {a}"),
                                _ => "–".into(),
                            });
                            if s.kette_ok {
                                stil::tag(ui, "✓ intakt", Art::Ok);
                            } else {
                                stil::tag(ui, "✕ gebrochen", Art::Bad);
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        });
    }

    pub fn seite_pruefer(&mut self, ui: &mut egui::Ui) {
        let c = p();
        ui.label(fett("Prüfer").size(24.0));
        ui.label(RichText::new("Abschlussprüfung und Revision: Integrität der Nachweiskette nachrechnen.").color(c.muted));
        ui.add_space(10.0);
        let liste: Vec<_> = self.liste.iter().filter(|s| s.eintraege > 0).cloned().collect();
        let aktuell = if let Route::Pruefer(id) = &self.route { id.clone() } else { None };
        egui::Panel::left("pruefer_liste").resizable(true).default_size(300.0).min_size(220.0).frame(Frame::new().inner_margin(Margin { right: 16, ..Default::default() })).show(ui, |ui| {
            stil::karte().inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ScrollArea::vertical().id_salt("pruefer_l").auto_shrink([false; 2]).show(ui, |ui| {
                    if liste.is_empty() {
                        ui.label(klein("Keine Sitzungen"));
                    }
                    for s in &liste {
                        let an = aktuell.as_ref() == Some(&s.id);
                        let r = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
                            let hover = ui.response().hovered();
                            Frame::new()
                                .fill(if an { c.accent_soft } else if hover { c.sunken } else { Color32::TRANSPARENT })
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(fett(&s.fall_titel));
                                    ui.horizontal(|ui| {
                                        stil::zeile(ui, mono(&s.id).size(11.5).color(c.muted));
                                        if s.kette_ok {
                                            stil::tag(ui, "✓", Art::Ok);
                                        } else {
                                            stil::tag(ui, "✕", Art::Bad);
                                        }
                                    });
                                });
                        });
                        if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.aktionen.push(Aktion::Go(Route::Pruefer(Some(s.id.clone()))));
                        }
                    }
                });
            });
        });
        let Some(d) = self.pruefer.sicht.clone() else {
            stil::karte().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Sitzung wählen"));
                ui.label("Der Prüfer rechnet die Hash-Kette nach, ohne Inhalte zu sehen.");
            });
            return;
        };
        let k = self.pruefer.sim.as_ref().map(|s| s.kette.clone()).unwrap_or_else(|| d.kette.clone());
        let kaputt = k.kaputt();
        ScrollArea::vertical().id_salt(("pruefer_r", d.id.clone())).auto_shrink([false; 2]).show(ui, |ui| {
            let art = if k.ok { Art::Ok } else { Art::Bad };
            stil::hinweis_box(art).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let titel = match &self.pruefer.sim {
                    Some(s) => format!("Simulation: {}", s.beschreibung),
                    None if k.ok => "Hash-Kette intakt".into(),
                    None => "Hash-Kette gebrochen".into(),
                };
                ui.label(fett(format!("{} {titel}", if k.ok { "✓" } else { "✕" })).size(16.0).color(art.farben().0));
                let sub = if k.ok { format!("{} Einträge lückenlos · Kopf {}", k.eintraege, kurz(&k.kopf, 16)) } else { k.fehler.join(" · ") };
                ui.add(egui::Label::new(klein(sub)).wrap());
            });
            ui.add_space(6.0);
            stil::hinweis_box(Art::Info).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut t = "Diese Ansicht enthält nur Zeiten, Rollen, Dateiverweise und Hashes – keine Inhalte.".to_string();
                if self.pruefer.sim.is_some() {
                    t.push_str(" Die Simulation lief auf einer Kopie; das Original ist unverändert.");
                }
                ui.add(egui::Label::new(t).wrap());
            });
            ui.add_space(8.0);
            stil::karte().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new(("kette", &d.id)).num_columns(5).spacing([18.0, 6.0]).show(ui, |ui| {
                    for h in ["Nr.", "Zeit", "Rolle", "Datei", "Vorgänger → Hash"] {
                        ui.label(fett(h.to_uppercase()).size(11.0).color(c.muted));
                    }
                    ui.end_row();
                    for e in &d.eintraege {
                        let nr = e.nr.unwrap_or(0);
                        let an = self.pruefer.nr == Some(nr);
                        let bad = kaputt.contains(&nr);
                        let farbe = if bad { c.bad } else { c.ink };
                        if ui.selectable_label(an, mono(nr.to_string()).color(farbe)).clicked() {
                            self.pruefer.nr = Some(nr);
                        }
                        ui.label(mono(stil::uhr(e.zeit.as_deref().unwrap_or(""))).color(farbe));
                        ui.label(fett(e.wer.clone().unwrap_or_default()).size(12.5).color(if bad { c.bad } else { c.ink2 }));
                        match &e.datei {
                            Some(f) => {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    stil::zeile(ui, mono(f).size(12.0).color(farbe));
                                    stil::zeile(ui, mono(kurz(e.datei_sha256.as_deref().unwrap_or(""), 12)).size(11.0).color(c.muted));
                                });
                            }
                            None => {
                                ui.label(klein("–"));
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.label(mono(kurz(e.prev_hash.as_deref().unwrap_or(""), 10)).size(12.0).color(c.muted));
                            ui.label(mono(format!("→ {}", kurz(e.hash.as_deref().unwrap_or(""), 10))).size(12.0).color(farbe));
                        });
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    match d.eintraege.iter().find(|e| e.nr.is_some() && e.nr == self.pruefer.nr) {
                        Some(sel) => {
                            ui.label(RichText::new(format!("Manipulation an Eintrag {} simulieren:", sel.nr.unwrap_or(0))).size(13.0));
                            if stil::knopf_gefahr(ui, "Text ändern") {
                                self.aktionen.push(Aktion::Simulieren("aendern"));
                            }
                            if stil::knopf_gefahr(ui, "Eintrag löschen") {
                                self.aktionen.push(Aktion::Simulieren("loeschen"));
                            }
                            if sel.datei.is_some() && stil::knopf_gefahr(ui, "Datei ändern") {
                                self.aktionen.push(Aktion::Simulieren("datei"));
                            }
                        }
                        None => {
                            ui.label(klein("Zeile wählen (Nr. anklicken), um eine Manipulation zu simulieren."));
                        }
                    }
                    if self.pruefer.sim.is_some() && stil::knopf_klein(ui, "Original zeigen", false, true) {
                        self.pruefer.sim = None;
                    }
                });
            });
        });
        let _ = Stroke::NONE;
    }
}
