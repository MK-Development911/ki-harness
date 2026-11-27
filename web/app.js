"use strict";
/* KI-Harness · Oberfläche für Analystinnen.
   Alle Prüfungen und Entscheidungen laufen auf dem Server; diese Seite zeigt Zustand und sendet Entscheidungen. */

/* ---------- Hilfen ---------- */
const $ = s => document.querySelector(s);
const esc = s => String(s ?? "").replace(/[&<>"]/g, c => ({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;"}[c]));
const norm = s => String(s).replace(/\s+/g, " ").trim();
const fmt = iso => iso ? String(iso).slice(0, 10).split("-").reverse().join(".") : "";
const uhr = iso => iso ? new Date(iso).toLocaleTimeString("de-DE") : "";
const wann = iso => iso ? new Date(iso).toLocaleString("de-DE", {dateStyle:"short", timeStyle:"short"}) : "–";
const kurz = (h, n = 12) => h ? h.slice(0, n) + "…" : "–";
const sek = since => Math.max(0, Math.floor((Date.now() - since) / 1000)) + " s";

const ICON = {
  sun:'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>',
  moon:'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
  alert:'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><path d="M12 9v4M12 17h.01"/></svg>',
  upload:'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5M12 3v12"/></svg>',
};
const STEPS = ["Auftrag", "Agent", "Prüfung", "Freigabe", "Ergebnis"];
const CHECKS = ["In Fallakte", "Zitat wörtlich", "Vom Agenten gelesen"];
const PH = {auftrag:"Auftrag", zugriff:"Zugriffe des Agenten", pruefung:"Antwort und Prüfung", freigabe:"Freigabe und Ausführung"};
const LBL = {neu:"wird geprüft", korrigiert:"Agent korrigiert", fakt:"Belegter Fakt", schluss:"KI-Schlussfolgerung",
  abgewiesen:"Beleg abgewiesen", bestaetigt:"Von Analystin bestätigt", verworfen:"Verworfen", ausgeschlossen:"Ausgeschlossen",
  abweichung:"Weicht vom Beleg ab"};
const LBL_KEY = Object.fromEntries(Object.entries(LBL).map(([k, v]) => [v, k]));
LBL_KEY["Schlussfolgerung bestätigt"] = "bestaetigt";  // ältere Nachweise
const CHIP = {fakt:"ok", schluss:"warn", bestaetigt:"warn", abgewiesen:"bad", verworfen:"", ausgeschlossen:"", abweichung:"warn"};
const SYM = {fakt:"✓", schluss:"?", bestaetigt:"✓", abgewiesen:"✕", verworfen:"–", ausgeschlossen:"–", neu:"…", korrigiert:"…", abweichung:"!"};
const OFFEN = ["neu", "korrigiert", "abgewiesen", "schluss", "abweichung"];
const BEISPIEL = "F-2026-0815";
const FRAGE_BEISPIEL = "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten. Belege jede Aussage mit einer Stelle aus der Fallakte.";
const FRAGE_STANDARD = "Prüfe den Alarm. Belege jede Aussage mit einer Stelle aus der Fallakte.";
const BEGR_BEISPIEL = "Fakten am Original geprüft. Neun Einzahlungen knapp unter 10.000 € in kurzer Zeit bei 60.000 € Jahresumsatz tragen die Schlussfolgerung. Die Erklärung des Kunden ist ohne Quittungen nicht belegt.";

/* ---------- Zustand ---------- */
let STATUS = null;          // Modelle, Analystin
let R = {name:"faelle"};    // aktuelle Route
let FAELLE = [];            // Übersicht
const FALL = {};            // Falldetails mit Texten
let S = null;               // aktuelle Sitzung (live oder Archiv)
let U = null;               // Bedienzustand der Sitzung
let pollT = null;
let NEU = {titel:"", alarm:"", docs:[]};
let AUFTRAG = {};           // Entwurf des Auftrags je Fall
let MODUS = null;
let DOKSEL = {};            // angezeigtes Dokument je Fall
let PR = {liste:[], daten:null, nr:null, sim:null};

const freshU = () => ({step:null, tab:null, sel:null, opened:{}, begr:"", raw:false, showRunde:null, loop:null, kette:null});

/* ---------- Server ---------- */
async function api(method, path, body) {
  const opt = {method};
  if (body instanceof FormData) opt.body = body;
  else if (body) { opt.headers = {"Content-Type":"application/json"}; opt.body = JSON.stringify(body); }
  const r = await fetch(path, opt);
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(typeof j.detail === "string" ? j.detail : r.statusText);
  return j;
}
function toast(t) { const el = $("#toast"); el.textContent = t; el.classList.add("on"); clearTimeout(toast.t); toast.t = setTimeout(() => el.classList.remove("on"), 4000); }

async function ladeStatus() {
  try { STATUS = await api("GET", "/api/status"); } catch { return; }
  const o = STATUS.modi.find(m => m.id === "ollama");
  const p = $("#mstat");
  p.className = "pill " + (o.ok ? "ok" : "warn");
  p.querySelector("span").textContent = o.ok ? `Mistral lokal bereit · ${STATUS.ollama.modell}` : o.hinweis;
  $("#user").innerHTML = `<b>${esc(STATUS.analystin)}</b>AML-Analyse`;
}

/* ---------- Thema ---------- */
function setTheme(t) {
  document.documentElement.dataset.theme = t;
  localStorage.setItem("harness-theme", t);
  $("#themeBtn").innerHTML = t === "dark" ? ICON.sun : ICON.moon;
}

/* ---------- Navigation ---------- */
function route() {
  const [a, b] = location.hash.replace(/^#\/?/, "").split("/");
  return {name:a || "faelle", id:b ? decodeURIComponent(b) : null};
}
async function go() {
  clearTimeout(pollT);
  R = route();
  const navKey = {fall:"faelle", neu:"faelle", s:"sitzungen"}[R.name] || R.name;
  document.querySelectorAll("#nav a").forEach(a => a.classList.toggle("on", a.dataset.nav === navKey));
  try {
    if (R.name === "faelle") { FAELLE = await api("GET", "/api/faelle"); }
    else if (R.name === "fall") { await ladeFall(R.id, true); }
    else if (R.name === "s") {
      if (!S || S.id !== R.id) { U = freshU(); }
      S = await api("GET", `/api/sitzungen/${encodeURIComponent(R.id)}`);
      if (!S.archiviert) await ladeFall(S.fall);
      if (S.busy) planePoll();
    }
    else if (R.name === "sitzungen") { PR.liste = await api("GET", "/api/sitzungen"); }
    else if (R.name === "pruefer") {
      PR.liste = await api("GET", "/api/sitzungen");
      if (R.id) { if (!PR.daten || PR.daten.id !== R.id) { PR.nr = null; PR.sim = null; } PR.daten = await api("GET", `/api/pruefer/${encodeURIComponent(R.id)}`); }
      else PR.daten = null;
    }
  } catch (e) {
    $("#app").innerHTML = `<div class="page narrow"><div class="err">${esc(e.message)}</div><p><a href="#/">Zur Fallübersicht</a></p></div>`;
    return;
  }
  render();
  window.scrollTo(0, 0);
}
async function ladeFall(fid, neu) { if (neu || !FALL[fid]) FALL[fid] = await api("GET", `/api/faelle/${encodeURIComponent(fid)}`); return FALL[fid]; }

function render() {
  const v = {faelle:viewFaelle, neu:viewNeu, fall:viewFall, s:viewSitzung, sitzungen:viewSitzungen, pruefer:viewPruefer}[R.name] || viewFaelle;
  $("#app").innerHTML = v();
  if (R.name === "s") afterSide();
}

/* =================================================================== */
/* Fälle                                                               */
/* =================================================================== */
function viewFaelle() {
  const card = f => {
    const frei = f.dokumente.filter(d => d.fall).length, gesp = f.dokumente.length - frei;
    return `<a class="card case" href="#/fall/${encodeURIComponent(f.id)}">
      <div><div class="id">${esc(f.id)}</div><h3>${esc(f.titel)}</h3></div>
      <div class="al">${esc(f.alarm)}</div>
      <div class="ft"><span class="tag ok">${frei} in Fallakte</span>${gesp ? `<span class="tag">${gesp} gesperrt</span>` : ""}${f.eingebaut ? '<span class="tag acc">Beispiel</span>' : ""}
      <span class="sp"></span>${f.aktive_sitzungen.length ? '<span class="tag warn">Prüfung offen</span>' : ""}</div></a>`;
  };
  return `<div class="page">
    <div class="ph"><div><h1>Fälle</h1><p>Wähle einen Fall und beauftrage den Agenten. Jede Aussage wird am Original geprüft.</p></div>
    <span class="sp"></span><a class="btn primary" href="#/neu">+ Neuer Fall</a></div>
    ${FAELLE.length ? `<div class="cases">${FAELLE.map(card).join("")}</div>` : `<div class="card empty"><b>Noch keine Fälle</b>Lege einen Fall an und lade Dokumente hoch.</div>`}
  </div>`;
}

/* =================================================================== */
/* Neuer Fall                                                          */
/* =================================================================== */
function viewNeu() {
  const busy = NEU.docs.some(d => d.lädt);
  const ok = NEU.titel.trim().length >= 3 && NEU.docs.some(d => d.id && d.freigegeben) && !busy;
  const row = (d, i) => {
    if (d.lädt) return `<div class="up"><span class="fi">…</span><div><b>${esc(d.datei)}</b><div class="hint"><span class="spark sm"></span> wird gelesen und gehasht …</div></div><span></span></div>`;
    if (d.fehler) return `<div class="up"><span class="fi">!</span><div><b>${esc(d.datei)}</b><div class="err" style="margin-top:6px">${esc(d.fehler)}</div></div><button class="btn ghost sm" data-act="up-weg" data-i="${i}">Entfernen</button></div>`;
    return `<div class="up"><span class="fi ${esc(d.format)}">${esc(d.format)}</span>
      <div><input class="input" data-up="titel" data-i="${i}" value="${esc(d.titel)}" aria-label="Titel des Dokuments">
        <div class="hint" style="margin-top:4px">${esc(d.datei)} · ${d.zeichen.toLocaleString("de-DE")} Zeichen · <span class="hash" title="SHA-256 der Originaldatei">${kurz(d.original_sha256)}</span></div>
        <div class="row"><span class="seg acc"><button type="button" class="${d.freigegeben ? "on" : ""}" data-act="up-frei" data-i="${i}" data-v="1">In Fallakte</button><button type="button" class="${d.freigegeben ? "" : "on"}" data-act="up-frei" data-i="${i}" data-v="0">Gesperrt</button></span>
        ${d.freigegeben ? "" : `<input class="input" style="flex:1;min-width:180px" data-up="grund" data-i="${i}" value="${esc(d.grund)}" placeholder="Grund der Sperre">`}
        <button type="button" class="link" data-act="up-zeig" data-i="${i}">${d.zeig ? "Text ausblenden" : "Erkannten Text ansehen"}</button></div>
        ${d.zeig ? `<pre>${esc(d.vorschau)}${d.zeichen > d.vorschau.length ? "\n…" : ""}</pre>` : ""}
      </div><button class="btn ghost sm" data-act="up-weg" data-i="${i}" aria-label="Entfernen">✕</button></div>`;
  };
  return `<div class="page narrow">
    <div class="crumb"><a href="#/">Fälle</a> / Neuer Fall</div>
    <div class="ph"><div><h1>Neuer Fall</h1><p>Dokumente hochladen und festlegen, was der Agent lesen darf.</p></div></div>
    <div class="card pad">
      <div class="field"><label class="f" for="nTitel">Titel</label><input class="input" id="nTitel" value="${esc(NEU.titel)}" placeholder="z. B. Handelshaus Rhein-Main GmbH – Zahlungsdurchlauf"></div>
      <div class="field"><label class="f" for="nAlarm">Alarm aus dem Monitoring</label><textarea class="input" id="nAlarm" rows="3" placeholder="Was ist aufgefallen?">${esc(NEU.alarm)}</textarea></div>
      <label class="f">Dokumente</label>
      <label class="drop" id="drop" for="nDatei">${ICON.upload}<b>Dateien hierher ziehen oder klicken</b><span class="hint">TXT, PDF, DOCX · Text wird beim Upload erkannt, gehasht und als Original archiviert</span></label>
      <input type="file" id="nDatei" multiple accept=".txt,.md,.csv,.pdf,.docx" hidden>
      <div class="ups">${NEU.docs.map(row).join("")}</div>
      <div class="foot"><button class="btn primary lg" data-act="fall-anlegen" ${ok ? "" : "disabled"}>Fall anlegen</button>
      <span class="hint">${busy ? "Dokumente werden gelesen …" : !NEU.docs.length ? "Mindestens ein Dokument hochladen." : !NEU.docs.some(d => d.id && d.freigegeben) ? "Mindestens ein Dokument muss in der Fallakte liegen." : NEU.titel.trim().length < 3 ? "Titel fehlt." : ""}</span></div>
    </div>
    <p class="hint" style="margin-top:14px">Beispielfälle zum Vorführen liegen im Ordner <span class="mono">beispielfaelle</span>; jede <span class="mono">FALL.md</span> enthält Titel, Alarm, Auftrag und welche Datei gesperrt wird.</p>
  </div>`;
}
async function hochladen(files) {
  for (const f of files) {
    const eintrag = {datei:f.name, lädt:true};
    NEU.docs.push(eintrag); render();
    const fd = new FormData(); fd.append("datei", f);
    try { Object.assign(eintrag, await api("POST", "/api/dokumente", fd), {freigegeben:true, grund:""}); }
    catch (e) { eintrag.fehler = e.message; }
    eintrag.lädt = false;
    if (R.name === "neu") render();
  }
}
async function fallAnlegen() {
  try {
    const f = await api("POST", "/api/faelle", {titel:NEU.titel, alarm:NEU.alarm,
      dokumente:NEU.docs.filter(d => d.id).map(d => ({id:d.id, titel:d.titel, freigegeben:d.freigegeben, grund:d.grund}))});
    NEU = {titel:"", alarm:"", docs:[]};
    toast(`Fall ${f.id} angelegt.`);
    location.hash = `#/fall/${encodeURIComponent(f.id)}`;
  } catch (e) { toast(e.message); }
}

/* =================================================================== */
/* Fall · Auftrag                                                      */
/* =================================================================== */
function modiFuer(f) {
  const aufz = (f.aufzeichnungen || []).length;
  return (STATUS ? STATUS.modi : []).map(m => {
    if (m.id === "skript") return {...m, ok:m.ok && f.id === BEISPIEL, hinweis:f.id === BEISPIEL ? m.hinweis : "nur für den Beispielfall"};
    if (m.id === "wiedergabe") return {...m, ok:aufz > 0, hinweis:aufz ? `${aufz} Aufzeichnung${aufz > 1 ? "en" : ""} · schnell, gleiches Ergebnis` : "noch kein echter Lauf zu diesem Fall"};
    return m;
  });
}
let QUELLE = {};
function viewFall() {
  const f = FALL[R.id];
  const modi = modiFuer(f);
  if (!MODUS || !modi.find(m => m.id === MODUS && m.ok)) MODUS = (modi.find(m => m.id === STATUS?.standard && m.ok) || modi.find(m => m.ok) || {}).id;
  const aufz = f.aufzeichnungen || [];
  if (MODUS === "wiedergabe" && !aufz.find(a => a.sitzung === QUELLE[f.id])) QUELLE[f.id] = aufz[0]?.sitzung;
  const quelle = MODUS === "wiedergabe" ? aufz.find(a => a.sitzung === QUELLE[f.id]) : null;
  const frage = quelle ? quelle.auftrag : AUFTRAG[f.id] ?? (f.id === BEISPIEL ? FRAGE_BEISPIEL : FRAGE_STANDARD);
  const aufzWahl = quelle ? `<div class="field" style="margin-top:14px"><label class="f" for="quelle">Aufzeichnung</label>
    <select class="input" id="quelle">${aufz.map(a => `<option value="${esc(a.sitzung)}" ${a.sitzung === quelle.sitzung ? "selected" : ""}>${wann(a.datum)} · ${esc(a.modell)} · ${a.runden} Runde${a.runden > 1 ? "n" : ""} · ${esc(a.sitzung)}</option>`).join("")}</select>
    <div class="hint" style="margin-top:6px">Die Antworten des Modells kommen aus diesem echten Lauf. Dokumentzugriffe, Sperren, Prüfskript und Hash-Kette laufen bei der Wiedergabe echt mit. Der Auftrag ist der aus der Aufzeichnung.</div></div>` : "";
  const mode = m => `<label class="mode ${m.id === MODUS ? "on" : ""} ${m.ok ? "" : "off"}"><input type="radio" name="modus" value="${m.id}" ${m.id === MODUS ? "checked" : ""} ${m.ok ? "" : "disabled"}><span><b>${esc(m.titel)}</b><small>${esc(m.hinweis)}</small></span></label>`;
  const sel = DOKSEL[f.id] || f.dokumente.find(d => d.fall)?.id;
  const doc = d => `<li class="doc ${d.fall ? "" : "locked"}" ${d.fall ? `data-act="dok-zeig" data-id="${esc(d.id)}" style="cursor:pointer;${d.id === sel ? "border-color:var(--accent)" : ""}"` : ""}>
    <span class="fi ${esc(d.format || "txt")}">${esc(d.format || "txt")}</span>
    <div class="nm"><b>${esc(d.titel)}</b><small>${fmt(d.datum)}${d.fall ? "" : " · " + esc(d.grund || "gesperrt")}</small></div>
    ${d.fall ? '<span class="tag ok">für Agent frei</span>' : '<span class="tag">gesperrt</span>'}</li>`;
  const cur = f.dokumente.find(d => d.id === sel);
  const warn = MODUS === "mistral-cloud" ? '<div class="err" style="margin-top:12px">Achtung: Im Cloud-Modus gehen die Dokumente an Mistral. Nur mit Testdaten verwenden.</div>' : "";
  return `<div class="page">
    <div class="crumb"><a href="#/">Fälle</a> / ${esc(f.id)}</div>
    <div class="ph"><div><h1>${esc(f.titel)}</h1><p>${esc(f.id)}${f.eingebaut ? " · Beispielfall" : f.erstellt ? " · angelegt " + wann(f.erstellt) : ""}</p></div><span class="sp"></span>
    ${f.eingebaut ? "" : '<button class="btn ghost sm" data-act="fall-loeschen">Fall löschen</button>'}</div>
    ${stepper(0)}
    <div class="work">
      <section class="card main">
        <h2>Auftrag an den Agenten</h2><p class="lead">Der Agent liest nur über den Harness und muss jede Aussage wörtlich belegen.</p>
        <div class="alarm">${ICON.alert}<div><b>Alarm:</b> ${esc(f.alarm)}</div></div>
        ${f.aktive_sitzungen.length ? `<div class="note" style="margin-bottom:18px">Es gibt eine offene Prüfung zu diesem Fall. <a href="#/s/${encodeURIComponent(f.aktive_sitzungen[f.aktive_sitzungen.length - 1])}">Fortsetzen</a></div>` : ""}
        <div class="field"><label class="f" for="frage">Auftrag</label><textarea class="input" id="frage" rows="4" ${quelle ? "readonly" : ""}>${esc(frage)}</textarea></div>
        <label class="f">Modell</label><div class="modes">${modi.map(mode).join("")}</div>${aufzWahl}${warn}
        <div class="foot"><button class="btn primary lg" data-act="starten" ${MODUS ? "" : "disabled"}>Prüfung starten</button>
        <span class="hint">${MODUS === "ollama" ? "Alle Daten bleiben auf diesem Rechner." : MODUS === "skript" ? "Fester Ablauf ohne KI, gleiche Prüfung." : MODUS === "wiedergabe" ? "Etwa 1 Sekunde pro Agentenschritt." : `Kein Modell bereit. Ollama starten und <span class="mono">ollama pull ${esc(STATUS?.ollama?.modell || "mistral-nemo")}</span> ausführen.`}</span></div>
      </section>
      <aside class="card side">
        <div class="pad" style="padding-bottom:12px;flex:none"><div class="sec-t">Dokumente des Falls</div><ul class="docs">${f.dokumente.map(doc).join("")}</ul></div>
        ${cur ? `<div class="where"><b>${esc(cur.titel)}</b><span>${fmt(cur.datum)}</span><span class="hash" title="SHA-256 des Textes">${kurz(cur.sha256)}</span></div><div class="view" style="min-height:240px"><pre class="orig">${esc(f.texte[cur.id] || "")}</pre></div>` : ""}
      </aside>
    </div></div>`;
}
async function starten() {
  const f = FALL[R.id];
  const frage = ($("#frage").value || "").trim();
  if (MODUS !== "wiedergabe") AUFTRAG[f.id] = frage;
  try {
    const s = await api("POST", "/api/sitzungen", {fall:f.id, frage, modus:MODUS, quelle:MODUS === "wiedergabe" ? QUELLE[f.id] : null});
    S = s; U = freshU();
    location.hash = `#/s/${encodeURIComponent(s.id)}`;
  } catch (e) { toast(e.message); }
}
function stepper(n) {
  return `<ol class="stepper">${STEPS.map((s, i) => `<li class="${i < n ? "done" : i === n ? "now" : ""}"><i>${i < n ? "✓" : i + 1}</i>${s}</li>`).join("")}</ol>`;
}

/* =================================================================== */
/* Sitzung                                                             */
/* =================================================================== */
const claim = id => S.claims.find(x => x.id === id);
const basisOf = c => c.basiert_auf || [];
function refsWithEv(c) {
  if (c.belege.length) return c.belege.map((b, i) => ({b, p:c.ev ? c.ev.per[i] : null, aus:c.id}));
  return basisOf(c).flatMap(bid => { const x = claim(bid); return x ? x.belege.map((b, i) => ({b, p:x.ev ? x.ev.per[i] : null, aus:bid})) : []; });
}
function stepOf() {
  if (S.ergebnis) return 4;
  if (!S.claims.length) return 1;
  return U.step ?? 2;
}
function planePoll() {
  clearTimeout(pollT);
  pollT = setTimeout(async () => {
    if (R.name !== "s" || !S || S.archiviert) return;
    try { setState(await api("GET", `/api/sitzungen/${encodeURIComponent(S.id)}`)); } catch (e) { toast(e.message); }
  }, 650);
}
function setState(neu) {
  const warBusy = S && S.busy, hatteClaims = S && S.claims && S.claims.length;
  S = neu;
  if (warBusy && !S.busy) {
    if (U.loop) { select(U.loop); U.loop = null; }
    else if (!hatteClaims && S.claims.length) U.step = 1;  // erst Zusammenfassung zeigen
  }
  if (R.name === "s") render();
  if (S.busy) planePoll();
}
async function act(method, path, body) {
  try { setState(await api(method, path, body)); return true; } catch (e) { toast(e.message); return false; }
}
function select(id, i) { U.sel = {id, i:i || 0}; U.opened[id] = true; U.tab = "beleg"; }
function thinkHtml(cls = "") {
  if (!S || !S.denkt) return "";
  return `<span class="spark ${cls}" aria-hidden="true"></span><span>${esc(S.denkt.text)}</span><span class="tsec">${sek(S.denkt.seit)}</span>`;
}
setInterval(() => { const el = document.querySelector(".tsec"); if (el && S && S.denkt) el.textContent = sek(S.denkt.seit); }, 250);

function viewSitzung() {
  if (S.archiviert) return viewArchiv();
  const st = stepOf();
  const defTab = {1:"log", 2:"beleg", 3:"beleg", 4:"nachweis"}[st];
  if (!U.tab || (U.tab === "nachweis" && !S.nachweis)) U.tab = defTab;
  const main = st === 1 ? stepAgent() : st === 2 ? stepPruefung() : st === 3 ? stepFreigabe() : stepErgebnis();
  return `<div class="page">
    <div class="crumb"><a href="#/">Fälle</a> / <a href="#/fall/${encodeURIComponent(S.fall)}">${esc(S.fall_titel)}</a> / Prüfung</div>
    <div class="ph"><div><h1>${esc(S.fall_titel)}</h1><p>Sitzung <span class="mono">${esc(S.id)}</span> · ${esc(S.modell)}</p></div></div>
    ${stepper(st)}
    ${S.wiedergabe ? `<div class="note" style="margin-bottom:16px">▶ <b>Wiedergabe</b> der Aufzeichnung <span class="mono">${esc(S.wiedergabe.quelle)}</span>: Die Modellantworten stammen aus diesem echten Lauf. Dokumentzugriffe, Sperren, Prüfskript und Hash-Kette laufen jetzt echt.</div>` : ""}
    <div class="work"><section class="card main">${main}</section>
    <aside class="card side">${sideTabs()}<div class="view" id="view">${sideBody()}</div></aside></div></div>`;
}

function stepAgent() {
  const f = FALL[S.fall];
  const feed = S.log.filter(e => e.phase !== "auftrag" && e.phase !== "freigabe").map(e => {
    const c = e.chip ? e.chip[0] : e.wer === "Agent" ? "acc" : "";
    const sym = c === "ok" ? "✓" : c === "bad" ? "✕" : e.wer === "Prüfskript" ? "§" : "•";
    return `<li><span class="ic ${c}">${sym}</span><div>${esc(e.wer)} ${esc(e.text)}${e.sub ? `<small>${esc(e.sub)}</small>` : ""}</div><time>${uhr(e.zeit)}</time></li>`;
  }).join("");
  const n = k => S.claims.filter(c => c.status === k).length;
  let head;
  if (S.busy) head = `<div class="live">${thinkHtml()}</div>`;
  else if (S.fehler) head = `<div class="err" style="margin-bottom:16px"><b>Der Agent konnte nicht arbeiten.</b><br>${esc(S.fehler)}</div>`;
  else head = `<div class="stats"><div class="stat"><b>${S.claims.length}</b><span>Aussagen</span></div><div class="stat ok"><b>${n("fakt")}</b><span>belegt</span></div>
    <div class="stat warn"><b>${n("schluss") + n("abweichung")}</b><span>zu prüfen</span></div><div class="stat bad"><b>${n("abgewiesen")}</b><span>abgewiesen</span></div></div>`;
  const docs = f ? f.dokumente.map(d => {
    const a = S.zugriff[d.id];
    const t = a === "gelesen" ? '<span class="tag ok">gelesen</span>' : a === "verweigert" ? '<span class="tag bad">verweigert</span>' : d.fall ? '<span class="tag">nicht gelesen</span>' : '<span class="tag">gesperrt</span>';
    return `<li class="doc ${d.fall ? "" : "locked"}"><span class="fi ${esc(d.format || "txt")}">${esc(d.format || "txt")}</span><div class="nm"><b>${esc(d.titel)}</b></div>${t}</li>`;
  }).join("") : "";
  return `<h2>${S.busy ? "Der Agent arbeitet" : S.fehler ? "Abgebrochen" : "Antwort ist da"}</h2>
    <p class="lead">${S.busy ? "Jeder Zugriff geht über den Harness und wird protokolliert." : S.fehler ? "Der Fehler steht auch im Protokoll." : "Das Prüfskript hat jeden Beleg am Original geprüft."}</p>
    ${head}
    <div class="sec-t" style="margin-top:18px">Verlauf</div><ul class="feed">${feed || '<li><span class="ic">•</span><div class="muted">Wartet auf den ersten Schritt …</div><span></span></li>'}</ul>
    <div class="sec-t" style="margin-top:20px">Dokumente</div><ul class="docs">${docs}</ul>
    <div class="foot">${!S.busy && !S.fehler ? '<button class="btn primary lg" data-act="zur-pruefung">Aussagen prüfen →</button>' : ""}
    ${S.fehler ? `<a class="btn" href="#/fall/${encodeURIComponent(S.fall)}">Zurück zum Fall</a>` : ""}</div>`;
}

function claimCard(c) {
  const sel = U.sel && U.sel.id === c.id ? "sel" : "";
  const docs = [...new Set(c.belege.map(b => b.dokument))].join(", ");
  const typ = c.typ === "fakt" ? "Fakt" : "Schlussfolgerung";
  let meta = "", gr = "", si = SYM[c.status] || "•";
  if (c.status === "korrigiert" || c.status === "neu") { si = '<span class="spark sm"></span>'; meta = S.busy && U.loop === c.id ? thinkHtml("sm").replace('<span class="spark sm" aria-hidden="true"></span>', "") : LBL[c.status]; }
  else if (c.status === "abgewiesen") { meta = esc(docs); gr = `<div class="gr">${c.ev.gruende.map(esc).join("<br>")}</div>`; }
  else if (c.status === "abweichung") { meta = `${esc(docs)} · Zitate wörtlich korrekt`; gr = `<div class="gr warn">${c.ev.abweichungen.map(esc).join("<br>")}</div>`; }
  else if (c.typ === "fakt") meta = `${esc(docs)}${c.belege.length > 1 ? ` · ${c.belege.length} Stellen` : ""}`;
  else meta = `stützt sich auf ${esc(basisOf(c).join(", "))}${c.belege.length ? ` · ${c.belege.length} Belege` : ""}`;
  let acts = "";
  if (!S.busy) {
    const mehr = S.runde < S.max_runden;
    if (c.status === "abgewiesen") acts = `<div class="acts"><button class="btn primary sm" data-act="zurueck" data-id="${esc(c.id)}" ${mehr ? "" : "disabled"}>Zurück an den Agenten</button><button class="btn sm" data-act="dec" data-id="${esc(c.id)}" data-v="ausgeschlossen">Ausschließen</button>${mehr ? "" : `<span class="hint">Höchstens ${S.max_runden} Runden</span>`}</div>`;
    if (c.status === "schluss") { const o = U.opened[c.id]; acts = `<div class="acts"><button class="btn primary sm" data-act="dec" data-id="${esc(c.id)}" data-v="bestaetigt" ${o ? "" : "disabled"}>Bestätigen</button><button class="btn sm" data-act="dec" data-id="${esc(c.id)}" data-v="verworfen" ${o ? "" : "disabled"}>Verwerfen</button>${o ? "" : '<span class="hint">Erst die Grundlagen rechts ansehen</span>'}</div>`; }
    if (c.status === "abweichung") { const o = U.opened[c.id]; acts = `<div class="acts"><button class="btn primary sm" data-act="zurueck" data-id="${esc(c.id)}" ${mehr ? "" : "disabled"}>Zurück an den Agenten</button><button class="btn sm" data-act="dec" data-id="${esc(c.id)}" data-v="bestaetigt" ${o ? "" : "disabled"}>Trotzdem bestätigen</button><button class="btn sm" data-act="dec" data-id="${esc(c.id)}" data-v="ausgeschlossen">Ausschließen</button>${o ? "" : '<span class="hint">Zum Bestätigen erst die Belege rechts ansehen</span>'}</div>`; }
    if (c.status === "verworfen" && mehr) acts =`<div class="acts"><button class="btn sm" data-act="hinweis" data-id="${esc(c.id)}">Mit Hinweis zurück an den Agenten</button></div>`;
  }
  return `<article class="claim c-${c.status} ${sel}" data-claim="${esc(c.id)}" tabindex="0">
    <span class="si">${si}</span><div class="hd"><span class="cid">${esc(c.id)}</span><span>${typ}</span>${CHIP[c.status] !== undefined ? `<span class="tag ${CHIP[c.status]}">${LBL[c.status]}</span>` : ""}${c.runde > 1 ? `<span class="tag acc">Runde ${c.runde}</span>` : ""}</div>
    <div class="tx">${esc(c.aussage)}</div><div class="meta">${meta}</div>${gr}${acts}</article>`;
}
function stepPruefung() {
  const offen = S.claims.filter(c => OFFEN.includes(c.status));
  const erledigt = S.claims.length - offen.length;
  const grp = (titel, list, hint) => list.length ? `<div class="group"><div class="group-t">${titel}<span class="tag">${list.length}</span>${hint ? `<span class="hint" style="text-transform:none;letter-spacing:0;font-weight:400">${hint}</span>` : ""}</div><div class="claims">${list.map(claimCard).join("")}</div></div>` : "";
  const todo = S.claims.filter(c => ["abgewiesen", "abweichung", "schluss", "korrigiert", "neu"].includes(c.status));
  const abgew = S.claims.filter(c => c.status === "abgewiesen");
  const sammel = abgew.length > 1 && !S.busy && S.runde < S.max_runden && !S.wiedergabe
    ? `<div class="note" style="display:flex;align-items:center;gap:12px;margin-bottom:16px;flex-wrap:wrap"><span>${abgew.length} Aussagen abgewiesen. In einer Runde korrigieren lassen spart Runden (noch ${S.max_runden - S.runde} von ${S.max_runden}).</span><span style="flex:1"></span><button class="btn primary sm" data-act="zurueck-alle">Alle ${abgew.length} zurück an den Agenten</button></div>` : "";
  const wg = S.wiedergabe && !S.busy && abgew.length
    ? `<div class="note" style="margin-bottom:16px;display:flex;gap:12px;align-items:center;flex-wrap:wrap">${S.wiedergabe.naechste ? `<span>In der Aufzeichnung wurde als Nächstes <b>${esc(S.wiedergabe.naechste.join(", "))}</b> an den Agenten zurückgegeben.</span><span style="flex:1"></span><button class="btn primary sm" data-act="zurueck-wie-aufz">${esc(S.wiedergabe.naechste.join(", "))} zurückgeben</button>` : "Die Aufzeichnung enthält keine weitere Korrekturrunde. Abgewiesene Aussagen bitte ausschließen."}</div>` : "";
  return `<h2>Aussagen prüfen</h2><p class="lead">Klick auf eine Aussage zeigt rechts die Stelle im Original.</p>${wg}
    <div class="progress"><div class="bar"><i style="width:${S.claims.length ? erledigt / S.claims.length * 100 : 0}%"></i></div>${erledigt} von ${S.claims.length} geklärt</div>${sammel}
    ${S.fehler ? `<div class="err" style="margin-bottom:16px">${esc(S.fehler)}</div>` : ""}
    ${grp("Braucht deine Entscheidung", todo)}
    ${grp("Belegte Fakten", S.claims.filter(c => c.status === "fakt"), "vom Prüfskript bestätigt")}
    ${grp("Erledigt", S.claims.filter(c => ["bestaetigt", "verworfen", "ausgeschlossen"].includes(c.status)))}
    <div class="foot"><button class="btn primary lg" data-act="zur-freigabe" ${offen.length || S.busy ? "disabled" : ""}>Weiter zur Freigabe →</button>
    <span class="hint">${S.busy ? "Der Agent korrigiert …" : offen.length ? "Offen: " + offen.map(c => c.id).join(", ") : "Alles geklärt."}</span></div>`;
}
function stepFreigabe() {
  const li = c => { const used = c.status === "fakt" || c.status === "bestaetigt";
    return `<li class="${used ? "" : "out"}"><span class="si ${used ? (c.typ === "fakt" ? "ok" : "warn") : "no"}">${used ? "✓" : "–"}</span><div><span class="mono small muted">${esc(c.id)}</span> ${esc(c.aussage)}</div></li>`; };
  const used = S.claims.filter(c => c.status === "fakt" || c.status === "bestaetigt").length;
  return `<h2>Freigabe</h2><p class="lead">Nur belegte Fakten und bestätigte Schlussfolgerungen gehen in den Entwurf. Du trägst die Entscheidung.</p>
    <div class="sec-t">${used} von ${S.claims.length} Aussagen werden übernommen</div>
    <ul class="sum">${S.claims.map(li).join("")}</ul>
    <div class="field"><label class="f" for="begr">Begründung</label><textarea class="input" id="begr" rows="4" placeholder="Warum gibst du frei? (mindestens 20 Zeichen)">${esc(U.begr)}</textarea></div>
    <div class="foot"><button class="btn primary lg" id="rel" data-act="freigeben" ${U.begr.trim().length < 20 ? "disabled" : ""}>Freigeben und Entwurf erstellen</button>
    <button class="btn ghost" data-act="zurueck-pruefung">Zurück</button><span class="sp"></span>
    ${S.fall === BEISPIEL ? '<button class="link" data-act="demo-begr">Beispieltext</button>' : ""}</div>`;
}
function entwurfHtml(e) {
  return `<div class="doc-out"><h3>${esc(e.titel)}</h3><div class="hint">Fall ${esc(e.fall)} · freigegeben durch ${esc(e.erstellt_nach_freigabe_durch)} · ${esc(e.hinweis)}</div>
    <ol>${e.punkte.map(p => `<li>${esc(p.text)} <span class="fn">[${p.quellen.join(", ")}]</span>${p.typ !== "fakt" ? ' <span class="tag warn">bestätigte Schlussfolgerung</span>' : ""}</li>`).join("")}</ol>
    <div class="src">${e.quellen.map((q, i) => `<div>[${i + 1}] ${esc(q.dokument)}, Zeichen ${q.stelle.von}–${q.stelle.bis} <span class="hash">${kurz(q.dokument_sha256)}</span></div>`).join("")}</div></div>`;
}
function stepErgebnis() {
  return `<div class="done-banner">✓ Freigegeben · Entwurf erstellt · Nachweis abgelegt</div>
    ${entwurfHtml(S.ergebnis.entwurf)}
    <div class="foot"><a class="btn" href="#/pruefer/${encodeURIComponent(S.id)}">Im Prüfer ansehen</a><a class="btn ghost" href="#/fall/${encodeURIComponent(S.fall)}">Neue Prüfung zum Fall</a>
    <span class="sp"></span><span class="hint mono">${esc(S.ordner)}</span></div>`;
}

/* ---------- Archiv (nach Neustart) ---------- */
function viewArchiv() {
  const a = S.auftrag;
  if (!U.tab || !["log", "nachweis"].includes(U.tab)) U.tab = S.nachweis ? "nachweis" : "log";
  return `<div class="page">
    <div class="crumb"><a href="#/sitzungen">Sitzungen</a> / ${esc(S.id)}</div>
    <div class="ph"><div><h1>${esc(a.fall_titel || a.fall)}</h1><p>Sitzung <span class="mono">${esc(S.id)}</span> · ${esc(a.modell)} · nur lesen (archiviert)</p></div></div>
    <div class="work"><section class="card main">
      <div class="banner ${S.kette.ok ? "ok" : "bad"}">${S.kette.ok ? "✓ Hash-Kette intakt" : "✕ Hash-Kette gebrochen"}<small>${S.kette.eintraege} Einträge</small></div>
      <div class="sec-t">Auftrag</div><p>${esc(a.auftrag)}</p>
      ${S.entwurf ? entwurfHtml(S.entwurf) : '<div class="note">Diese Sitzung wurde nicht freigegeben. Es gibt keinen Entwurf.</div>'}
      <div class="foot"><a class="btn" href="#/pruefer/${encodeURIComponent(S.id)}">Im Prüfer ansehen</a></div>
    </section><aside class="card side">${sideTabs()}<div class="view" id="view">${sideBody()}</div></aside></div></div>`;
}

/* ---------- Detailspalte ---------- */
function sideTabs() {
  const tabs = S.archiviert ? [["log", "Protokoll"], ...(S.nachweis ? [["nachweis", "Nachweis"]] : [])]
    : [["beleg", "Beleg"], ["log", "Protokoll"], ["antwort", "Antwort"], ...(S.nachweis ? [["nachweis", "Nachweis"]] : [])];
  return `<nav class="tabs">${tabs.map(([k, t]) => `<button type="button" data-tab="${k}" class="${U.tab === k ? "on" : ""}">${t}${k === "log" ? `<span class="n">${S.log.length}</span>` : ""}</button>`).join("")}</nav>`;
}
function sideBody() {
  return U.tab === "beleg" ? sideBeleg() : U.tab === "antwort" ? sideAntwort() : U.tab === "nachweis" ? sideNachweis(S.nachweis) : sideLog();
}
function renderSide() { const v = $("#view"); if (!v) return; document.querySelectorAll(".tabs button").forEach(b => b.classList.toggle("on", b.dataset.tab === U.tab)); v.innerHTML = sideBody(); afterSide(); }
function afterSide() {
  const v = $("#view"); if (!v) return;
  if (U.tab === "beleg") { const m = v.querySelector("mark.cur,mark.bad"); if (m) m.scrollIntoView({block:"center"}); }
  if (U.tab === "log") v.scrollTop = v.scrollHeight;
}
function sideBeleg() {
  if (!U.sel) return `<div class="empty-s">Klick links auf eine Aussage.<br>Hier erscheint die Stelle im Original, markiert und mit Prüfergebnis.</div>`;
  const c = claim(U.sel.id);
  if (!c || !c.ev) return `<div class="empty-s">Die Aussage wird gerade geprüft.</div>`;
  const list = refsWithEv(c);
  if (!list.length) return `<div class="dhead"><div class="t">${esc(c.aussage)}</div></div><div class="empty-s">Diese Aussage hat keine Belege.</div>`;
  const i = Math.min(U.sel.i, list.length - 1), {b, p} = list[i];
  const texte = FALL[S.fall] ? FALL[S.fall].texte : {};
  const text = texte[b.dokument_id];
  const pager = list.length > 1 ? `<span class="pager"><button type="button" data-pg="-1" aria-label="vorherige Stelle">‹</button>Stelle ${i + 1} von ${list.length}<button type="button" data-pg="1" aria-label="nächste Stelle">›</button></span>` : "";
  const head = `<div class="dhead"><div class="t">${esc(c.id)} · ${esc(c.aussage)}</div>${c.herleitung ? `<div class="hint" style="margin-top:6px">Herleitung: ${esc(c.herleitung)}</div>` : ""}
    <div class="checks">${CHECKS.map((n, k) => `<span class="chk ${p && p.ok[k] ? "" : "bad"}">${n}</span>`).join("")}
    ${c.typ === "fakt" && c.ev.status !== "abgewiesen" ? `<span class="chk ${c.ev.abweichungen && c.ev.abweichungen.length ? "warn" : ""}">Aussage passt zum Beleg</span>` : ""}</div>
    ${c.ev.abweichungen && c.ev.abweichungen.length ? `<div class="abw">${c.ev.abweichungen.map(esc).join("<br>")}<div class="hint" style="margin-top:4px">Das Zitat steht wörtlich im Original – prüfe, ob die Aussage wirklich das sagt.</div></div>` : ""}</div>`;
  if (text == null) return head + `<div class="where"><b>${esc(b.dokument)}</b>${pager}</div><div class="cmp"><div><span>Zitat des Agenten</span>„${esc(b.zitat)}“</div><div><span>Prüfskript</span>${esc(p && p.grund)}</div></div>`;
  const ranges = list.map((x, j) => {
    if (x.b.dokument_id !== b.dokument_id) return null;
    if (x.b.stelle) return {...x.b.stelle, j, bad:false};
    if (x.p && x.p.aehnlich) return {von:x.p.aehnlich.von, bis:x.p.aehnlich.bis, j, bad:true};
    return null;
  }).filter(Boolean).sort((a, z) => a.von - z.von);
  let html = "", pos = 0;
  for (const r of ranges) {
    if (r.von < pos) continue;
    const cls = r.bad ? (r.j === i ? "bad" : "") : r.j === i ? "cur" : "";
    html += esc(text.slice(pos, r.von)) + `<mark class="${cls}">${esc(text.slice(r.von, r.bis))}</mark>`;
    pos = r.bis;
  }
  html += esc(text.slice(pos));
  const d = FALL[S.fall].dokumente.find(x => x.id === b.dokument_id) || {};
  return head + `<div class="where"><b>${esc(b.dokument)}</b><span>${fmt(b.datum)} · ${b.stelle ? `Zeichen ${b.stelle.von}–${b.stelle.bis}` : "Stelle nicht gefunden"}</span><span class="hash" title="SHA-256 des Originals">${kurz(d.sha256)}</span>${pager}</div>
    ${b.verwendet_als || list[i].aus !== c.id ? `<div class="use">${b.verwendet_als ? "Verwendet als: " + esc(b.verwendet_als) : "Grundlage"} (aus ${esc(list[i].aus)})</div>` : ""}
    ${p && !p.ok[1] ? `<div class="cmp"><div><span>Zitat des Agenten</span>„${esc(b.zitat)}“</div><div><span>Ähnlichste Stelle im Original${p.aehnlich ? ` (${Math.round(p.aehnlich.aehnlichkeit * 100)} % ähnlich)` : ""}</span>${p.aehnlich ? "„" + esc(norm(p.aehnlich.text)) + "“" : "keine ähnliche Stelle gefunden"}</div></div>` : ""}
    <pre class="orig">${html}</pre>`;
}
function ketteHtml() {
  if (!U.kette) return "";
  const k = U.kette;
  return `<div class="kette ${k.ok ? "ok" : "bad"}">${k.ok ? `✓ Hash-Kette intakt · ${k.eintraege} Einträge · Kopf ${kurz(k.kopf, 16)}` : "✕ Hash-Kette gebrochen: " + k.fehler.map(esc).join("; ")}</div>`;
}
function sideLog() {
  if (!S.log.length) return `<div class="empty-s">Hier steht jeder Schritt: wer was wann getan hat.</div>`;
  const gelesen = new Set(S.log.filter(e => e.chip && e.chip[1] === "gelesen").map(e => e.dokument)).size;
  const verw = S.log.filter(e => e.chip && e.chip[1] === "verweigert").length;
  let html = "", last = null;
  for (const e of S.log) {
    if (e.phase !== last) { if (last) html += "</ul>"; html += `<div class="phase">${PH[e.phase] || esc(e.phase)}</div><ul class="log">`; last = e.phase; }
    const link = e.link && !S.archiviert ? `<button class="link" type="button" data-show="${esc(e.link)}">ansehen</button>` : "";
    const who = String(e.wer).toLowerCase().replace("ü", "ue");
    html += `<li class="${e.chip && e.chip[0] === "bad" && e.wer === "Agent" ? "bad" : ""}" title="Hash ${esc(e.hash)}"><time>${uhr(e.zeit)}</time><span class="who w-${who}">${esc(e.wer)}</span>
      <div class="tx">${esc(e.text)}${e.sub ? `<small>${esc(e.sub)}</small>` : ""}${e.datei ? `<small class="hash">${esc(e.datei)} · ${kurz(e.datei_sha256)}</small>` : ""}</div><span class="end">${e.chip ? `<span class="tag ${e.chip[0]}">${esc(e.chip[1])}</span>` : ""}${link}</span></li>`;
  }
  html += "</ul>";
  return `<div class="logsum"><div><b>${gelesen}</b>Dokumente gelesen</div><div><b>${verw}</b>Zugriff verweigert</div><div><b>${S.log.length}</b>Einträge</div></div>${ketteHtml()}${html}
    <div class="fileline">${esc(S.ordner)}protokoll.jsonl<span class="sp" style="flex:1"></span><button class="link" type="button" data-act="kette">Hash-Kette prüfen</button></div>`;
}
function segRaw() { return `<span class="seg"><button type="button" data-raw="0" class="${U.raw ? "" : "on"}">Übersicht</button><button type="button" data-raw="1" class="${U.raw ? "on" : ""}">JSON</button></span>`; }
function refRows(cid, list, clickable) {
  const rows = list.map((b, i) => `<${clickable ? `button type="button" data-claim="${esc(cid)}" data-i="${i}"` : "div"} class="arow">
    <span class="aq">„${esc(b.zitat)}“</span><span class="am">${esc(b.dokument)} · ${fmt(b.datum)}${b.stelle ? ` · Zeichen ${b.stelle.von}–${b.stelle.bis}` : ""}</span>
    ${b.verwendet_als ? `<span class="au">verwendet als: ${esc(b.verwendet_als)}</span>` : ""}</${clickable ? "button" : "div"}>`);
  if (rows.length > 4) return rows.slice(0, 3).join("") + `<details class="more"><summary>${rows.length - 3} weitere Belege</summary>${rows.slice(3).join("")}</details>`;
  return rows.join("");
}
function aussageBlock(a, status, live, extra) {
  return `<div class="ablock ${extra ? "old" : ""}"><div class="ah"><span class="cid">${esc(a.id)}</span><span class="aty">${a.typ === "fakt" ? "Fakt" : "Schlussfolgerung"}</span>${status ? `<span class="tag ${CHIP[status] || ""}">${LBL[status]}</span>` : ""}</div>
    <p>${esc(a.aussage)}</p>${extra ? `<div class="herl">${esc(extra)}</div>` : ""}
    ${a.herleitung ? `<div class="herl">Herleitung: ${esc(a.herleitung)}</div>` : ""}
    <div class="rlabel">${a.typ === "fakt" ? (a.belege.length > 1 ? a.belege.length + " Belege" : "Beleg") : "Basiert auf " + esc(basisOf(a).join(", ")) + (a.belege.length ? ` · ${a.belege.length} Belege` : "")}</div>
    ${refRows(a.id, a.belege, live)}</div>`;
}
function sideAntwort() {
  const runden = Object.keys(S.antworten).map(Number);
  if (!runden.length) return `<div class="empty-s">Hier erscheint die Antwort des Agenten im festen Format: Aussage, Dokument, Zitat.</div>`;
  const r = runden.includes(U.showRunde) ? U.showRunde : runden[runden.length - 1], a = S.antworten[r];
  const rounds = runden.length > 1 ? `<span class="seg">${runden.map(n => `<button type="button" data-runde="${n}" class="${n === r ? "on" : ""}">Runde ${n}</button>`).join("")}</span>` : "";
  const head = `<div class="ahead"><b>Antwort des Agenten</b>${rounds}${segRaw()}</div><div class="fileline">${esc(S.ordner + a.datei)}</div>`;
  if (U.raw) return head + `<pre class="json">${hl(JSON.stringify(a.aussagen, null, 2))}</pre>`;
  return head + a.aussagen.map(x => {
    const live = S.claims.find(c => c.id === x.id && c.runde === r);
    const ersetzt = S.claims.find(c => c.id === x.id && c.vorher && c.vorher.runde === r);
    const st = live ? live.status : ersetzt ? ersetzt.vorher.status : null;
    return aussageBlock(live || x, st, !!(live && live.ev), ersetzt ? `durch Runde ${ersetzt.runde} ersetzt` : "");
  }).join("");
}
function sideNachweis(n) {
  if (!n) return `<div class="empty-s">Das Nachweisdokument entsteht bei der Freigabe.</div>`;
  const head = `<div class="ahead"><b>Nachweisdokument</b><button class="btn sm" type="button" data-act="kette">Hash-Kette prüfen</button>${segRaw()}</div>${ketteHtml()}`;
  if (U.raw) return head + `<pre class="json">${hl(JSON.stringify(n, null, 2))}</pre>`;
  const live = !S.archiviert;
  return head + `<div class="nsec"><div class="rlabel">Auftrag</div><p>${esc(n.auftrag)}</p><div class="herl">Modell ${esc(n.modell)} · Prompt ${esc(n.prompt_version)} <span class="hash">${kurz(n.prompt_sha256)}</span></div></div>
    <div class="nsec"><div class="rlabel">Gelesene Dokumente</div>${n.gelesene_dokumente.map(d => `<div class="nrow"><span>${esc(d.titel)}</span><span class="am">${fmt(d.datum)} · <span class="hash">${kurz(d.sha256)}</span></span></div>`).join("")}
    ${n.verweigerte_zugriffe.map(d => `<div class="nrow"><span class="muted">${esc(d.dokument)}</span><span class="tag bad">verweigert</span></div>`).join("")}
    <div class="nrow"><span class="am">Nie gesehen: ${esc(n.nie_gesehen.join(", ") || "–")}</span></div></div>
    <div class="nsec" style="border-bottom:0;padding-bottom:0"><div class="rlabel">Aussagen</div></div>
    ${n.aussagen.map(a => aussageBlock(a, LBL_KEY[a.status], live && !!claim(a.id)?.ev, "")).join("")}
    ${n.abgewiesen.map(a => aussageBlock(a, "abgewiesen", false, `Runde ${a.runde}, später ersetzt`)).join("")}
    <div class="nsec"><div class="rlabel">Freigabe</div><p>${esc(n.analystin)}, ${wann(n.freigabe.zeit)}</p><div class="herl">${esc(n.freigabe.begruendung)}</div></div>`;
}
function hl(json) {
  return esc(json).replace(/(&quot;(?:[^&]|&(?!quot;))*?&quot;)(\s*:)?|\b(true|false|null)\b|(-?\d+(?:\.\d+)?)/g, (m, str, colon, b, num) =>
    str ? (colon ? `<span class="jk">${str}</span>${colon}` : `<span class="js">${str}</span>`) : b ? `<span class="jb">${b}</span>` : `<span class="jn">${num}</span>`);
}

/* ---------- Sitzungsaktionen ---------- */
async function zurueck(ids, mitHinweis) {
  let hinweis = "";
  if (mitHinweis) { hinweis = prompt(`Was stimmt an ${ids.join(", ")} nicht? Der Hinweis geht an den Agenten.`) || ""; if (!hinweis.trim()) return; }
  U.loop = ids[0];
  await act("POST", `/api/sitzungen/${encodeURIComponent(S.id)}/zurueck`, {claims:ids, hinweis});
}
async function freigeben() {
  if (await act("POST", `/api/sitzungen/${encodeURIComponent(S.id)}/freigeben`, {begruendung:U.begr})) { U.tab = "nachweis"; U.raw = false; render(); }
}
async function kettePruefen() {
  try { U.kette = await api("GET", `/api/sitzungen/${encodeURIComponent(S.id)}/kette`); renderSide(); } catch (e) { toast(e.message); }
}

/* =================================================================== */
/* Sitzungsübersicht                                                   */
/* =================================================================== */
const STAT_TAG = {"freigegeben":"ok", "läuft":"acc", "offen":"warn", "abgebrochen":""};
function viewSitzungen() {
  const rows = PR.liste.map(s => `<tr class="click" data-go="#/s/${encodeURIComponent(s.id)}">
    <td class="mono small">${wann(s.start)}</td><td><b>${esc(s.fall_titel)}</b><div class="hint mono">${esc(s.id)}</div></td>
    <td class="small" style="max-width:340px">${esc(s.auftrag)}</td><td class="small">${esc(s.modell)}</td>
    <td><span class="tag ${STAT_TAG[s.status]}">${esc(s.status)}</span></td>
    <td class="small">${s.aussagen != null ? `${s.uebernommen} von ${s.aussagen}` : "–"}</td>
    <td>${s.kette_ok ? '<span class="tag ok">✓ intakt</span>' : '<span class="tag bad">✕ gebrochen</span>'}</td></tr>`).join("");
  return `<div class="page"><div class="ph"><div><h1>Sitzungen</h1><p>Jede Prüfung hat einen eigenen Ordner mit Protokoll, Antworten und Nachweis.</p></div></div>
    <div class="card tbl">${PR.liste.length ? `<table class="t"><thead><tr><th>Start</th><th>Fall</th><th>Auftrag</th><th>Modell</th><th>Status</th><th>Übernommen</th><th>Hash-Kette</th></tr></thead><tbody>${rows}</tbody></table>`
      : '<div class="empty"><b>Noch keine Sitzungen</b>Starte eine Prüfung über einen Fall.</div>'}</div></div>`;
}

/* =================================================================== */
/* Prüfer                                                              */
/* =================================================================== */
function viewPruefer() {
  const liste = PR.liste.filter(s => s.eintraege);
  const li = s => `<button type="button" class="${R.id === s.id ? "on" : ""}" data-go="#/pruefer/${encodeURIComponent(s.id)}"><b>${esc(s.fall_titel)}</b>
    <small><span class="mono">${esc(s.id)}</span>${s.kette_ok ? '<span class="tag ok">✓</span>' : '<span class="tag bad">✕</span>'}</small></button>`;
  let rechts;
  if (!PR.daten) rechts = `<div class="card empty"><b>Sitzung wählen</b>Der Prüfer rechnet die Hash-Kette nach, ohne Inhalte zu sehen.</div>`;
  else {
    const d = PR.daten, k = PR.sim ? PR.sim.kette : d.kette;
    const kaputt = new Set(k.fehler.map(f => +((f.match(/Eintrag (\d+)/) || [])[1])));
    const rows = d.eintraege.map(e => `<tr class="click ${PR.nr === e.nr ? "sel" : ""} ${kaputt.has(e.nr) ? "bad" : ""}" data-nr="${e.nr}">
      <td class="mono">${e.nr}</td><td class="mono small">${uhr(e.zeit)}</td><td><span class="who w-${String(e.wer).toLowerCase().replace("ü", "ue")}">${esc(e.wer)}</span></td>
      <td class="small">${e.datei ? `<span class="mono">${esc(e.datei)}</span><div class="hash">${kurz(e.datei_sha256)}</div>` : '<span class="muted">–</span>'}</td>
      <td class="h"><span class="muted">${kurz(e.prev_hash, 10)}</span> → ${kurz(e.hash, 10)}</td></tr>`).join("");
    const sel = d.eintraege.find(e => e.nr === PR.nr);
    const sim = `<div class="sim">${sel ? `<span class="small">Manipulation an Eintrag <b>${sel.nr}</b> simulieren:</span>
      <button class="btn sm danger" data-act="sim" data-v="aendern">Text ändern</button><button class="btn sm danger" data-act="sim" data-v="loeschen">Eintrag löschen</button>
      ${sel.datei ? '<button class="btn sm danger" data-act="sim" data-v="datei">Datei ändern</button>' : ""}` : '<span class="small muted">Zeile wählen, um eine Manipulation zu simulieren.</span>'}
      <span class="sp" style="flex:1"></span>${PR.sim ? '<button class="btn sm" data-act="sim-reset">Original zeigen</button>' : ""}</div>`;
    rechts = `<div class="banner ${k.ok ? "ok" : "bad"}">${k.ok ? "✓" : "✕"}<div>${PR.sim ? "Simulation: " + esc(PR.sim.beschreibung) : k.ok ? "Hash-Kette intakt" : "Hash-Kette gebrochen"}
      <small>${k.ok ? `${k.eintraege} Einträge lückenlos · Kopf ${kurz(k.kopf, 16)}` : k.fehler.map(esc).join(" · ")}</small></div></div>
      <div class="note" style="margin-bottom:14px">Diese Ansicht enthält nur Zeiten, Rollen, Dateiverweise und Hashes – keine Inhalte. ${PR.sim ? "Die Simulation lief auf einer Kopie; das Original ist unverändert." : ""}</div>
      <div class="card tbl"><table class="t chain"><thead><tr><th>Nr.</th><th>Zeit</th><th>Rolle</th><th>Datei</th><th>Vorgänger → Hash</th></tr></thead><tbody>${rows}</tbody></table>${sim}</div>`;
  }
  return `<div class="page"><div class="ph"><div><h1>Prüfer</h1><p>Abschlussprüfung und Revision: Integrität der Nachweiskette nachrechnen.</p></div></div>
    <div class="audit"><div class="card slist">${liste.map(li).join("") || '<div class="empty">Keine Sitzungen</div>'}</div><div>${rechts}</div></div></div>`;
}
async function simulieren(art) {
  try { PR.sim = await api("POST", `/api/pruefer/${encodeURIComponent(PR.daten.id)}/simulieren`, {nr:PR.nr, art}); render(); } catch (e) { toast(e.message); }
}

/* =================================================================== */
/* Bedienung                                                           */
/* =================================================================== */
document.addEventListener("click", e => {
  const t = e.target.closest("button,[data-act],[data-claim],[data-go],[data-nr]");
  if (!t || t.disabled) return;
  const a = t.dataset.act, i = +t.dataset.i;
  if (t.id === "themeBtn") return setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
  if (t.dataset.go) { location.hash = t.dataset.go; return; }
  if (t.dataset.nr) { PR.nr = +t.dataset.nr; return render(); }
  switch (a) {
    case "up-weg": NEU.docs.splice(i, 1); return render();
    case "up-frei": NEU.docs[i].freigegeben = t.dataset.v === "1"; return render();
    case "up-zeig": NEU.docs[i].zeig = !NEU.docs[i].zeig; return render();
    case "fall-anlegen": return fallAnlegen();
    case "fall-loeschen":
      if (confirm(`Fall ${R.id} löschen? Dokumente und Sitzungen bleiben erhalten.`))
        api("DELETE", `/api/faelle/${encodeURIComponent(R.id)}`).then(() => { location.hash = "#/"; toast("Fall gelöscht."); }).catch(err => toast(err.message));
      return;
    case "dok-zeig": DOKSEL[R.id] = t.dataset.id; if (MODUS !== "wiedergabe") AUFTRAG[R.id] = $("#frage").value; return render();
    case "starten": return starten();
    case "zur-pruefung": { U.step = 2; U.tab = "beleg"; const bad = S.claims.find(c => c.status === "abgewiesen") || S.claims.find(c => c.status === "schluss"); if (bad) select(bad.id); return render(); }
    case "zur-freigabe": U.step = 3; return render();
    case "zurueck-pruefung": U.step = 2; return render();
    case "zurueck": return zurueck([t.dataset.id], false);
    case "zurueck-wie-aufz": return zurueck(S.wiedergabe.naechste, false);
    case "zurueck-alle": return zurueck(S.claims.filter(c => c.status === "abgewiesen").map(c => c.id), false);
    case "hinweis": return zurueck([t.dataset.id], true);
    case "dec": return act("POST", `/api/sitzungen/${encodeURIComponent(S.id)}/entscheiden`, {claim:t.dataset.id, wie:t.dataset.v});
    case "demo-begr": U.begr = BEGR_BEISPIEL; return render();
    case "freigeben": return freigeben();
    case "kette": return kettePruefen();
    case "sim": return simulieren(t.dataset.v);
    case "sim-reset": PR.sim = null; return render();
  }
  if (t.dataset.tab) { U.tab = t.dataset.tab; return renderSide(); }
  if (t.dataset.raw) { U.raw = t.dataset.raw === "1"; return renderSide(); }
  if (t.dataset.runde) { U.showRunde = +t.dataset.runde; return renderSide(); }
  if (t.dataset.show) { if (t.dataset.show === "nachweis") U.tab = "nachweis"; else { U.tab = "antwort"; U.showRunde = +t.dataset.show.split(":")[1]; } return renderSide(); }
  if (t.dataset.pg) { const n = refsWithEv(claim(U.sel.id)).length; U.sel.i = (U.sel.i + +t.dataset.pg + n) % n; return renderSide(); }
  if (t.dataset.claim && S && !S.archiviert) { const c = claim(t.dataset.claim); if (!c || !c.ev) return; select(c.id, +(t.dataset.i || 0)); render(); }
});
document.addEventListener("keydown", e => { if ((e.key === "Enter" || e.key === " ") && e.target.matches("article[data-claim]")) { e.preventDefault(); e.target.click(); } });
document.addEventListener("input", e => {
  const t = e.target;
  if (t.id === "begr") { U.begr = t.value; $("#rel").disabled = U.begr.trim().length < 20; }
  if (t.id === "frage") AUFTRAG[R.id] = t.value;
  if (t.id === "nTitel" || t.id === "nAlarm") {
    NEU[t.id === "nTitel" ? "titel" : "alarm"] = t.value;
    const btn = document.querySelector('[data-act="fall-anlegen"]');
    if (btn) btn.disabled = !(NEU.titel.trim().length >= 3 && NEU.docs.some(d => d.id && d.freigegeben) && !NEU.docs.some(d => d.lädt));
  }
  if (t.dataset.up) NEU.docs[+t.dataset.i][t.dataset.up] = t.value;
});
document.addEventListener("change", e => {
  if (e.target.name === "modus") { if (MODUS !== "wiedergabe") AUFTRAG[R.id] = $("#frage").value; MODUS = e.target.value; render(); }
  if (e.target.id === "quelle") { QUELLE[R.id] = e.target.value; render(); }
  if (e.target.id === "nDatei") { hochladen([...e.target.files]); e.target.value = ""; }
});
["dragenter", "dragover"].forEach(ev => document.addEventListener(ev, e => { const d = e.target.closest && e.target.closest("#drop"); if (d) { e.preventDefault(); d.classList.add("over"); } }));
document.addEventListener("dragleave", e => { const d = e.target.closest && e.target.closest("#drop"); if (d) d.classList.remove("over"); });
document.addEventListener("drop", e => { const d = e.target.closest && e.target.closest("#drop"); if (d) { e.preventDefault(); d.classList.remove("over"); hochladen([...e.dataTransfer.files]); } });

window.addEventListener("hashchange", go);
setTheme(document.documentElement.dataset.theme);
(async () => { await ladeStatus(); setInterval(ladeStatus, 15000); go(); })();
