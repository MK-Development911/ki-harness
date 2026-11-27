"""HTTP-Schnittstelle des Harness. Läuft nur auf 127.0.0.1."""
import os
from pathlib import Path

from fastapi import FastAPI, File, HTTPException, UploadFile
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel

from . import ablage
from .agent import MistralAgent, OllamaAgent, SkriptAgent, WiedergabeAgent
from .archiv import Archiv
from .sitzung import Fehler, Sitzung

ROOT = Path(__file__).resolve().parent.parent


def lade_env(path: Path):
    if not path.exists():
        return
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            os.environ.setdefault(k.strip(), v.strip().strip('"').strip("'"))


def env(k, d=""):
    return os.environ.get(k, d).strip()


lade_env(ROOT / ".env")
DATEN = Path(env("HARNESS_DATEN") or ROOT / "daten")
SITZUNGEN_DIR = Path(env("HARNESS_SITZUNGEN") or ROOT / "sitzungen")
SITZUNGEN_DIR.mkdir(parents=True, exist_ok=True)
ARCHIV = Archiv(ROOT / "archiv", DATEN)
ANALYSTIN = env("HARNESS_ANALYSTIN", "M. Berger")
MAX_UPLOAD = 15 * 1024 * 1024

OLLAMA_URL = lambda: env("OLLAMA_URL", "http://127.0.0.1:11434")
OLLAMA_MODEL = lambda: env("OLLAMA_MODEL", "mistral")


def neuer_agent(modus: str | None = None, quelle: str | None = None, fall_id: str | None = None):
    modus = (modus or env("HARNESS_AGENT", "ollama")).lower()
    if modus == "wiedergabe":
        a = ablage.aufzeichnung(ordner(quelle or ""), ARCHIV)
        if not a or a["fall"] != fall_id:
            raise HTTPException(400, "Keine gültige Aufzeichnung für diesen Fall (oder die Dokumente haben sich seitdem geändert).")
        return WiedergabeAgent(a, float(env("HARNESS_WIEDERGABE_PAUSE", "1.0")))
    if modus == "skript":
        return SkriptAgent(ARCHIV)
    if modus == "mistral-cloud":
        key = env("MISTRAL_API_KEY")
        if not key:
            raise HTTPException(400, "MISTRAL_API_KEY fehlt in .env.")
        return MistralAgent(key, env("MISTRAL_MODEL", "mistral-large-latest"), env("MISTRAL_BASE_URL", "https://api.mistral.ai/v1"))
    st = OllamaAgent.status(OLLAMA_URL(), OLLAMA_MODEL())
    if not st["erreichbar"]:
        raise HTTPException(400, f"Ollama ist unter {OLLAMA_URL()} nicht erreichbar. Ollama starten oder „Demo ohne KI“ wählen.")
    if not st["modell_da"]:
        raise HTTPException(400, f"Modell {OLLAMA_MODEL()} fehlt. Einmalig laden: ollama pull {OLLAMA_MODEL()}")
    return OllamaAgent(OLLAMA_MODEL(), OLLAMA_URL(), int(env("OLLAMA_NUM_CTX", "16384")))


app = FastAPI(title="KI-Harness Prototyp")


@app.middleware("http")
async def kein_veralteter_cache(request, call_next):
    # Oberfläche immer frisch laden (sonst zeigt der Browser nach Änderungen alte Skripte)
    resp = await call_next(request)
    resp.headers["Cache-Control"] = "no-cache"
    return resp
SITZUNGEN: dict[str, Sitzung] = {}


def hole(sid: str) -> Sitzung:
    s = SITZUNGEN.get(sid)
    if not s:
        raise HTTPException(404, "Sitzung ist nicht mehr aktiv (Server neu gestartet). Sie ist im Archiv lesbar.")
    return s


def ordner(sid: str) -> Path:
    p = (SITZUNGEN_DIR / sid).resolve()
    if p.parent != SITZUNGEN_DIR.resolve() or not p.is_dir():
        raise HTTPException(404, "Sitzung unbekannt.")
    return p


def tue(fn):
    try:
        return fn()
    except (Fehler, ValueError) as e:
        raise HTTPException(409, str(e))


def fall_oder_404(fid: str) -> dict:
    f = ARCHIV.faelle.get(fid)
    if not f:
        raise HTTPException(404, "Fall unbekannt.")
    return f


def fall_kurz(f: dict) -> dict:
    sitzungen = [s for s in SITZUNGEN.values() if s.fall_id == f["id"]]
    return {
        "id": f["id"], "titel": f["titel"], "alarm": f["alarm"], "analystin": f.get("analystin", ANALYSTIN),
        "eingebaut": f.get("eingebaut", False), "erstellt": f.get("erstellt"),
        "dokumente": [{**ARCHIV.meta(d), "fall": d in f["fallakte"], "grund": ARCHIV.grund(f, d)} for d in f["dokumente"]],
        "aktive_sitzungen": [s.id for s in sitzungen if not s.ergebnis],
    }


# ---------- Status ----------
@app.get("/api/status")
def status():
    ollama = OllamaAgent.status(OLLAMA_URL(), OLLAMA_MODEL())
    ollama_ok = ollama["erreichbar"] and ollama["modell_da"]
    cloud = bool(env("MISTRAL_API_KEY"))
    if not ollama["erreichbar"]:
        hinweis = "Ollama läuft nicht"
    elif not ollama["modell_da"]:
        hinweis = f"Modell fehlt: ollama pull {OLLAMA_MODEL()}"
    else:
        hinweis = f"{OLLAMA_MODEL()} · auf diesem Rechner"
    wunsch = env("HARNESS_AGENT", "ollama")
    modi = [{"id": "ollama", "titel": "Mistral lokal", "hinweis": hinweis, "ok": ollama_ok, "lokal": True},
            {"id": "skript", "titel": "Demo ohne KI", "hinweis": "fester Ablauf, nur Fall F-2026-0815", "ok": True, "lokal": True}]
    modi.append({"id": "wiedergabe", "titel": "Wiedergabe", "hinweis": "echter Mistral-Lauf, abgespielt im Schnelldurchlauf", "ok": True, "lokal": True})
    if cloud:
        modi.append({"id": "mistral-cloud", "titel": "Mistral Cloud", "hinweis": "Daten verlassen den Rechner", "ok": True, "lokal": False})
    standard = wunsch if wunsch == "skript" or (wunsch == "mistral-cloud" and cloud) else ("ollama" if ollama_ok else "skript")
    return {"analystin": ANALYSTIN, "modi": modi, "standard": standard,
            "ollama": {**ollama, "url": OLLAMA_URL(), "modell": OLLAMA_MODEL()}}


# ---------- Fälle und Dokumente ----------
@app.get("/api/faelle")
def faelle():
    return [fall_kurz(f) for f in sorted(ARCHIV.faelle.values(), key=lambda f: (f.get("eingebaut", False), f.get("erstellt") or ""), reverse=True)]


@app.get("/api/faelle/{fid}")
def fall(fid: str):
    f = fall_oder_404(fid)
    return {**fall_kurz(f), "texte": {d: ARCHIV.get(d)["text"] for d in f["fallakte"]},
            "aufzeichnungen": ablage.aufzeichnungen(SITZUNGEN_DIR, fid, ARCHIV)}


class DokEintrag(BaseModel):
    id: str
    titel: str = ""
    freigegeben: bool = True
    grund: str = ""


class NeuerFall(BaseModel):
    titel: str
    alarm: str = ""
    dokumente: list[DokEintrag]


@app.post("/api/dokumente")
async def hochladen(datei: UploadFile = File(...)):
    data = await datei.read()
    if len(data) > MAX_UPLOAD:
        raise HTTPException(413, "Datei zu groß (max. 15 MB).")
    try:
        return ARCHIV.hochladen(datei.filename or "datei.txt", data)
    except ValueError as e:
        raise HTTPException(400, str(e))
    except Exception as e:
        raise HTTPException(400, f"Datei konnte nicht gelesen werden: {e}")


@app.post("/api/faelle")
def fall_anlegen(body: NeuerFall):
    f = tue(lambda: ARCHIV.fall_anlegen(body.titel, body.alarm, ANALYSTIN, [d.model_dump() for d in body.dokumente]))
    return fall_kurz(f)


@app.delete("/api/faelle/{fid}")
def fall_loeschen(fid: str):
    tue(lambda: ARCHIV.fall_loeschen(fid))
    return {"ok": True}


# ---------- Sitzungen ----------
class Start(BaseModel):
    fall: str
    frage: str
    modus: str | None = None
    quelle: str | None = None


class Zurueck(BaseModel):
    claim: str | None = None
    claims: list[str] = []
    hinweis: str = ""


class Entscheid(BaseModel):
    claim: str
    wie: str


class Freigabe(BaseModel):
    begruendung: str


@app.post("/api/sitzungen")
def starten(body: Start):
    f = fall_oder_404(body.fall)
    if len(body.frage.strip()) < 10:
        raise HTTPException(400, "Auftrag zu kurz.")
    if (body.modus or env("HARNESS_AGENT", "ollama")) == "skript" and f["id"] != "F-2026-0815":
        raise HTTPException(400, "„Demo ohne KI“ kennt nur den Beispielfall F-2026-0815. Für eigene Fälle Mistral lokal nutzen.")
    s = Sitzung(SITZUNGEN_DIR, ARCHIV, neuer_agent(body.modus, body.quelle, f["id"]), f, body.frage)
    SITZUNGEN[s.id] = s
    s.starten(ANALYSTIN)
    return s.zustand()


@app.get("/api/sitzungen")
def sitzungen():
    return ablage.uebersicht(SITZUNGEN_DIR, SITZUNGEN)


@app.get("/api/sitzungen/{sid}")
def zustand(sid: str):
    if sid in SITZUNGEN:
        return SITZUNGEN[sid].zustand()
    try:
        return ablage.archivansicht(ordner(sid))
    except FileNotFoundError:
        raise HTTPException(404, "Sitzung unbekannt.")


@app.post("/api/sitzungen/{sid}/zurueck")
def zurueck(sid: str, body: Zurueck):
    s = hole(sid)
    tue(lambda: s.zurueck(body.claims or ([body.claim] if body.claim else []), body.hinweis))
    return s.zustand()


@app.post("/api/sitzungen/{sid}/entscheiden")
def entscheiden(sid: str, body: Entscheid):
    s = hole(sid)
    tue(lambda: s.entscheiden(body.claim, body.wie))
    return s.zustand()


@app.post("/api/sitzungen/{sid}/freigeben")
def freigeben(sid: str, body: Freigabe):
    s = hole(sid)
    tue(lambda: s.freigeben(body.begruendung, ANALYSTIN))
    return s.zustand()


@app.get("/api/sitzungen/{sid}/kette")
def kette(sid: str):
    return ablage.pruefe_kette(ordner(sid) / "protokoll.jsonl")


# ---------- Prüfer ----------
class Simulation(BaseModel):
    nr: int
    art: str


@app.get("/api/pruefer/{sid}")
def pruefer(sid: str):
    return ablage.prueferansicht(ordner(sid))


@app.post("/api/pruefer/{sid}/simulieren")
def simulieren(sid: str, body: Simulation):
    return tue(lambda: ablage.simulieren(ordner(sid), body.nr, body.art))


app.mount("/", StaticFiles(directory=ROOT / "web", html=True), name="web")
