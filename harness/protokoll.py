"""Nachweisprotokoll als Hash-Kette (JSON Lines).

Jeder Eintrag enthält den Hash seines Vorgängers. Wird ein Eintrag geändert,
gelöscht oder eingefügt, bricht die Kette an dieser Stelle. Dateien, auf die
ein Eintrag verweist, sind über ihren SHA-256 mit der Kette verbunden.
"""
import hashlib
import json
import threading
from datetime import datetime, timezone
from pathlib import Path

GENESIS = "0" * 64


def jetzt() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def eintrag_hash(e: dict) -> str:
    body = {k: v for k, v in e.items() if k != "hash"}
    raw = json.dumps(body, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()


def datei_hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Protokoll:
    def __init__(self, path: Path):
        self.path = path
        self.entries: list[dict] = []
        self._lock = threading.Lock()

    def add(self, phase: str, wer: str, text: str, **extra) -> dict:
        with self._lock:
            prev = self.entries[-1]["hash"] if self.entries else GENESIS
            e = {"nr": len(self.entries) + 1, "zeit": jetzt(), "phase": phase, "wer": wer, "text": text}
            e.update({k: v for k, v in extra.items() if v is not None})
            e["prev_hash"] = prev
            e["hash"] = eintrag_hash(e)
            self.entries.append(e)
            with self.path.open("a", encoding="utf-8") as f:
                f.write(json.dumps(e, ensure_ascii=False) + "\n")
            return e

    @property
    def kopf(self) -> str:
        return self.entries[-1]["hash"] if self.entries else GENESIS


def pruefe_kette(path: Path) -> dict:
    """Rechnet die Kette aus der Datei nach. Braucht keine Inhalte, nur Hashes."""
    fehler, prev, n = [], GENESIS, 0
    lines = path.read_text(encoding="utf-8").splitlines() if path.exists() else []
    for i, line in enumerate(lines, 1):
        n = i
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            fehler.append(f"Eintrag {i}: kein gültiges JSON")
            continue
        if e.get("nr") != i:
            fehler.append(f"Eintrag {i}: Nummer {e.get('nr')} passt nicht (Lücke oder Einschub)")
        if e.get("prev_hash") != prev:
            fehler.append(f"Eintrag {i}: Verweis auf Vorgänger stimmt nicht")
        if eintrag_hash(e) != e.get("hash"):
            fehler.append(f"Eintrag {i}: Inhalt wurde nach dem Schreiben verändert")
        if e.get("datei") and e.get("datei_sha256"):
            f = path.parent / e["datei"]
            if not f.exists():
                fehler.append(f"Eintrag {i}: Datei {e['datei']} fehlt")
            elif datei_hash(f) != e["datei_sha256"]:
                fehler.append(f"Eintrag {i}: Datei {e['datei']} wurde verändert")
        prev = e.get("hash", "")
    return {"ok": not fehler and n > 0, "eintraege": n, "kopf": prev, "fehler": fehler}
