"""Prüfskript: rein mechanisch, keine KI.

Ein Beleg gilt nur, wenn
  1. das Dokument in der Fallakte liegt,
  2. das Zitat wörtlich im Original steht (nur Leerraum, Anführungszeichen-
     und Strichvarianten werden vereinheitlicht),
  3. der Agent das Dokument in dieser Sitzung über den Harness gelesen hat.
Die Position im Original bestimmt der Harness selbst, nicht der Agent.
"""
import difflib
import re
import unicodedata

MIN_ZITAT = 12  # kürzere Zitate ("EUR", "9.400") belegen nichts Eindeutiges

# 1:1-Ersetzungen, damit Positionen erhalten bleiben
_TRANS = str.maketrans({
    "„": '"', "“": '"', "”": '"', "‚": "'", "‘": "'", "’": "'", "«": '"', "»": '"',
    "–": "-", "—": "-", "‑": "-", " ": " ",
})


def norm_mit_map(text: str) -> tuple[str, list[int]]:
    """Normalisiert Leerraum und gibt zu jedem Zeichen die Originalposition."""
    out, idx, space = [], [], True
    for i, ch in enumerate(text.translate(_TRANS)):
        if ch == "­":
            continue
        if ch.isspace():
            if not space:
                out.append(" ")
                idx.append(i)
                space = True
            continue
        out.append(ch)
        idx.append(i)
        space = False
    return "".join(out), idx


def norm(text: str) -> str:
    return norm_mit_map(unicodedata.normalize("NFC", text))[0].strip()


def finde(original: str, zitat: str) -> dict | None:
    n_doc, idx = norm_mit_map(original)
    nq = norm(zitat)
    if not nq:
        return None
    pos = n_doc.find(nq)
    if pos < 0:
        return None
    return {"von": idx[pos], "bis": idx[pos + len(nq) - 1] + 1}


def aehnlichste(original: str, zitat: str) -> dict | None:
    """Für die Analystin: die Stelle im Original, die dem Zitat am nächsten kommt."""
    nq = norm(zitat)
    best, score = None, 0.0
    kandidaten = []
    for m in re.finditer(r"[^\n]+", original):
        kandidaten.append((m.start(), m.end()))
        for s in re.finditer(r"[^.!?]+[.!?]?", m.group()):
            if s.group().strip():
                kandidaten.append((m.start() + s.start(), m.start() + s.end()))
    for von, bis in kandidaten:
        r = difflib.SequenceMatcher(None, nq, norm(original[von:bis])).ratio()
        if r > score:
            best, score = (von, bis), r
    if not best or score < 0.3:
        return None
    von, bis = best
    while von < bis and original[von].isspace():
        von += 1
    return {"von": von, "bis": bis, "text": original[von:bis].strip(), "aehnlichkeit": round(score, 2)}


# ---------- Abgleich: passt die Aussage zu ihren Belegen? ----------
# Ein wörtlich korrektes Zitat beweist nicht, dass die Aussage dasselbe sagt.
# Zwei mechanische Regeln fangen typische Fehlzuordnungen ab; das Urteil bleibt beim Menschen.

_DATUM = re.compile(r"\b(\d{1,2})\.(\d{1,2})\.(?:(\d{4})\b)?")
_ZAHL = re.compile(r"\d{1,3}(?:\.\d{3})+(?:,\d+)?|\d+,\d+|\d{3,}")
_WORT = re.compile(r"[A-Za-zÄÖÜäöüß]{6,}")
_GENERISCH = {"januar", "februar", "maerz", "märz", "april", "august", "september", "oktober", "november", "dezember",
              "privat", "inhaber", "kunden", "dokument", "dokumente", "auszug", "eingereicht", "fiktiv"}


def _daten(text: str) -> set[tuple[int, int]]:
    return {(int(d), int(m)) for d, m, _ in _DATUM.findall(text)}


def _zahlen(text: str) -> set[str]:
    rest = _DATUM.sub(" ", text)
    out = set()
    for z in _ZAHL.findall(rest):
        v = z.replace(".", "")
        if "," in v:
            ganz, dez = v.split(",", 1)
            v = ganz if dez.strip("0") == "" else f"{ganz},{dez.rstrip('0')}"
        if v.isdigit() and len(v) == 4 and 1900 <= int(v) <= 2100:
            continue  # Jahreszahlen
        out.add(v)
    return out


def _worte(text: str) -> set[str]:
    return {w.lower() for w in _WORT.findall(text)} - _GENERISCH


def abgleich(aussage: str, belege: list[dict], archiv, fallakte: list[str]) -> list[str]:
    """Gibt Abweichungen zwischen Aussage und Belegen zurück (leer = passt)."""
    zitate = " ".join(b.get("zitat", "") for b in belege)
    beleg_docs = {b.get("dokument_id") for b in belege}
    out = []
    fehlend = sorted(_zahlen(aussage) - _zahlen(zitate))
    if fehlend:
        out.append("Zahl in der Aussage steht in keinem ihrer Zitate: " + ", ".join(fehlend))
    doc_daten = set()
    for d in beleg_docs:
        doc = archiv.get(d or "")
        if doc and doc.get("datum"):
            j, m, t = doc["datum"].split("-")
            doc_daten.add((int(t), int(m)))
    f_daten = sorted(_daten(aussage) - _daten(zitate) - doc_daten)
    if f_daten:
        out.append("Datum in der Aussage steht in keinem ihrer Zitate: " + ", ".join(f"{d:02d}.{m:02d}." for d, m in f_daten))
    beleg_worte = set().union(*[_worte(archiv.get(d)["titel"]) for d in beleg_docs if archiv.get(d or "")]) if beleg_docs else set()
    a_worte = _worte(aussage)
    titel_belege = ", ".join(sorted(archiv.get(d)["titel"] for d in beleg_docs if archiv.get(d or ""))) or "?"
    for d in fallakte:
        if d in beleg_docs:
            continue
        treffer = sorted((a_worte & _worte(archiv.get(d)["titel"])) - beleg_worte)
        if treffer:
            out.append(f"Aussage nennt „{treffer[0]}“ ({archiv.get(d)['titel']}), die Belege stammen aber aus: {titel_belege}")
    return out


def pruefe_beleg(b: dict, archiv, fallakte: list[str], gelesen: set[str]) -> dict:
    doc = archiv.get(b.get("dokument_id", ""))
    c1 = bool(doc) and doc["id"] in fallakte
    stelle = finde(doc["text"], b.get("zitat", "")) if c1 else None
    lang_genug = len(norm(b.get("zitat", ""))) >= MIN_ZITAT
    c2 = c1 and stelle is not None and lang_genug
    c3 = bool(doc) and doc["id"] in gelesen
    grund = None
    if not doc:
        grund = f"Dokument {b.get('dokument_id')!r} existiert nicht"
    elif not c1:
        grund = "Dokument liegt nicht in der Fallakte"
    elif stelle is None:
        grund = "Zitat steht nicht wörtlich im Original"
    elif not lang_genug:
        grund = f"Zitat zu kurz (mindestens {MIN_ZITAT} Zeichen)"
    elif not c3:
        grund = "Agent hat das Dokument nicht gelesen"
    return {
        "ok": [c1, c2, c3],
        "stelle": stelle,
        "grund": grund,
        "aehnlich": aehnlichste(doc["text"], b.get("zitat", "")) if (c1 and stelle is None) else None,
    }
