"""Testet die Ollama-Anbindung gegen einen nachgebauten Ollama-Server.

Der Fake spricht die native Ollama-API (/api/tags, /api/chat), prüft das
Nachrichtenformat und antwortet mit dem Ablauf des Skript-Agenten.
Aufruf:  .venv\\Scripts\\python.exe -m tests.test_ollama
"""
import json
import os
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

PORT = 11499
os.environ["OLLAMA_URL"] = f"http://127.0.0.1:{PORT}"
os.environ["OLLAMA_MODEL"] = "mistral-nemo"
_tmp = tempfile.mkdtemp(prefix="harness-test-")
os.environ["HARNESS_DATEN"] = _tmp + "/daten"
os.environ["HARNESS_SITZUNGEN"] = _tmp + "/sitzungen"
os.environ["HARNESS_AGENT"] = "ollama"

from fastapi.testclient import TestClient  # noqa: E402

from harness import agent as agent_mod  # noqa: E402
from harness.app import ARCHIV, app  # noqa: E402

_sleep = time.sleep
agent_mod.time = type("T", (), {"sleep": staticmethod(lambda s: None)})  # Skript-Agent ohne Pause
skript = agent_mod.SkriptAgent(ARCHIV)
fehler = []


class Fake(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def _send(self, obj):
        raw = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        self._send({"models": [{"name": "mistral-nemo:latest"}]})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if body["options"]["num_ctx"] < 8192:
            fehler.append("num_ctx zu klein")
        msgs = body["messages"]
        # Templates der Mistral-Modelle zeigen Regeln und Werkzeuge nur, wenn die letzte Nachricht vom Nutzer ist
        if [m["role"] for m in msgs] != ["system", "user"] or "Analyse-Agent" not in msgs[0]["content"]:
            fehler.append("Verlauf nicht als System + eine Nutzernachricht")
        if not body.get("format") or "werkzeug" not in body["format"].get("properties", {}):
            fehler.append("Schema für strukturierte Ausgabe fehlt")
        text = msgs[-1]["content"]
        # Verlauf für den Skript-Agenten nachbauen: Runden = Harness-Nachrichten, Schritte = Aufrufe seit der letzten
        letzte = text.rsplit("--- Neue Nachricht des Harness ---", 1)[-1]
        runden = 1 + text.count("--- Neue Nachricht des Harness ---")
        pseudo = [{"role": "user"}] * runden + [{"role": "assistant"}] * letzte.count("[Dein Werkzeugaufruf]")
        antwort = skript.chat(pseudo)
        c = antwort["tool_calls"][0]["function"]
        schritt = {"werkzeug": c["name"], **json.loads(c["arguments"])}
        self._send({"model": body["model"], "message": {"role": "assistant", "content": json.dumps(schritt, ensure_ascii=False)}, "done": True})


def main():
    srv = HTTPServer(("127.0.0.1", PORT), Fake)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    c = TestClient(app)
    cfg = c.get("/api/status").json()
    assert cfg["standard"] == "ollama", cfg["modi"]
    s = c.post("/api/sitzungen", json={"fall": "F-2026-0815", "frage": "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten."}).json()
    assert "Ollama" in s["modell"], s["modell"]
    for _ in range(100):
        s = c.get(f"/api/sitzungen/{s['id']}").json()
        if not s["busy"]:
            break
        time.sleep(0.2)
    assert not s["fehler"], s["fehler"]
    st = {x["id"]: x["status"] for x in s["claims"]}
    assert st == {"A1": "fakt", "A2": "fakt", "A3": "schluss", "A4": "abgewiesen"}, st
    c.post(f"/api/sitzungen/{s['id']}/zurueck", json={"claim": "A4"}).raise_for_status()
    for _ in range(100):
        s = c.get(f"/api/sitzungen/{s['id']}").json()
        if not s["busy"]:
            break
        time.sleep(0.2)
    assert not s["fehler"], s["fehler"]
    assert next(x for x in s["claims"] if x["id"] == "A4")["status"] == "fakt"
    assert not fehler, fehler
    srv.shutdown()

    # Wiedergabe der Aufzeichnung: gleiches Ergebnis, ohne Modell
    os.environ["HARNESS_WIEDERGABE_PAUSE"] = "0"
    original = s
    aufz = c.get("/api/faelle/F-2026-0815").json()["aufzeichnungen"]
    assert aufz and aufz[0]["sitzung"] == original["id"] and aufz[0]["runden"] == 2, aufz
    w = c.post("/api/sitzungen", json={"fall": "F-2026-0815", "frage": aufz[0]["auftrag"], "modus": "wiedergabe", "quelle": original["id"]}).json()
    assert w["wiedergabe"]["quelle"] == original["id"]
    for _ in range(100):
        w = c.get(f"/api/sitzungen/{w['id']}").json()
        if not w["busy"]:
            break
        time.sleep(0.1)
    assert not w["fehler"], w["fehler"]
    assert w["wiedergabe"]["naechste"] == ["A4"], w["wiedergabe"]
    r = c.post(f"/api/sitzungen/{w['id']}/zurueck", json={"claims": ["A3"]})
    assert r.status_code == 409, r.text
    c.post(f"/api/sitzungen/{w['id']}/zurueck", json={"claims": ["A4"]}).raise_for_status()
    for _ in range(100):
        w = c.get(f"/api/sitzungen/{w['id']}").json()
        if not w["busy"]:
            break
        time.sleep(0.1)
    vergleich = lambda x: [(k["id"], k["status"], [b.get("stelle") for b in k["belege"]]) for k in x["claims"]]
    assert vergleich(w) == vergleich(original), (vergleich(w), vergleich(original))
    assert w["zugriff"] == original["zugriff"]
    assert c.get("/api/faelle/F-2026-0815").json()["aufzeichnungen"][0]["sitzung"] == original["id"], "Wiedergaben sind keine Quellen"

    # Ollama aus: klare Fehlermeldung statt Absturz
    os.environ["OLLAMA_URL"] = "http://127.0.0.1:1"
    r = c.post("/api/sitzungen", json={"fall": "F-2026-0815", "frage": "Prüfe, ob die Bareinzahlungen auf Geldwäsche hindeuten."})
    assert r.status_code == 400 and "nicht erreichbar" in r.json()["detail"], r.text
    print("OK · Ollama-Anbindung")


if __name__ == "__main__":
    main()
