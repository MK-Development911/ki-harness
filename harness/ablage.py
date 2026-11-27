"""Lesender Zugriff auf abgelegte Sitzungen: Übersicht, Archivansicht, Prüferansicht."""
import json
import shutil
import tempfile
from pathlib import Path

from .protokoll import pruefe_kette


def _json(ordner: Path, endung: str):
    treffer = sorted(ordner.glob(f"*_{endung}.json"))
    return json.loads(treffer[-1].read_text(encoding="utf-8")) if treffer else None


def _eintraege(ordner: Path) -> list[dict]:
    p = ordner / "protokoll.jsonl"
    if not p.exists():
        return []
    out = []
    for line in p.read_text(encoding="utf-8").splitlines():
        try:
            out.append(json.loads(line))
        except json.JSONDecodeError:
            out.append({"nr": None, "text": "(unlesbarer Eintrag)"})
    return out


def uebersicht(root: Path, live: dict) -> list[dict]:
    rows = []
    for ordner in sorted((p for p in root.iterdir() if p.is_dir()), key=lambda p: p.name, reverse=True):
        auftrag = _json(ordner, "auftrag")
        if not auftrag:
            continue
        nachweis = _json(ordner, "nachweisdokument")
        log = _eintraege(ordner)
        s = live.get(ordner.name)
        if nachweis:
            status = "freigegeben"
        elif s and s.busy:
            status = "läuft"
        elif s:
            status = "offen"
        else:
            status = "abgebrochen"
        rows.append({
            "id": ordner.name, "fall": auftrag.get("fall"), "fall_titel": auftrag.get("fall_titel", auftrag.get("fall")),
            "auftrag": auftrag.get("auftrag"), "analystin": auftrag.get("analystin"), "modell": auftrag.get("modell"),
            "agent": auftrag.get("agent"), "start": log[0]["zeit"] if log else None, "ende": log[-1]["zeit"] if log else None,
            "status": status, "live": bool(s), "eintraege": len(log),
            "aussagen": len(nachweis["aussagen"]) if nachweis else None,
            "uebernommen": len(nachweis["freigabe"]["uebernommen"]) if nachweis else None,
            "kette_ok": pruefe_kette(ordner / "protokoll.jsonl")["ok"],
        })
    return rows


def archivansicht(ordner: Path) -> dict:
    auftrag = _json(ordner, "auftrag")
    if not auftrag:
        raise FileNotFoundError
    return {"id": ordner.name, "archiviert": True, "ordner": f"sitzungen/{ordner.name}/", "auftrag": auftrag,
            "log": _eintraege(ordner), "nachweis": _json(ordner, "nachweisdokument"),
            "entwurf": _json(ordner, "entwurf_verdachtsmeldung"), "kette": pruefe_kette(ordner / "protokoll.jsonl")}


AUFZEICHENBAR = {"ollama", "mistral"}


def aufzeichnung(ordner: Path, archiv=None) -> dict | None:
    """Liest einen echten KI-Lauf als Aufzeichnung: Rohausgaben je Runde und welche
    Aussagen die Analystin in welcher Runde zurückgegeben hat.

    Mit archiv: nur gültig, wenn alle Dokumente der Fallakte noch denselben Hash haben
    wie beim Original-Lauf. Sonst wäre das Ergebnis der Wiedergabe nicht dasselbe."""
    auftrag = _json(ordner, "auftrag")
    roh = ordner / "agent_rohausgaben.jsonl"
    if not auftrag or auftrag.get("agent") not in AUFZEICHENBAR or not roh.exists():
        return None
    if archiv is not None:
        akte = _json(ordner, "fallakte") or {}
        fall = archiv.faelle.get(auftrag.get("fall"))
        if not fall or sorted(d["id"] for d in akte.get("freigegeben", [])) != sorted(fall["fallakte"]):
            return None  # Fall gibt es nicht mehr oder seine Fallakte ist eine andere
        for d in akte.get("freigegeben", []):
            aktuell = archiv.get(d["id"])
            if not aktuell or aktuell["sha256"] != d.get("sha256"):
                return None
    runden: dict[int, list] = {}
    for line in roh.read_text(encoding="utf-8").splitlines():
        m = json.loads(line)
        runden.setdefault(int(m.pop("runde")), []).append(m)
    antworten = sorted(ordner.glob("*_antwort_runde*.json"))
    if not antworten:
        return None
    zurueck, n = {}, 1
    for e in _eintraege(ordner):
        t = e.get("text", "")
        if t.startswith("gibt ") and t.endswith(" an den Agenten zurück"):
            n += 1
            zurueck[n] = [x.strip() for x in t[5:-len(" an den Agenten zurück")].split(",")]
    # nur Runden, die tatsächlich eine Antwort geliefert haben
    fertig = {int(p.stem.rsplit("runde", 1)[1]) for p in antworten}
    runden = {r: s for r, s in runden.items() if r in fertig}
    zurueck = {r: ids for r, ids in zurueck.items() if r in runden}
    return {"sitzung": ordner.name, "fall": auftrag["fall"], "auftrag": auftrag["auftrag"], "modell": auftrag.get("modell"),
            "datum": _eintraege(ordner)[0]["zeit"], "runden": runden, "zurueck": zurueck,
            "schritte": sum(len(s) for s in runden.values())}


def aufzeichnungen(root: Path, fall_id: str, archiv=None) -> list[dict]:
    out = []
    for ordner in sorted((p for p in root.iterdir() if p.is_dir()), key=lambda p: p.name, reverse=True):
        try:
            a = aufzeichnung(ordner, archiv)
        except (json.JSONDecodeError, KeyError, ValueError, IndexError):
            continue
        if a and a["fall"] == fall_id:
            out.append({k: a[k] for k in ("sitzung", "auftrag", "modell", "datum", "schritte")} | {"runden": len(a["runden"])})
    return out


def prueferansicht(ordner: Path) -> dict:
    """Nur Hashes, Zeiten, Rollen und Dateiverweise. Keine Inhalte."""
    felder = ("nr", "zeit", "phase", "wer", "datei", "datei_sha256", "prev_hash", "hash")
    eintraege = [{k: e.get(k) for k in felder} for e in _eintraege(ordner)]
    return {"id": ordner.name, "eintraege": eintraege, "kette": pruefe_kette(ordner / "protokoll.jsonl")}


def simulieren(ordner: Path, nr: int, art: str) -> dict:
    """Manipuliert eine KOPIE der Sitzung und rechnet die Kette nach. Das Original bleibt unberührt."""
    with tempfile.TemporaryDirectory() as tmp:
        kopie = Path(tmp) / ordner.name
        shutil.copytree(ordner, kopie)
        p = kopie / "protokoll.jsonl"
        lines = p.read_text(encoding="utf-8").splitlines()
        if not 1 <= nr <= len(lines):
            raise ValueError("Eintrag gibt es nicht.")
        e = json.loads(lines[nr - 1])
        if art == "aendern":
            e["text"] = e.get("text", "") + " (nachträglich geändert)"
            lines[nr - 1] = json.dumps(e, ensure_ascii=False)
            beschreibung = f"Text von Eintrag {nr} geändert, Hash nicht angepasst"
        elif art == "loeschen":
            del lines[nr - 1]
            beschreibung = f"Eintrag {nr} gelöscht"
        elif art == "datei":
            if not e.get("datei"):
                raise ValueError("Dieser Eintrag verweist auf keine Datei.")
            f = kopie / e["datei"]
            f.write_text(f.read_text(encoding="utf-8").replace("fakt", "fakt ", 1) + " ", encoding="utf-8")
            beschreibung = f"Datei {e['datei']} nachträglich verändert"
        else:
            raise ValueError("Unbekannte Manipulation.")
        p.write_text("\n".join(lines) + "\n", encoding="utf-8")
        return {"beschreibung": beschreibung, "kette": pruefe_kette(p)}
