//! Native Oberfläche (egui). Kein Browser, kein offener Port: die Oberfläche ruft den
//! Harness-Kern direkt auf. Der Agent läuft in eigenen Threads; das Fenster bleibt flüssig.
mod faelle;
mod pruefer;
mod pruefung;
pub mod stil;
mod vorschau;

use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};

use harness::ablage::{ArchivSicht, PrueferSicht, Simulation, SitzungZeile};
use harness::agent::{Aufzeichnung, OllamaStatus};
use harness::archiv::Upload;
use harness::dienst::{FallKurz, Harness, Modus};
use harness::protokoll::Kette;
use harness::sitzung::SitzungRef;

use stil::{fett, klein, p, Art};

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Faelle,
    Neu,
    Fall(String),
    Sitzung(String),
    Sitzungen,
    Pruefer(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Beleg,
    Log,
    Antwort,
    Nachweis,
}

/// Bedienzustand einer geöffneten Prüfung (entspricht `U` in der Web-Oberfläche).
#[derive(Default)]
pub struct SitzUi {
    pub id: String,
    pub step: Option<usize>,
    pub tab: Option<Tab>,
    pub sel: Option<(String, usize)>,
    pub opened: HashSet<String>,
    pub begr: String,
    pub raw: bool,
    pub show_runde: Option<u32>,
    pub loop_id: Option<String>,
    pub kette: Option<Kette>,
    pub punkte: Option<Vec<harness::tresor::Pruefpunkt>>,
    pub angriff: Option<harness::tresor::Angriff>,
    pub war_busy: bool,
    pub hatte_claims: bool,
    pub zur_marke: bool,
    pub log_unten: bool,
}

pub enum Offen {
    Live(SitzungRef),
    Archiv(Box<ArchivSicht>),
}

pub struct UpZeile {
    pub nr: u64,
    pub datei: String,
    pub laedt: bool,
    pub fehler: Option<String>,
    pub info: Option<Upload>,
    pub titel: String,
    pub freigegeben: bool,
    pub grund: String,
    pub zeig: bool,
}

#[derive(Default)]
pub struct NeuFall {
    pub titel: String,
    pub alarm: String,
    pub docs: Vec<UpZeile>,
}

pub struct FallDetail {
    pub kurz: FallKurz,
    pub aufzeichnungen: Vec<Aufzeichnung>,
}

#[derive(Default)]
pub struct FallUi {
    pub modus: Option<Modus>,
    pub quelle: BTreeMap<String, String>,
    pub auftrag: BTreeMap<String, String>,
    pub dok_sel: BTreeMap<String, String>,
}

#[derive(Default)]
pub struct PrueferUi {
    pub sicht: Option<PrueferSicht>,
    pub nr: Option<i64>,
    pub sim: Option<Simulation>,
}

pub enum Aktion {
    Go(Route),
    Starten,
    FallLoeschenFragen,
    FallAnlegen,
    Zurueck(Vec<String>),
    HinweisFragen(String),
    Entscheiden(String, &'static str),
    Freigeben,
    AbschliessenFragen(String),
    Versiegeln(String),
    Angriff(String, &'static str),
    Kette,
    Simulieren(&'static str),
    DateienWaehlen,
    OrdnerOeffnen(std::path::PathBuf),
}

pub enum Dialog {
    FallLoeschen(String),
    Abschliessen(String),
    Hinweis { claim: String, text: String },
}

pub struct App {
    pub h: Arc<Harness>,
    pub route: Route,
    pub verlauf: Vec<Route>,
    pub dunkel: bool,
    pub status: Arc<Mutex<Option<OllamaStatus>>>,
    pub toast: Option<(String, Instant)>,
    pub faelle: Vec<FallKurz>,
    pub fall: Option<FallDetail>,
    pub fall_ui: FallUi,
    pub neu: NeuFall,
    pub up_nr: u64,
    pub up_tx: Sender<(u64, Result<Upload, String>)>,
    pub up_rx: Receiver<(u64, Result<Upload, String>)>,
    pub offen: Option<Offen>,
    pub sitz: SitzUi,
    pub liste: Vec<SitzungZeile>,
    pub pruefer: PrueferUi,
    pub aktionen: Vec<Aktion>,
    pub dialog: Option<Dialog>,
    pub scroll_reset: bool,
    pub vorschau: Option<vorschau::Vorschau>,
}

impl App {
    pub fn neu(cc: &eframe::CreationContext<'_>, h: Arc<Harness>) -> App {
        stil::schriften(&cc.egui_ctx);
        let gespeichert = cc.storage.and_then(|s| s.get_string("thema"));
        let dunkel = match gespeichert.as_deref() {
            Some("dunkel") => true,
            Some("hell") => false,
            _ => cc.egui_ctx.system_theme() == Some(egui::Theme::Dark),
        };
        stil::thema_setzen(&cc.egui_ctx, dunkel);
        let status = Arc::new(Mutex::new(None));
        {
            // Ollama-Status im Hintergrund prüfen: das Fenster wartet nie auf das Netz
            let (h, status, ctx) = (h.clone(), status.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || loop {
                let st = h.ollama_status();
                *status.lock().unwrap() = Some(st);
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(15));
            });
        }
        let (up_tx, up_rx) = channel();
        let mut app = App {
            faelle: h.faelle(),
            h,
            route: Route::Faelle,
            verlauf: vec![],
            dunkel,
            status,
            toast: None,
            fall: None,
            fall_ui: FallUi::default(),
            neu: NeuFall::default(),
            up_nr: 0,
            up_tx,
            up_rx,
            offen: None,
            sitz: SitzUi::default(),
            liste: vec![],
            pruefer: PrueferUi::default(),
            aktionen: vec![],
            dialog: None,
            scroll_reset: false,
            vorschau: vorschau::Vorschau::aus_env(),
        };
        app.go(Route::Faelle);
        app
    }

    pub fn toast(&mut self, t: impl Into<String>) {
        self.toast = Some((t.into(), Instant::now()));
    }

    pub fn ollama(&self) -> Option<OllamaStatus> {
        self.status.lock().unwrap().clone()
    }

    /// Navigation: lädt die Daten der Zielseite (einmal, nicht in jedem Bild).
    pub fn go(&mut self, r: Route) {
        if r != self.route {
            self.verlauf.push(self.route.clone());
            if self.verlauf.len() > 50 {
                self.verlauf.remove(0);
            }
        }
        self.scroll_reset = true;
        match &r {
            Route::Faelle => self.faelle = self.h.faelle(),
            Route::Fall(id) => match self.h.fall(id) {
                Some(f) => {
                    self.fall = Some(FallDetail { kurz: self.h.fall_kurz(&f), aufzeichnungen: self.h.aufzeichnungen(id) });
                }
                None => {
                    self.toast("Fall unbekannt.");
                    return self.go(Route::Faelle);
                }
            },
            Route::Sitzung(id) => {
                if self.sitz.id != *id {
                    self.sitz = SitzUi { id: id.clone(), ..Default::default() };
                }
                if let Some(s) = self.h.live_sitzung(id) {
                    let fall_id = harness::sitzung::sitzung(&s).fall.id.clone();
                    if let Some(f) = self.h.fall(&fall_id) {
                        self.fall = Some(FallDetail { kurz: self.h.fall_kurz(&f), aufzeichnungen: vec![] });
                    }
                    self.offen = Some(Offen::Live(s));
                } else if let Some(a) = self.h.ordner(id).and_then(|o| harness::ablage::archivansicht(&o)) {
                    self.offen = Some(Offen::Archiv(Box::new(a)));
                } else {
                    self.toast("Sitzung unbekannt.");
                    return self.go(Route::Sitzungen);
                }
            }
            Route::Sitzungen => self.liste = self.h.sitzungen(),
            Route::Pruefer(id) => {
                self.liste = self.h.sitzungen();
                match id {
                    Some(id) => {
                        if self.pruefer.sicht.as_ref().map(|s| &s.id) != Some(id) {
                            self.pruefer.nr = None;
                            self.pruefer.sim = None;
                        }
                        self.pruefer.sicht = self.h.ordner(id).map(|o| harness::ablage::prueferansicht(&o));
                    }
                    None => self.pruefer.sicht = None,
                }
            }
            Route::Neu => {}
        }
        self.route = r;
    }

    fn kopf(&mut self, ui: &mut egui::Ui) {
        let c = p();
        let nav_key = match self.route {
            Route::Faelle | Route::Neu | Route::Fall(_) => 0,
            Route::Sitzung(_) | Route::Sitzungen => 1,
            Route::Pruefer(_) => 2,
        };
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            stil::symbol_kreis_eckig(ui);
            ui.label(fett("KI-Harness").size(15.5));
            ui.add_space(14.0);
            for (i, (t, r)) in [("Fälle", Route::Faelle), ("Sitzungen", Route::Sitzungen), ("Prüfer", Route::Pruefer(None))].into_iter().enumerate() {
                let an = i == nav_key;
                let b = egui::Button::new(RichText::new(t).color(if an { c.ink } else { c.muted }).size(14.0))
                    .fill(if an { c.sunken } else { egui::Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(8));
                if ui.add(b).clicked() {
                    self.aktionen.push(Aktion::Go(r));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sym = if self.dunkel { "☀" } else { "☾" };
                if ui.add(egui::Button::new(RichText::new(sym).size(16.0)).min_size(Vec2::splat(32.0))).on_hover_text("Hell oder dunkel").clicked() {
                    self.dunkel = !self.dunkel;
                    stil::thema_setzen(ui.ctx(), self.dunkel);
                }
                // In der Rechts-nach-links-Zeile von Hand zeichnen (verschachtelte Layouts verrutschen dort)
                let painter = ui.painter().clone();
                let fett_font = egui::FontId::new(12.5, egui::FontFamily::Name(stil::FETT.into()));
                let klein_font = egui::FontId::proportional(11.5);
                let name = painter.layout_no_wrap(self.h.cfg.analystin.clone(), fett_font, c.ink);
                let rolle = painter.layout_no_wrap("AML-Analyse".into(), klein_font, c.muted);
                let bw = name.size().x.max(rolle.size().x);
                let (r, _) = ui.allocate_exact_size(Vec2::new(bw, 34.0), egui::Sense::hover());
                painter.galley(egui::pos2(r.right() - name.size().x, r.top() + 2.0), name, c.ink);
                painter.galley(egui::pos2(r.right() - rolle.size().x, r.top() + 18.0), rolle, c.muted);
                let (text, art) = match self.ollama() {
                    None => ("Prüfe Ollama …".to_string(), Art::Neutral),
                    Some(s) if s.erreichbar && s.modell_da => (format!("Mistral lokal bereit · {}", self.h.cfg.ollama_model), Art::Ok),
                    Some(s) if s.erreichbar => (format!("Modell fehlt: ollama pull {}", self.h.cfg.ollama_model), Art::Warn),
                    Some(_) => ("Ollama läuft nicht".to_string(), Art::Warn),
                };
                let g = painter.layout_no_wrap(text, egui::FontId::proportional(12.5), c.muted);
                let (r, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 34.0, 26.0), egui::Sense::hover());
                painter.rect_stroke(r, CornerRadius::same(99), Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
                painter.circle_filled(egui::pos2(r.left() + 14.0, r.center().y), 3.5, art.farben().0);
                painter.galley(egui::pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, c.muted);
            });
        });
    }

    fn ausfuehren(&mut self, ctx: &egui::Context) {
        let aktionen = std::mem::take(&mut self.aktionen);
        for a in aktionen {
            match a {
                Aktion::Go(r) => self.go(r),
                Aktion::Starten => self.starten(),
                Aktion::FallLoeschenFragen => {
                    if let Route::Fall(id) = &self.route {
                        self.dialog = Some(Dialog::FallLoeschen(id.clone()));
                    }
                }
                Aktion::FallAnlegen => self.fall_anlegen(),
                Aktion::Zurueck(ids) => self.zurueck(ids, ""),
                Aktion::HinweisFragen(id) => self.dialog = Some(Dialog::Hinweis { claim: id, text: String::new() }),
                Aktion::Entscheiden(id, wie) => {
                    if let Some(Offen::Live(s)) = &self.offen {
                        let r = harness::sitzung::sitzung(s).entscheiden(&id, wie);
                        if let Err(e) = r {
                            self.toast(e);
                        }
                    }
                }
                Aktion::Freigeben => {
                    if let Some(Offen::Live(s)) = &self.offen {
                        let r = harness::sitzung::sitzung(s).freigeben(&self.sitz.begr);
                        match r {
                            Ok(()) => {
                                self.sitz.tab = Some(Tab::Nachweis);
                                self.sitz.raw = false;
                            }
                            Err(e) => self.toast(e),
                        }
                    }
                }
                Aktion::AbschliessenFragen(id) => self.dialog = Some(Dialog::Abschliessen(id)),
                Aktion::Versiegeln(id) => self.h.versiegeln(&id),
                Aktion::Angriff(id, art) => {
                    let r = match (&self.h.tresor, self.h.ordner(&id)) {
                        (Some(t), Some(o)) => t.angreifen(&o, art),
                        _ => Err("Kein Tresor eingerichtet.".into()),
                    };
                    match r {
                        Ok(a) => self.sitz.angriff = Some(a),
                        Err(e) => self.toast(e),
                    }
                }
                Aktion::Kette => {
                    self.sitz.kette = match &self.offen {
                        Some(Offen::Live(s)) => Some(harness::sitzung::sitzung(s).kette()),
                        Some(Offen::Archiv(a)) => self.h.ordner(&a.id).map(|o| harness::protokoll::pruefe_kette(&o.join("protokoll.jsonl"))),
                        None => None,
                    };
                }
                Aktion::Simulieren(art) => {
                    let (Some(s), Some(nr)) = (&self.pruefer.sicht, self.pruefer.nr) else { continue };
                    let r = self.h.ordner(&s.id).ok_or("Sitzung unbekannt.".to_string()).and_then(|o| harness::ablage::simulieren(&o, nr as usize, art));
                    match r {
                        Ok(sim) => self.pruefer.sim = Some(sim),
                        Err(e) => self.toast(e),
                    }
                }
                Aktion::DateienWaehlen => {
                    let dateien = rfd::FileDialog::new()
                        .set_title("Dokumente für den Fall wählen")
                        .add_filter("Dokumente", &["txt", "md", "csv", "pdf", "docx"])
                        .pick_files()
                        .unwrap_or_default();
                    self.hochladen(dateien, ctx);
                }
                Aktion::OrdnerOeffnen(p) => {
                    let _ = std::process::Command::new("explorer").arg(p).spawn();
                }
            }
        }
    }

    pub fn hochladen(&mut self, pfade: Vec<std::path::PathBuf>, ctx: &egui::Context) {
        for p in pfade {
            self.up_nr += 1;
            let nr = self.up_nr;
            let datei = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.neu.docs.push(UpZeile {
                nr,
                datei: datei.clone(),
                laedt: true,
                fehler: None,
                info: None,
                titel: String::new(),
                freigegeben: true,
                grund: String::new(),
                zeig: false,
            });
            let (h, tx, ctx) = (self.h.clone(), self.up_tx.clone(), ctx.clone());
            // Lesen und Text erkennen im Hintergrund (große PDFs)
            std::thread::spawn(move || {
                let r = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| h.hochladen(&datei, &b));
                let _ = tx.send((nr, r));
                ctx.request_repaint();
            });
        }
    }

    fn uploads_abholen(&mut self) {
        while let Ok((nr, r)) = self.up_rx.try_recv() {
            if let Some(z) = self.neu.docs.iter_mut().find(|d| d.nr == nr) {
                z.laedt = false;
                match r {
                    Ok(u) => {
                        z.titel = u.meta.titel.clone();
                        z.info = Some(u);
                    }
                    Err(e) => z.fehler = Some(e),
                }
            }
        }
    }

    fn dialoge(&mut self, ctx: &egui::Context) {
        let Some(d) = self.dialog.take() else { return };
        let mut behalten = true;
        let rahmen = stil::karte().inner_margin(Margin::same(22));
        match d {
            Dialog::FallLoeschen(id) => {
                let r = egui::Modal::new(egui::Id::unique("fall_loeschen")).frame(rahmen).show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(fett(format!("Fall {id} löschen?")).size(17.0));
                    ui.label("Dokumente und Sitzungen bleiben erhalten.");
                    ui.add_space(8.0);
                    let mut ja = false;
                    let mut nein = false;
                    ui.horizontal(|ui| {
                        ja = stil::knopf(ui, "Löschen", true, true);
                        nein = stil::knopf(ui, "Abbrechen", false, true);
                    });
                    (ja, nein)
                });
                let (ja, nein) = r.inner;
                if ja {
                    match self.h.fall_loeschen(&id) {
                        Ok(()) => {
                            self.toast("Fall gelöscht.");
                            self.aktionen.push(Aktion::Go(Route::Faelle));
                        }
                        Err(e) => self.toast(e),
                    }
                }
                if ja || nein || r.should_close() {
                    behalten = false;
                } else {
                    self.dialog = Some(Dialog::FallLoeschen(id));
                }
            }
            Dialog::Abschliessen(id) => {
                let frei = self.h.ordner(&id).is_some_and(|o| harness::ablage::json_datei(&o, "nachweisdokument").is_some());
                let r = egui::Modal::new(egui::Id::unique("abschliessen")).frame(rahmen).show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(fett(if frei { "Prüfung endgültig abschließen?" } else { "Prüfung ohne Freigabe abschließen?" }).size(17.0));
                    ui.label("Danach sind keine Entscheidungen mehr möglich. Das lässt sich nicht rückgängig machen.");
                    if self.h.tresor.is_some() {
                        ui.label("Alle Dateien werden verschlüsselt, signiert und schreibgeschützt abgelegt.");
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| (stil::knopf(ui, "Abschließen", true, true), stil::knopf(ui, "Abbrechen", false, true))).inner
                });
                let (ja, nein) = r.inner;
                if ja {
                    match self.h.abschliessen(&id, if frei { "freigegeben" } else { "ohne Freigabe beendet" }) {
                        Ok(()) => {
                            self.sitz.step = None;
                            self.sitz.kette = None;
                            self.aktionen.push(Aktion::Go(Route::Sitzung(id)));
                        }
                        Err(e) => self.toast(e),
                    }
                } else if !nein && !r.should_close() {
                    self.dialog = Some(Dialog::Abschliessen(id));
                }
                behalten = false;
            }
            Dialog::Hinweis { claim, mut text } => {
                let r = egui::Modal::new(egui::Id::unique("hinweis")).frame(rahmen).show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(fett(format!("Was stimmt an {claim} nicht?")).size(17.0));
                    ui.label(klein("Der Hinweis geht an den Agenten und wird protokolliert."));
                    ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(f32::INFINITY));
                    let mut ja = false;
                    let mut nein = false;
                    ui.horizontal(|ui| {
                        ja = stil::knopf(ui, "Zurück an den Agenten", true, !text.trim().is_empty());
                        nein = stil::knopf(ui, "Abbrechen", false, true);
                    });
                    (ja, nein)
                });
                let (ja, nein) = r.inner;
                if ja {
                    behalten = false;
                    self.zurueck(vec![claim], &text);
                } else if nein || r.should_close() {
                    behalten = false;
                } else {
                    self.dialog = Some(Dialog::Hinweis { claim, text });
                }
            }
        }
        let _ = behalten;
    }

    pub fn zurueck(&mut self, ids: Vec<String>, hinweis: &str) {
        let Some(Offen::Live(s)) = &self.offen else { return };
        let s = s.clone();
        self.sitz.loop_id = ids.first().cloned();
        if let Err(e) = harness::sitzung::zurueck(&s, &ids, hinweis) {
            self.sitz.loop_id = None;
            self.toast(e);
        }
    }

    fn toast_zeigen(&mut self, ctx: &egui::Context) {
        let Some((t, seit)) = &self.toast else { return };
        if seit.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        let c = p();
        egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, [0.0, -26.0]).show(ctx, |ui| {
            Frame::new().fill(c.ink).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.label(RichText::new(t.clone()).color(c.bg));
            });
        });
        ctx.request_repaint_after(Duration::from_millis(300));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.uploads_abholen();
        // Dateien per Drag & Drop auf "Neuer Fall"
        let fallen: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !fallen.is_empty() {
            if self.route != Route::Neu {
                self.go(Route::Neu);
            }
            self.hochladen(fallen, &ctx);
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft)) || ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Extra1)) {
            if let Some(r) = self.verlauf.pop() {
                self.go(r);
                self.verlauf.pop();
            }
        }
        let c = p();
        egui::Panel::top("kopf")
            .frame(Frame::new().fill(c.surface).inner_margin(Margin::symmetric(22, 0)).stroke(Stroke::new(1.0, c.line)))
            .exact_size(56.0)
            .show(ui, |ui| self.kopf(ui));
        egui::CentralPanel::default().frame(Frame::new().fill(c.bg).inner_margin(Margin::symmetric(24, 18))).show(ui, |ui| {
            match self.route.clone() {
                Route::Faelle => self.seite_faelle(ui),
                Route::Neu => self.seite_neu(ui),
                Route::Fall(_) => self.seite_fall(ui),
                Route::Sitzung(_) => self.seite_sitzung(ui),
                Route::Sitzungen => self.seite_sitzungen(ui),
                Route::Pruefer(_) => self.seite_pruefer(ui),
            }
        });
        self.scroll_reset = false;
        self.dialoge(&ctx);
        self.toast_zeigen(&ctx);
        self.ausfuehren(&ctx);
        self.vorschau_schritt(&ctx);
        // Läuft ein Agent, regelmäßig neu zeichnen (Sekundenanzeige, neue Protokolleinträge)
        if let Some(Offen::Live(s)) = &self.offen {
            if matches!(self.route, Route::Sitzung(_)) && harness::sitzung::sitzung(s).busy {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        if self.neu.docs.iter().any(|d| d.laedt) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("thema", if self.dunkel { "dunkel" } else { "hell" }.into());
    }
}

/// Seitenkopf mit Brotkrumen, Titel und Untertitel.
pub fn seitenkopf(ui: &mut egui::Ui, aktionen: &mut Vec<Aktion>, crumbs: &[(&str, Option<Route>)], titel: &str, sub: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, (t, r)) in crumbs.iter().enumerate() {
            if i > 0 {
                ui.label(klein("/"));
            }
            match r {
                Some(r) => {
                    if stil::link(ui, t) {
                        aktionen.push(Aktion::Go(r.clone()));
                    }
                }
                None => {
                    ui.label(klein(*t));
                }
            }
        }
    });
    ui.label(fett(titel).size(24.0));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).color(p().muted));
    }
    ui.add_space(6.0);
}
