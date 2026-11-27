"""Dokumentenarchiv: die einzige Quelle für Originale.

Texte werden beim Laden einmal normalisiert (Zeilenenden, Unicode NFC) und
gehasht. Alle Positionsangaben im Harness beziehen sich auf genau diesen Text.
Hochgeladene Dateien (TXT, PDF, DOCX) werden einmal in Text umgewandelt; die
Originaldatei bleibt daneben liegen und ist über ihren eigenen Hash verbunden.
"""
import hashlib
import io
import json
import re
import threading
import unicodedata
from datetime import date, datetime
from pathlib import Path

FORMATE = {".txt", ".md", ".csv", ".pdf", ".docx"}


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _aufraeumen(text: str) -> str:
    text = unicodedata.normalize("NFC", text.replace("\r\n", "\n").replace("\r", "\n"))
    text = "\n".join(l.rstrip() for l in text.split("\n"))
    return re.sub(r"\n{3,}", "\n\n", text).strip("\n")


def extrahiere(dateiname: str, data: bytes) -> tuple[str, str]:
    ext = Path(dateiname).suffix.lower()
    if ext not in FORMATE:
        raise ValueError(f"Format {ext or '?'} wird nicht unterstützt (TXT, MD, CSV, PDF, DOCX).")
    if ext == ".pdf":
        from pypdf import PdfReader
        reader = PdfReader(io.BytesIO(data))
        text = "\n\n".join((p.extract_text() or "") for p in reader.pages)
    elif ext == ".docx":
        import docx
        from docx.table import Table
        from docx.text.paragraph import Paragraph
        d = docx.Document(io.BytesIO(data))
        teile = []
        for el in d.element.body.iterchildren():
            if el.tag.endswith("}p"):
                teile.append(Paragraph(el, d).text)
            elif el.tag.endswith("}tbl"):
                for row in Table(el, d).rows:
                    teile.append(" | ".join(c.text.strip() for c in row.cells))
        text = "\n".join(teile)
    else:
        try:
            text = data.decode("utf-8-sig")
        except UnicodeDecodeError:
            text = data.decode("cp1252")
    return _aufraeumen(text), ext.lstrip(".")


class Archiv:
    def __init__(self, seed: Path, daten: Path):
        self.daten = daten
        (daten / "dokumente").mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()
        manifest = json.loads((seed / "archiv.json").read_text(encoding="utf-8"))
        self.docs: dict[str, dict] = {}
        for d in manifest["dokumente"]:
            self._add(d, (seed / d["datei"]).read_text(encoding="utf-8"))
        for meta in sorted((daten / "dokumente").glob("*/meta.json")):
            m = json.loads(meta.read_text(encoding="utf-8"))
            self._add(m, (meta.parent / "text.txt").read_text(encoding="utf-8"))
        self.faelle: dict[str, dict] = {}
        for fid, f in manifest["faelle"].items():
            gruende = {d: self.docs[d].get("grund") for d in f.get("dokumente", f["katalog"]) if self.docs[d].get("grund")}
            self.faelle[fid] = {**f, "id": fid, "eingebaut": True, "dokumente": f.get("dokumente", f["katalog"]), "gruende": gruende}
        p = daten / "faelle.json"
        if p.exists():
            for f in json.loads(p.read_text(encoding="utf-8")):
                self.faelle[f["id"]] = f

    def _add(self, d: dict, text: str):
        text = _aufraeumen(text)
        self.docs[d["id"]] = {**d, "text": text, "sha256": sha256_text(text)}

    def get(self, doc_id: str) -> dict | None:
        return self.docs.get(doc_id)

    def meta(self, doc_id: str) -> dict:
        d = self.docs[doc_id]
        return {k: d[k] for k in ("id", "titel", "datei", "datum", "herkunft", "format", "sha256", "original_sha256") if k in d}

    # ---------- Upload ----------
    def hochladen(self, dateiname: str, data: bytes) -> dict:
        text, fmt = extrahiere(dateiname, data)
        if len(text.strip()) < 20:
            raise ValueError("Kein Text gefunden. Gescannte PDFs (nur Bild) werden nicht unterstützt.")
        orig_hash = hashlib.sha256(data).hexdigest()
        doc_id = "DOK-U-" + orig_hash[:8].upper()
        with self._lock:
            if doc_id not in self.docs:
                ordner = self.daten / "dokumente" / doc_id
                ordner.mkdir(parents=True, exist_ok=True)
                (ordner / ("original" + Path(dateiname).suffix.lower())).write_bytes(data)
                (ordner / "text.txt").write_text(text, encoding="utf-8")
                meta = {"id": doc_id, "titel": Path(dateiname).stem.replace("_", " "), "datei": Path(dateiname).name,
                        "datum": date.today().isoformat(), "herkunft": f"Upload ({fmt.upper()})", "format": fmt,
                        "original_sha256": orig_hash}
                (ordner / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
                self._add(meta, text)
        d = self.docs[doc_id]
        return {**self.meta(doc_id), "zeichen": len(d["text"]), "vorschau": d["text"][:600]}

    # ---------- Fälle ----------
    def fall_anlegen(self, titel: str, alarm: str, analystin: str, dokumente: list[dict]) -> dict:
        if len(titel.strip()) < 3:
            raise ValueError("Titel fehlt.")
        if not dokumente:
            raise ValueError("Mindestens ein Dokument hochladen.")
        if not any(d.get("freigegeben") for d in dokumente):
            raise ValueError("Mindestens ein Dokument muss in der Fallakte liegen.")
        with self._lock:
            for d in dokumente:
                doc = self.docs.get(d["id"])
                if not doc or not d["id"].startswith("DOK-U-"):
                    raise ValueError(f"Dokument {d['id']} unbekannt.")
                neu = (d.get("titel") or "").strip()
                if neu and neu != doc["titel"]:
                    doc["titel"] = neu
                    p = self.daten / "dokumente" / d["id"] / "meta.json"
                    m = json.loads(p.read_text(encoding="utf-8"))
                    m["titel"] = neu
                    p.write_text(json.dumps(m, ensure_ascii=False, indent=2), encoding="utf-8")
            # Uhrzeit in der ID: nie doppelt, auch nicht nach dem Löschen eines Falls
            fid = "F-" + datetime.now().strftime("%Y-%m%d-%H%M%S")
            while fid in self.faelle:
                fid += "x"
            ids = [d["id"] for d in dokumente]
            fall = {"id": fid, "titel": titel.strip(), "alarm": alarm.strip() or "Kein Alarmtext angegeben.",
                    "analystin": analystin, "eingebaut": False, "erstellt": datetime.now().isoformat(timespec="seconds"),
                    "fallakte": [d["id"] for d in dokumente if d.get("freigegeben")], "katalog": ids, "dokumente": ids,
                    "gruende": {d["id"]: (d.get("grund") or "nicht für diesen Fall freigegeben") for d in dokumente if not d.get("freigegeben")}}
            self.faelle[fid] = fall
            self._faelle_speichern()
        return fall

    def fall_loeschen(self, fid: str):
        with self._lock:
            f = self.faelle.get(fid)
            if not f or f.get("eingebaut"):
                raise ValueError("Eingebaute Fälle können nicht gelöscht werden.")
            del self.faelle[fid]
            self._faelle_speichern()

    def _faelle_speichern(self):
        eigene = [f for f in self.faelle.values() if not f.get("eingebaut")]
        (self.daten / "faelle.json").write_text(json.dumps(eigene, ensure_ascii=False, indent=2), encoding="utf-8")

    def grund(self, fall: dict, doc_id: str) -> str | None:
        return fall.get("gruende", {}).get(doc_id)
