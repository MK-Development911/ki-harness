//! Farben, Schriften und kleine Bausteine. Gleiche Palette wie die Web-Oberfläche
//! (hell/dunkel, orangener Akzent).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, RichText, Stroke, TextStyle, Ui, Vec2,
};

static DUNKEL: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct P {
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub sunken: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub line2: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_ink: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub bad: Color32,
    pub bad_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub mark: Color32,
    pub mark_dim: Color32,
}

fn hex(s: &str) -> Color32 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn ist_dunkel() -> bool {
    DUNKEL.load(Ordering::Relaxed)
}

pub fn p() -> P {
    if ist_dunkel() {
        P {
            bg: hex("121110"),
            surface: hex("1A1917"),
            surface2: hex("201E1C"),
            sunken: hex("0E0D0C"),
            ink: hex("EEEAE5"),
            ink2: hex("D3CDC6"),
            muted: hex("A1998F"),
            line: hex("2D2A27"),
            line2: hex("3B3733"),
            accent: hex("FF7417"),
            accent_hover: hex("FF8A3D"),
            accent_ink: hex("FF9A55"),
            accent_soft: hex("3A2314"),
            on_accent: hex("1A0E05"),
            ok: hex("5BD18B"),
            ok_soft: hex("14281C"),
            warn: hex("F2B84B"),
            warn_soft: hex("2E2412"),
            bad: hex("FF7B72"),
            bad_soft: hex("391B19"),
            info: hex("8FB3D1"),
            info_soft: hex("1A2530"),
            mark: hex("5C4413"),
            mark_dim: hex("33280F"),
        }
    } else {
        P {
            bg: hex("F5F4F1"),
            surface: hex("FFFFFF"),
            surface2: hex("FAF9F6"),
            sunken: hex("EFEDE9"),
            ink: hex("1B1815"),
            ink2: hex("3D3832"),
            muted: hex("6E675F"),
            line: hex("E6E2DC"),
            line2: hex("D6D0C8"),
            accent: hex("E15A0B"),
            accent_hover: hex("C94F08"),
            accent_ink: hex("B4470A"),
            accent_soft: hex("FDEEE3"),
            on_accent: hex("FFFFFF"),
            ok: hex("157347"),
            ok_soft: hex("E3F2E8"),
            warn: hex("9A5A00"),
            warn_soft: hex("FBF0DA"),
            bad: hex("B42318"),
            bad_soft: hex("FCE9E7"),
            info: hex("3E5C76"),
            info_soft: hex("E8EEF3"),
            mark: hex("FFE7A8"),
            mark_dim: hex("FFF4D6"),
        }
    }
}

pub fn thema_setzen(ctx: &egui::Context, dunkel: bool) {
    DUNKEL.store(dunkel, Ordering::Relaxed);
    let c = p();
    let mut v = if dunkel { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = c.bg;
    v.window_fill = c.surface;
    v.window_stroke = Stroke::new(1.0, c.line);
    v.extreme_bg_color = c.sunken;
    v.text_edit_bg_color = Some(c.surface);
    v.faint_bg_color = c.surface2;
    v.code_bg_color = c.sunken;
    v.hyperlink_color = c.accent_ink;
    v.warn_fg_color = c.warn;
    v.error_fg_color = c.bad;
    v.override_text_color = Some(c.ink);
    v.selection.bg_fill = c.accent_soft;
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.window_corner_radius = CornerRadius::same(12);
    let r = CornerRadius::same(8);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_fill = c.surface;
    v.widgets.noninteractive.weak_bg_fill = c.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c.ink2);
    v.widgets.inactive.bg_fill = c.surface;
    v.widgets.inactive.weak_bg_fill = c.surface;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, c.line2);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c.ink);
    v.widgets.hovered.bg_fill = c.sunken;
    v.widgets.hovered.weak_bg_fill = c.sunken;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, c.muted);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, c.ink);
    v.widgets.active.bg_fill = c.accent_soft;
    v.widgets.active.weak_bg_fill = c.accent_soft;
    v.widgets.active.bg_stroke = Stroke::new(1.0, c.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, c.ink);
    v.widgets.open = v.widgets.active;
    ctx.set_visuals(v);
}

pub const FETT: &str = "fett";

/// Sucht eine Schriftdatei: Windows-Fonts, unter Linux die üblichen Ordner (bis zwei Ebenen tief).
fn schrift_datei(name: &str) -> Option<Vec<u8>> {
    use std::path::{Path, PathBuf};
    let mut ordner: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        ordner.push(Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts"));
    } else {
        if let Ok(h) = std::env::var("HOME") {
            ordner.push(Path::new(&h).join(".local/share/fonts"));
        }
        ordner.push("/usr/share/fonts".into());
        ordner.push("/usr/local/share/fonts".into());
    }
    fn suche(o: &Path, name: &str, tiefe: u8) -> Option<Vec<u8>> {
        if let Ok(b) = std::fs::read(o.join(name)) {
            return Some(b);
        }
        if tiefe == 0 {
            return None;
        }
        std::fs::read_dir(o).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| suche(&e.path(), name, tiefe - 1))
    }
    ordner.iter().find_map(|o| suche(o, name, 2))
}

pub fn schriften(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let lade = |name: &str| schrift_datei(name);
    let mut prop = vec![];
    let mut fett = vec![];
    let mut mono = vec![];
    // Windows: Segoe UI; Linux (CachyOS u. a.): Noto Sans, sonst DejaVu
    if let Some(b) = lade("segoeui.ttf").or_else(|| lade("NotoSans-Regular.ttf")).or_else(|| lade("DejaVuSans.ttf")) {
        f.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
        prop.push("segoe".to_string());
    }
    if let Some(b) = lade("seguisb.ttf")
        .or_else(|| lade("segoeuib.ttf"))
        .or_else(|| lade("NotoSans-SemiBold.ttf"))
        .or_else(|| lade("NotoSans-Bold.ttf"))
        .or_else(|| lade("DejaVuSans-Bold.ttf"))
    {
        f.font_data.insert("segoe-fett".into(), Arc::new(FontData::from_owned(b)));
        fett.push("segoe-fett".to_string());
    }
    if let Some(b) = lade("CascadiaMono.ttf").or_else(|| lade("consola.ttf")).or_else(|| lade("NotoSansMono-Regular.ttf")).or_else(|| lade("DejaVuSansMono.ttf")) {
        f.font_data.insert("mono".into(), Arc::new(FontData::from_owned(b)));
        mono.push("mono".to_string());
    }
    if let Some(b) = lade("seguisym.ttf").or_else(|| lade("DejaVuSans.ttf")) {
        f.font_data.insert("symbole".into(), Arc::new(FontData::from_owned(b)));
    }
    let standard_prop = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let standard_mono = f.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let mit = |mut v: Vec<String>, rest: &[String]| {
        if f.font_data.contains_key("symbole") {
            v.push("symbole".into());
        }
        v.extend(rest.iter().cloned());
        v
    };
    let p_list = mit(prop.clone(), &standard_prop);
    let fett_list = if fett.is_empty() { p_list.clone() } else { mit(fett, &p_list) };
    f.families.insert(FontFamily::Proportional, p_list.clone());
    f.families.insert(FontFamily::Monospace, mit(mono, &standard_mono));
    f.families.insert(FontFamily::Name(FETT.into()), fett_list);
    ctx.set_fonts(f);
    ctx.global_style_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, FontFamily::Name(FETT.into()))),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 6.0);
        s.spacing.interact_size.y = 30.0;
    });
}

// ---------- Bausteine ----------
pub fn fett(t: impl Into<String>) -> RichText {
    RichText::new(t).family(FontFamily::Name(FETT.into()))
}

pub fn klein(t: impl Into<String>) -> RichText {
    RichText::new(t).size(12.5).color(p().muted)
}

pub fn mono(t: impl Into<String>) -> RichText {
    RichText::new(t).family(FontFamily::Monospace).size(12.5)
}

pub fn kurz(h: &str, n: usize) -> String {
    if h.is_empty() {
        "–".into()
    } else {
        format!("{}…", h.chars().take(n).collect::<String>())
    }
}

pub fn sec_t(ui: &mut Ui, t: &str) {
    ui.label(fett(t.to_uppercase()).size(11.5).color(p().muted).extra_letter_spacing(0.6));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Art {
    Ok,
    Warn,
    Bad,
    Acc,
    Info,
    Neutral,
}

impl Art {
    pub fn aus(s: &str) -> Art {
        match s {
            "ok" => Art::Ok,
            "warn" => Art::Warn,
            "bad" => Art::Bad,
            "acc" => Art::Acc,
            "info" => Art::Info,
            _ => Art::Neutral,
        }
    }
    pub fn farben(self) -> (Color32, Color32) {
        let c = p();
        match self {
            Art::Ok => (c.ok, c.ok_soft),
            Art::Warn => (c.warn, c.warn_soft),
            Art::Bad => (c.bad, c.bad_soft),
            Art::Acc => (c.accent_ink, c.accent_soft),
            Art::Info => (c.info, c.info_soft),
            Art::Neutral => (c.muted, c.sunken),
        }
    }
}

/// Kleines Etikett. Von Hand gezeichnet: behält seine Größe auch in Tabellenzellen.
pub fn tag(ui: &mut Ui, t: impl Into<String>, art: Art) {
    let (fg, bg) = art.farben();
    let g = ui.painter().layout_no_wrap(t.into(), FontId::new(11.5, FontFamily::Name(FETT.into())), fg);
    let size = Vec2::new(g.size().x + 16.0, g.size().y + 4.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(99), bg);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
}

/// Text ohne Zeilenumbruch (für Tabellenzellen).
pub fn zeile(ui: &mut Ui, t: RichText) -> egui::Response {
    ui.add(egui::Label::new(t).extend())
}

pub fn knopf(ui: &mut Ui, t: &str, primaer: bool, aktiv: bool) -> bool {
    let c = p();
    let (fill, fg, stroke) = if primaer { (c.accent, c.on_accent, c.accent) } else { (c.surface, c.ink, c.line2) };
    let b = egui::Button::new(fett(t).color(if aktiv { fg } else { c.muted }))
        .fill(if aktiv { fill } else { c.sunken })
        .stroke(Stroke::new(1.0, if aktiv { stroke } else { c.line }))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(aktiv, b).clicked()
}

pub fn knopf_klein(ui: &mut Ui, t: &str, primaer: bool, aktiv: bool) -> bool {
    let c = p();
    let (fill, fg, stroke) = if primaer { (c.accent, c.on_accent, c.accent) } else { (c.surface, c.ink, c.line2) };
    let b = egui::Button::new(RichText::new(t).size(13.0).color(if aktiv { fg } else { c.muted }))
        .fill(if aktiv { fill } else { c.sunken })
        .stroke(Stroke::new(1.0, if aktiv { stroke } else { c.line }))
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add_enabled(aktiv, b).clicked()
}

pub fn knopf_gefahr(ui: &mut Ui, t: &str) -> bool {
    let c = p();
    let b = egui::Button::new(RichText::new(t).size(13.0).color(c.bad))
        .fill(c.bad_soft)
        .stroke(Stroke::new(1.0, c.bad))
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(b).clicked()
}

pub fn link(ui: &mut Ui, t: &str) -> bool {
    ui.add(egui::Label::new(RichText::new(t).color(p().accent_ink).underline()).extend().sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub fn karte() -> Frame {
    let c = p();
    Frame::new().fill(c.surface).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(22))
}

pub fn hinweis_box(art: Art) -> Frame {
    let (fg, bg) = art.farben();
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.35)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
}

pub fn symbol_kreis(ui: &mut Ui, sym: &str, art: Art) {
    let (fg, bg) = art.farben();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 11.0, bg);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, sym, FontId::new(12.5, FontFamily::Name(FETT.into())), fg);
}

/// Markenzeichen oben links: orangenes Quadrat mit "H".
pub fn symbol_kreis_eckig(ui: &mut Ui) {
    let c = p();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), c.accent);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "H", FontId::new(12.5, FontFamily::Name(FETT.into())), c.on_accent);
}

pub const STEPS: [&str; 6] = ["Auftrag", "Agent", "Prüfung", "Freigabe", "Ergebnis", "Abschluss"];

pub fn stepper(ui: &mut Ui, n: usize) {
    let c = p();
    ui.horizontal(|ui| {
        for (i, s) in STEPS.iter().enumerate() {
            let (sym, art) = if i < n { ("✓", Art::Ok) } else if i == n { (["1", "2", "3", "4", "5", "6"][i], Art::Acc) } else { (["1", "2", "3", "4", "5", "6"][i], Art::Neutral) };
            symbol_kreis(ui, sym, art);
            let t = if i == n { fett(*s).color(c.ink) } else { RichText::new(*s).color(if i < n { c.ink2 } else { c.muted }) };
            ui.label(t);
            if i + 1 < STEPS.len() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(36.0, 22.0), egui::Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, if i < n { c.ok } else { c.line2 }));
            }
        }
    });
}

// ---------- Zeit ----------
pub fn uhr(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

pub fn wann(iso: &str) -> String {
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(iso) {
        return d.with_timezone(&chrono::Local).format("%d.%m.%y, %H:%M").to_string();
    }
    if let Ok(d) = chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S") {
        return d.format("%d.%m.%y, %H:%M").to_string();
    }
    "–".into()
}

pub fn datum(iso: &str) -> String {
    let t: Vec<&str> = iso.get(..10).unwrap_or("").split('-').collect();
    if t.len() == 3 {
        format!("{}.{}.{}", t[2], t[1], t[0])
    } else {
        String::new()
    }
}

/// Kleines Programmsymbol (orangenes Quadrat mit hellem Balken), ohne Bilddatei.
pub fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let i = (y * n + x) * 4;
            let rand = 10.0f32;
            let dx = (x as f32 + 0.5).clamp(rand, n as f32 - rand) - (x as f32 + 0.5);
            let dy = (y as f32 + 0.5).clamp(rand, n as f32 - rand) - (y as f32 + 0.5);
            let innen = (dx * dx + dy * dy).sqrt() <= rand;
            if !innen {
                continue;
            }
            let h = (18..=46).contains(&x) && ((18..=46).contains(&y)) && (x <= 25 || x >= 39 || (29..=35).contains(&y));
            let (r, g, b) = if h { (255, 255, 255) } else { (0xE1, 0x5A, 0x0B) };
            rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
