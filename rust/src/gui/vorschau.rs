//! Vorschau-Modus für Entwicklung und Präsentationsbilder: Mit `HARNESS_VORSCHAU=<Ordner>`
//! klickt sich das Programm selbst durch alle Seiten, speichert je Seite ein PNG und beendet sich.
//! Es braucht dafür weder Maus noch Tastatur.
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use eframe::egui;

use harness::dienst::Modus;

use super::{App, Offen, Route, Tab};

#[derive(Clone)]
pub enum Schritt {
    Go(Route),
    Wiedergabe(&'static str),
    WarteAgent,
    WarteSiegel,
    ZurPruefung,
    ZurueckWieAufzeichnung,
    Tab(Tab),
    Thema(bool),
    PrueferAktuell,
    Simuliere(i64, &'static str),
    Bild(&'static str),
    Mach(fn(&mut App)),
    Ende,
}

pub struct Vorschau {
    pub dir: PathBuf,
    pub schritte: Vec<Schritt>,
    pub i: usize,
    pub warte: u32,
    pub offen: Arc<AtomicUsize>,
}

impl Vorschau {
    pub fn aus_env() -> Option<Vorschau> {
        let dir = PathBuf::from(std::env::var("HARNESS_VORSCHAU").ok()?);
        let _ = std::fs::create_dir_all(&dir);
        use Schritt::*;
        let schritte = vec![
            Thema(false),
            Go(Route::Faelle),
            Bild("01_faelle"),
            Go(Route::Fall("F-2026-0815".into())),
            Bild("02_fall"),
            Wiedergabe("F-2026-0815"),
            WarteAgent,
            Bild("03_agent"),
            ZurPruefung,
            Bild("04_pruefung"),
            Tab(super::Tab::Antwort),
            Bild("05_antwort"),
            ZurueckWieAufzeichnung,
            WarteAgent,
            Tab(super::Tab::Beleg),
            Bild("06_korrigiert"),
            Thema(true),
            Tab(super::Tab::Log),
            Bild("07_protokoll_dunkel"),
            PrueferAktuell,
            Simuliere(4, "aendern"),
            Bild("08_pruefer"),
            Thema(false),
            Go(Route::Sitzungen),
            Bild("09_sitzungen"),
            Go(Route::Neu),
            Bild("10_neu"),
            // ganzer Ablauf bis zum Ergebnis mit dem Demo-Agenten
            Mach(|a| {
                a.go(Route::Fall("F-2026-0815".into()));
                a.fall_ui.modus = Some(Modus::Skript);
                a.starten();
            }),
            WarteAgent,
            Mach(|a| a.sitz.step = Some(2)),
            Mach(|a| a.zurueck(vec!["A4".into()], "")),
            WarteAgent,
            Mach(|a| {
                a.sitz.sel = Some(("A3".into(), 0));
                a.sitz.opened.insert("A3".into());
                a.sitz.tab = Some(super::Tab::Beleg);
                a.sitz.zur_marke = true;
            }),
            Bild("11_schlussfolgerung"),
            Mach(|a| a.aktionen.push(super::Aktion::Entscheiden("A3".into(), "bestaetigt"))),
            Mach(|a| {
                a.sitz.step = Some(3);
                a.sitz.begr = "Fakten am Original geprüft. Neun Einzahlungen knapp unter 10.000 € tragen die Schlussfolgerung.".into();
            }),
            Bild("12_freigabe"),
            Mach(|a| a.aktionen.push(super::Aktion::Freigeben)),
            Mach(|a| a.aktionen.push(super::Aktion::Kette)),
            Bild("13_ergebnis"),
            Mach(|a| {
                let id = a.sitz.id.clone();
                a.aktionen.push(super::Aktion::AbschliessenFragen(id));
            }),
            Bild("14_frage"),
            Mach(|a| {
                a.dialog = None;
                a.sitz.kette = None;
                let id = a.sitz.id.clone();
                let _ = a.h.abschliessen(&id, "freigegeben");
            }),
            WarteSiegel,
            Bild("15_abschluss"),
            Mach(|a| {
                let id = a.sitz.id.clone();
                a.aktionen.push(super::Aktion::Angriff(id, "kette"));
            }),
            Bild("16_angriff"),
            Go(Route::Sitzungen),
            Bild("17_liste"),
            Ende,
        ];
        Some(Vorschau { dir, schritte, i: 0, warte: 0, offen: Arc::new(AtomicUsize::new(0)) })
    }
}

impl App {
    /// Ein Schritt pro Bild; Bilder erst nach ein paar ruhigen Frames (Layout steht).
    pub fn vorschau_schritt(&mut self, ctx: &egui::Context) {
        let Some(v) = self.vorschau.as_mut() else { return };
        ctx.request_repaint();
        if v.warte > 0 {
            v.warte -= 1;
            return;
        }
        if v.offen.load(Ordering::SeqCst) > 0 {
            return; // Bild wird noch gespeichert
        }
        let Some(s) = v.schritte.get(v.i).cloned() else { return };
        v.i += 1;
        v.warte = 6;
        match s {
            Schritt::Go(r) => self.go(r),
            Schritt::Wiedergabe(fid) => {
                self.go(Route::Fall(fid.into()));
                self.fall_ui.modus = Some(Modus::Wiedergabe);
                self.starten();
            }
            Schritt::WarteAgent => {
                if let Some(Offen::Live(s)) = &self.offen {
                    if harness::sitzung::sitzung(s).busy {
                        let v = self.vorschau.as_mut().unwrap();
                        v.i -= 1; // nochmal
                        v.warte = 3;
                    }
                }
            }
            Schritt::WarteSiegel => {
                if matches!(self.h.siegel_stand(&self.sitz.id), harness::dienst::SiegelStand::Laeuft) {
                    let v = self.vorschau.as_mut().unwrap();
                    v.i -= 1;
                    v.warte = 3;
                }
            }
            Schritt::ZurPruefung => {
                self.sitz.step = Some(2);
                if let Some(Offen::Live(s)) = &self.offen {
                    let g = harness::sitzung::sitzung(s);
                    let id = g.claims.iter().find(|c| c.status == "abgewiesen").or_else(|| g.claims.first()).map(|c| c.id.clone());
                    drop(g);
                    if let Some(id) = id {
                        self.sitz.sel = Some((id.clone(), 0));
                        self.sitz.opened.insert(id);
                        self.sitz.tab = Some(Tab::Beleg);
                        self.sitz.zur_marke = true;
                    }
                }
            }
            Schritt::ZurueckWieAufzeichnung => {
                if let Some(Offen::Live(s)) = &self.offen {
                    let n = harness::sitzung::sitzung(s).wiedergabe_naechste();
                    if let Some(ids) = n {
                        self.zurueck(ids, "");
                    }
                }
            }
            Schritt::Tab(t) => {
                self.sitz.tab = Some(t);
                self.sitz.log_unten = t == Tab::Log;
                self.sitz.zur_marke = t == Tab::Beleg;
            }
            Schritt::Thema(d) => {
                self.dunkel = d;
                super::stil::thema_setzen(ctx, d);
            }
            Schritt::PrueferAktuell => {
                let id = self.sitz.id.clone();
                self.go(Route::Pruefer(Some(id)));
            }
            Schritt::Simuliere(nr, art) => {
                self.pruefer.nr = Some(nr);
                self.aktionen.push(super::Aktion::Simulieren(art));
            }
            Schritt::Bild(name) => {
                let pfad = v_dir(self).join(format!("{name}.png"));
                let offen = self.vorschau.as_ref().unwrap().offen.clone();
                offen.fetch_add(1, Ordering::SeqCst);
                let c2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.size;
                    let px: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    if let Some(b) = image::RgbaImage::from_raw(w as u32, h as u32, px) {
                        let _ = b.save(&pfad);
                    }
                    offen.fetch_sub(1, Ordering::SeqCst);
                    c2.request_repaint();
                });
            }
            Schritt::Mach(f) => f(self),
            Schritt::Ende => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
}

fn v_dir(app: &App) -> PathBuf {
    app.vorschau.as_ref().map(|v| v.dir.clone()).unwrap_or_default()
}
