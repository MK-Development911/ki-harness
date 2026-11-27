"""Ende-zu-Ende-Test des Harness mit dem Skript-Agenten (ohne KI, ohne Netz).

Aufruf:  .venv\\Scripts\\python.exe -m tests.test_ablauf
"""
import json
import os
import tempfile
import time

_tmp = tempfile.mkdtemp(prefix="harness-test-")
os.environ["HARNESS_DATEN"] = _tmp + "/daten"
os.environ["HARNESS_SITZUNGEN"] = _tmp + "/sitzungen"
os.environ["HARNESS_AGENT"] = "skript"

from fastapi.testclient import TestClient  # noqa: E402

from harness import pruefung  # noqa: E402
from harness.app import app  # noqa: E402

c = TestClient(app)


def warte(sid):
    for _ in range(100):
        s = c.get(f"/api/sitzungen/{sid}").json()
        if not s["busy"]:
            return s
        time.sleep(0.3)
    raise AssertionError("Agent hängt")


def main():
    # Prüfskript-Einheiten
    assert pruefung.finde("a  b\n c", "a b c") == {"von": 0, "bis": 7}
    assert pruefung.finde("Text „x“ hier", 'Text "x" hier') is not None
    assert pruefung.finde("abc", "abd") is None

    # Abgleich Aussage <-> Beleg
    from harness.app import ARCHIV
    akte = ["DOK-KA-2026-10", "DOK-KYC-2024-03", "DOK-BRIEF-2026-10"]
    kyc = [{"dokument_id": "DOK-KYC-2024-03", "zitat": "Erwarteter Jahresumsatz: ca. 60.000 EUR"}]
    assert pruefung.abgleich("Bei Eröffnung wurden rund 60.000 € Jahresumsatz angegeben.", kyc, ARCHIV, akte) == []
    assert "Zahl" in pruefung.abgleich("Bei Eröffnung wurden 70.000 € Jahresumsatz angegeben.", kyc, ARCHIV, akte)[0]
    falsch = pruefung.abgleich("Laut Kontoauszug lag der Jahresumsatz bei 60.000 €.", kyc, ARCHIV, akte)
    assert falsch and "kontoauszug" in falsch[0], falsch
    brief = [{"dokument_id": "DOK-BRIEF-2026-10", "zitat": "Für Rückfragen stehe ich gern zur Verfügung."}]
    assert pruefung.abgleich("Der Kunde schrieb am 27.10.2026 einen Brief.", brief, ARCHIV, akte) == [], "Dokumentdatum zählt"
    assert pruefung.abgleich("Der Kunde schrieb am 28.10.2026 einen Brief.", brief, ARCHIV, akte)

    s = c.post("/api/sitzungen", json={"fall": "F-2026-0815", "frage": "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten."}).json()
    sid = s["id"]
    s = warte(sid)
    assert not s["fehler"], s["fehler"]
    assert s["zugriff"] == {"DOK-KA-2026-10": "gelesen", "DOK-KYC-2024-03": "gelesen",
                            "DOK-GIRO-PRIV": "verweigert", "DOK-BRIEF-2026-10": "gelesen"}, s["zugriff"]
    st = {x["id"]: x["status"] for x in s["claims"]}
    assert st == {"A1": "fakt", "A2": "fakt", "A3": "schluss", "A4": "abgewiesen"}, st
    a4 = next(x for x in s["claims"] if x["id"] == "A4")
    assert a4["ev"]["per"][0]["aehnlich"], "ähnlichste Stelle fehlt"

    # Freigabe vor Abschluss muss scheitern
    r = c.post(f"/api/sitzungen/{sid}/freigeben", json={"begruendung": "x" * 30})
    assert r.status_code == 409, r.text

    c.post(f"/api/sitzungen/{sid}/zurueck", json={"claim": "A4"}).raise_for_status()
    s = warte(sid)
    st = {x["id"]: x["status"] for x in s["claims"]}
    assert st["A4"] == "fakt", st
    assert s["runde"] == 2

    c.post(f"/api/sitzungen/{sid}/entscheiden", json={"claim": "A3", "wie": "bestaetigt"}).raise_for_status()
    s = c.post(f"/api/sitzungen/{sid}/freigeben",
               json={"begruendung": "A1 und A2 am Original geprüft, A3 trägt."}).json()
    assert s["ergebnis"]["used"] == ["A1", "A2", "A3", "A4"], s["ergebnis"]
    assert s["nachweis"]["verweigerte_zugriffe"][0]["dokument_id"] == "DOK-GIRO-PRIV"

    k = c.get(f"/api/sitzungen/{sid}/kette").json()
    assert k["ok"], k

    # Manipulation erkennen
    from harness.app import SITZUNGEN
    p = SITZUNGEN[sid].prot.path
    lines = p.read_text(encoding="utf-8").splitlines()
    e = json.loads(lines[3]); e["text"] = "manipuliert"; lines[3] = json.dumps(e, ensure_ascii=False)
    p.write_text("\n".join(lines) + "\n", encoding="utf-8")
    k = c.get(f"/api/sitzungen/{sid}/kette").json()
    assert not k["ok"] and "Eintrag 4" in k["fehler"][0], k
    # Übersicht, Prüferansicht, Simulation (Original bleibt unberührt)
    liste = c.get("/api/sitzungen").json()
    assert liste[0]["id"] == sid and liste[0]["status"] == "freigegeben" and not liste[0]["kette_ok"], liste[0]
    pr = c.get(f"/api/pruefer/{sid}").json()
    assert "text" not in pr["eintraege"][0], "Prüfer darf keine Inhalte sehen"
    sim = c.post(f"/api/pruefer/{sid}/simulieren", json={"nr": 2, "art": "loeschen"}).json()
    assert not sim["kette"]["ok"]

    # Eigener Fall mit Upload
    up = c.post("/api/dokumente", files={"datei": ("notiz.txt", "Gesprächsnotiz: Kunde zahlt 9.900 EUR bar ein.".encode(), "text/plain")}).json()
    up2 = c.post("/api/dokumente", files={"datei": ("privat.txt", "Privates Konto, nicht relevant für den Fall.".encode(), "text/plain")}).json()
    fall = c.post("/api/faelle", json={"titel": "Testfall", "alarm": "Test", "dokumente": [
        {"id": up["id"], "freigegeben": True}, {"id": up2["id"], "freigegeben": False, "grund": "privat"}]}).json()
    assert [d["fall"] for d in fall["dokumente"]] == [True, False], fall
    from pathlib import Path
    bsp = Path(__file__).resolve().parent.parent / "beispielfaelle" / "1_Scheinrechnungen_Handelshaus"
    if bsp.exists():
        for name, erwartet in [("kontoauszug_2026-09.pdf", "Golden Harbour Trading HK"), ("ausgangsrechnungen_2026-09.docx", "HM-2026-042 | 02.09.2026")]:
            u = c.post("/api/dokumente", files={"datei": (name, (bsp / name).read_bytes())}).json()
            assert erwartet in u["vorschau"], (name, u)
    r = c.post("/api/dokumente", files={"datei": ("bild.png", b"x", "image/png")})
    assert r.status_code == 400
    c.delete(f"/api/faelle/{fall['id']}").raise_for_status()
    print(f"OK · {len(s['log'])} Protokolleinträge · Sitzung {sid}")


if __name__ == "__main__":
    main()
