"""Agent-Anbindung. Der Agent sieht nur Nachrichten und Werkzeuge.

Er hat keinen Datenzugang: Werkzeugaufrufe führt ausschließlich der Harness aus.
- MistralAgent: Mistral Chat-Completions-API (OpenAI-kompatibles Format,
  Basis-URL austauschbar, z. B. für ein lokal betriebenes Modell).
- SkriptAgent: fester Ablauf ohne KI, für Vorführungen ohne API-Schlüssel.
  Er läuft durch dieselbe Harness-Pipeline (Werkzeuge, Prüfskript, Protokoll).
"""
import hashlib
import json
import time

import httpx

PROMPT_VERSION = "2026-11-21.1"

SYSTEM_PROMPT = """Du bist ein Analyse-Agent in einem Geldwäsche-Prüfprozess einer Bank. Du arbeitest ausschließlich über die Werkzeuge des Harness. Einen anderen Zugang zu Daten hast du nicht.

Regeln:
1. Nutze liste_dokumente, um zu sehen, welche Dokumente es gibt. Lies mit lies_dokument, bevor du etwas über ein Dokument aussagst. Nicht jedes Dokument ist für diesen Fall freigegeben; ein verweigerter Zugriff ist endgültig.
2. Gib deine Antwort ausschließlich über das Werkzeug antwort_abgeben ab. Jede Aussage bekommt eine ID (A1, A2, ...).
3. typ "fakt": nur was ausdrücklich in einem Dokument steht. Jeder Fakt braucht mindestens einen Beleg mit dokument_id und zitat.
4. Das zitat muss eine exakte, zusammenhängende Kopie aus dem Dokumenttext sein: dieselben Wörter, Zahlen, Satzzeichen und Trennzeichen wie "|". Nichts umformulieren, nichts kürzen, keine Auslassungspunkte. Ein Beleg ist genau EINE Tabellenzeile oder EIN Satz, nie mehrere Zeilen. Für mehrere Stellen gib mehrere Belege an. Zitiere nur, was du im gelieferten Text siehst; erfinde keine Zeilen.
5. typ "schlussfolgerung": alles, was du bewertest, berechnest, zusammenfasst oder ableitest. Gib in basiert_auf die IDs der Fakten an, auf die sie sich stützt, und in herleitung den Rechenweg oder die Begründung. Belege mit verwendet_als sind optional.
6. Was du nicht belegen kannst, lässt du weg. Erfinde nichts.
7. Deutsch, sachlich, knapp. 3 bis 8 Aussagen."""

TOOLS = [
    {"type": "function", "function": {
        "name": "liste_dokumente",
        "description": "Listet die Dokumente des Kunden (nur Metadaten, kein Inhalt).",
        "parameters": {"type": "object", "properties": {}}}},
    {"type": "function", "function": {
        "name": "lies_dokument",
        "description": "Liest ein Dokument über den Harness. Nur Dokumente der Fallakte werden geliefert.",
        "parameters": {"type": "object", "properties": {
            "dokument_id": {"type": "string", "description": "ID aus liste_dokumente, z. B. DOK-KA-2026-10"}},
            "required": ["dokument_id"]}}},
    {"type": "function", "function": {
        "name": "antwort_abgeben",
        "description": "Gibt die belegte Antwort an den Harness ab. Beendet die Bearbeitung.",
        "parameters": {"type": "object", "properties": {
            "aussagen": {"type": "array", "items": {"type": "object", "properties": {
                "id": {"type": "string", "description": "A1, A2, ..."},
                "typ": {"type": "string", "enum": ["fakt", "schlussfolgerung"]},
                "aussage": {"type": "string"},
                "belege": {"type": "array", "items": {"type": "object", "properties": {
                    "dokument_id": {"type": "string"},
                    "zitat": {"type": "string", "description": "exakte Kopie aus dem Dokumenttext"},
                    "verwendet_als": {"type": "string"}},
                    "required": ["dokument_id", "zitat"]}},
                "basiert_auf": {"type": "array", "items": {"type": "string"},
                                "description": "nur bei schlussfolgerung: IDs der zugrunde liegenden Fakten"},
                "herleitung": {"type": "string", "description": "nur bei schlussfolgerung"}},
                "required": ["id", "typ", "aussage", "belege"]}}},
            "required": ["aussagen"]}}},
]


def prompt_hash() -> str:
    raw = json.dumps({"system": SYSTEM_PROMPT, "tools": TOOLS}, sort_keys=True, ensure_ascii=False)
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()


def parse_args(raw) -> dict:
    if isinstance(raw, dict):
        return raw
    try:
        return json.loads(raw or "{}")
    except json.JSONDecodeError:
        return {}


TOOL_NAMEN = {t["function"]["name"] for t in TOOLS}


def tool_calls_aus_text(text: str) -> list[dict]:
    """Rückfallebene: Kleine Modelle schreiben den Werkzeugaufruf manchmal als Text
    ("[TOOL_CALLS][{...}]" oder nur das JSON der Antwort), den Ollama dann nicht erkennt."""
    if not text or "{" not in text:
        return []
    dec = json.JSONDecoder()
    funde = []
    i = text.find("{") if "[" not in text else min(p for p in (text.find("{"), text.find("[")) if p >= 0)
    while 0 <= i < len(text):
        try:
            obj, ende = dec.raw_decode(text, i)
        except json.JSONDecodeError:
            i = next((j for j in range(i + 1, len(text)) if text[j] in "{["), -1)
            continue
        for o in obj if isinstance(obj, list) else [obj]:
            if not isinstance(o, dict):
                continue
            if o.get("name") in TOOL_NAMEN:
                funde.append({"function": {"name": o["name"], "arguments": o.get("arguments") or {}}})
            elif "aussagen" in o:
                funde.append({"function": {"name": "antwort_abgeben", "arguments": o}})
        if funde:
            return funde
        i = next((j for j in range(ende, len(text)) if text[j] in "{["), -1)
    return []


_AUSSAGEN = TOOLS[2]["function"]["parameters"]["properties"]["aussagen"]
SCHRITT_SCHEMA = {
    "type": "object",
    "properties": {
        "werkzeug": {"type": "string", "enum": sorted(TOOL_NAMEN)},
        "dokument_id": {"type": "string"},
        "aussagen": _AUSSAGEN,
    },
    "required": ["werkzeug"],
}
FORMAT_ANLEITUNG = """Werkzeuge (genau eines pro Schritt, Ausgabe ist immer ein JSON-Objekt):
- {"werkzeug": "liste_dokumente"} – listet die Dokumente des Kunden (nur Metadaten).
- {"werkzeug": "lies_dokument", "dokument_id": "<ID>"} – liefert den Text eines Dokuments der Fallakte.
- {"werkzeug": "antwort_abgeben", "aussagen": [ ... ]} – gibt die belegte Antwort ab und beendet die Bearbeitung.
  Jede Aussage: {"id": "A1", "typ": "fakt" oder "schlussfolgerung", "aussage": "...",
  "belege": [{"dokument_id": "...", "zitat": "<exakte Kopie aus dem Text>", "verwendet_als": "..." (optional)}],
  "basiert_auf": ["A1", ...] und "herleitung": "..." (nur bei schlussfolgerung)}"""


def schritt_zu_call(text: str) -> list[dict]:
    """Wandelt eine strukturierte Ausgabe {"werkzeug": ...} in einen Werkzeugaufruf."""
    try:
        o = json.loads(text)
    except (json.JSONDecodeError, TypeError):
        return []
    if not isinstance(o, dict) or o.get("werkzeug") not in TOOL_NAMEN:
        return []
    name = o["werkzeug"]
    args = {"dokument_id": o.get("dokument_id", "")} if name == "lies_dokument" else {"aussagen": o.get("aussagen") or []} if name == "antwort_abgeben" else {}
    return [{"function": {"name": name, "arguments": args}}]


class MistralAgent:
    art = "mistral"

    def __init__(self, api_key: str, model: str, base_url: str):
        self.api_key, self.model, self.base_url = api_key, model, base_url.rstrip("/")
        self.bezeichnung = f"{model} · Mistral API"

    def chat(self, messages: list[dict]) -> dict:
        body = {"model": self.model, "messages": messages, "tools": TOOLS,
                "tool_choice": "any", "temperature": 0.1}
        for versuch in range(4):
            r = httpx.post(f"{self.base_url}/chat/completions", json=body, timeout=180,
                           headers={"Authorization": f"Bearer {self.api_key}"})
            if r.status_code in (429, 500, 502, 503) and versuch < 3:
                time.sleep(2 * (versuch + 1))
                continue
            if r.status_code != 200:
                raise RuntimeError(f"Mistral-API antwortet {r.status_code}: {r.text[:400]}")
            break
        msg = r.json()["choices"][0]["message"]
        out = {"role": "assistant", "content": msg.get("content") or ""}
        calls = msg.get("tool_calls") or []
        if calls:
            out["tool_calls"] = [{"id": c["id"], "type": "function",
                                  "function": {"name": c["function"]["name"],
                                               "arguments": c["function"]["arguments"]
                                               if isinstance(c["function"]["arguments"], str)
                                               else json.dumps(c["function"]["arguments"], ensure_ascii=False)}}
                                 for c in calls]
        return out


class OllamaAgent:
    """Lokales Modell über Ollama (native API /api/chat).

    Die native API statt /v1 wird genutzt, weil nur sie die Kontextlänge (num_ctx)
    setzen lässt; der Standard von Ollama ist zu klein für Dokumente plus Prompt.
    Intern bleibt das Nachrichtenformat OpenAI-artig; hier wird übersetzt.
    """
    art = "ollama"

    def __init__(self, model: str, base_url: str, num_ctx: int = 16384):
        self.model, self.base_url, self.num_ctx = model, base_url.rstrip("/"), num_ctx
        self.bezeichnung = f"{model} · lokal über Ollama"

    @staticmethod
    def status(base_url: str, model: str) -> dict:
        try:
            r = httpx.get(f"{base_url.rstrip('/')}/api/tags", timeout=httpx.Timeout(2, connect=0.5))
            namen = [m["name"] for m in r.json().get("models", [])]
        except Exception:
            return {"erreichbar": False, "modell_da": False, "modelle": []}
        da = any(n == model or n.split(":")[0] == model for n in namen)
        return {"erreichbar": True, "modell_da": da, "modelle": namen}

    def _uebersetzen(self, messages: list[dict]) -> list[dict]:
        """Verlauf als eine Nutzernachricht.

        Die Ollama-Templates der Mistral-Modelle zeigen Systemprompt und Werkzeugliste
        nur, wenn die letzte Nachricht vom Nutzer stammt. Bei echtem Mehrschritt-Verlauf
        (Assistant/Tool am Ende) verliert das Modell Regeln und Werkzeuge. Deshalb wird
        der bisherige Verlauf hier als Text in eine einzige Nutzernachricht gelegt.
        """
        system = next((m["content"] for m in messages if m["role"] == "system"), "")
        teile = []
        for m in messages:
            r = m["role"]
            if r == "user":
                teile.append(m["content"] if not teile else f"--- Neue Nachricht des Harness ---\n{m['content']}")
            elif r == "assistant" and m.get("tool_calls"):
                for c in m["tool_calls"]:
                    teile.append(f"[Dein Werkzeugaufruf] {c['function']['name']}({json.dumps(parse_args(c['function']['arguments']), ensure_ascii=False)})")
            elif r == "assistant" and m.get("content"):
                teile.append(f"[Deine Nachricht] {m['content']}")
            elif r == "tool":
                teile.append(f"[Ergebnis von {m.get('name', '')}]\n{m['content']}")
        gelesen = {parse_args(c["function"]["arguments"]).get("dokument_id")
                   for m in messages if m["role"] == "assistant" for c in m.get("tool_calls") or []
                   if c["function"]["name"] == "lies_dokument"}
        gelistet = any(c["function"]["name"] == "liste_dokumente"
                       for m in messages if m["role"] == "assistant" for c in m.get("tool_calls") or [])
        hinweis = "Rufe genau ein Werkzeug auf. Rufe nichts erneut auf, dessen Ergebnis oben schon steht."
        if gelistet:
            hinweis += " Die Dokumentliste liegt dir bereits vor."
        if gelesen - {None}:
            hinweis += f" Bereits angefragt: {', '.join(sorted(gelesen - {None}))}."
        katalog = set()
        for m in messages:
            if m["role"] == "tool" and m.get("name") == "liste_dokumente":
                try:
                    katalog |= {d["dokument_id"] for d in json.loads(m["content"])}
                except (json.JSONDecodeError, KeyError, TypeError):
                    pass
        offen = sorted(katalog - gelesen)
        if offen:
            hinweis += f" Noch nicht angefragt: {', '.join(offen)}. Lies alle, die für den Auftrag relevant sein können (gesperrte werden verweigert)."
        hinweis += " Erst wenn du alle relevanten Dokumente gelesen hast, gib mit antwort_abgeben ab."
        teile.append("--- Nächster Schritt ---\n" + hinweis)
        return [{"role": "system", "content": system + "\n\n" + FORMAT_ANLEITUNG}, {"role": "user", "content": "\n\n".join(teile)}]

    def chat(self, messages: list[dict]) -> dict:
        msgs = self._uebersetzen(messages)
        zeichen = sum(len(m["content"]) for m in msgs)
        ctx = 8192 if zeichen / 3 + 2500 < 8192 else self.num_ctx  # klein halten: passt dann eher in den Grafikspeicher
        # Strukturierte Ausgabe: Ollama erzwingt per Grammatik gültiges JSON nach SCHRITT_SCHEMA.
        # Zuverlässiger als natives Tool-Calling kleiner Modelle.
        body = {"model": self.model, "messages": msgs, "format": SCHRITT_SCHEMA, "stream": False,
                "options": {"temperature": 0.1, "num_ctx": max(ctx, 8192)}}
        try:
            r = httpx.post(f"{self.base_url}/api/chat", json=body, timeout=600)
        except httpx.ConnectError:
            raise RuntimeError(f"Ollama ist unter {self.base_url} nicht erreichbar. Läuft Ollama?")
        if r.status_code == 404:
            raise RuntimeError(f"Modell {self.model!r} fehlt in Ollama. Einmalig laden: ollama pull {self.model}")
        if r.status_code != 200:
            raise RuntimeError(f"Ollama antwortet {r.status_code}: {r.text[:400]}")
        msg = r.json().get("message", {})
        out = {"role": "assistant", "content": msg.get("content") or ""}
        calls = msg.get("tool_calls") or [] or schritt_zu_call(out["content"]) or tool_calls_aus_text(out["content"])
        if calls:
            out["tool_calls"] = [{"id": f"call{i:05d}", "type": "function",
                                  "function": {"name": c["function"]["name"],
                                               "arguments": json.dumps(parse_args(c["function"].get("arguments")), ensure_ascii=False)}}
                                 for i, c in enumerate(calls, start=sum(1 for x in messages if x["role"] == "tool"))]
        return out


class WiedergabeAgent:
    """Spielt die aufgezeichneten Rohausgaben eines echten Laufs erneut ab.

    Nur die Modellausgaben kommen aus der Aufzeichnung. Werkzeuge, Zugriffssperren,
    Prüfskript und Protokoll laufen bei jeder Wiedergabe echt mit. Bei gleichen
    Entscheidungen der Analystin entsteht daher dasselbe Ergebnis wie im Original,
    nur ohne Rechenzeit des Modells.
    """
    art = "wiedergabe"

    def __init__(self, quelle: dict, pause: float = 1.0):
        self.quelle, self.pause = quelle, pause
        self.model = f"{quelle['modell']} (Aufzeichnung)"
        self.bezeichnung = f"Wiedergabe · {quelle['modell']} · Aufzeichnung {quelle['sitzung']}"
        self.quelle_sitzung = quelle["sitzung"]
        self.runde, self.pos = 1, 0

    def neue_runde(self, runde: int):
        self.runde, self.pos = runde, 0

    def rueckgabe_erwartet(self, runde: int) -> list[str] | None:
        return self.quelle["zurueck"].get(runde)

    def pruefe_rueckgabe(self, runde: int, ids: list[str]):
        erwartet = self.rueckgabe_erwartet(runde)
        if erwartet is None:
            raise ValueError("Die Aufzeichnung enthält keine weitere Korrekturrunde.")
        if set(ids) != set(erwartet):
            raise ValueError(f"In der Aufzeichnung wurde in Runde {runde} {', '.join(erwartet)} zurückgegeben. "
                             "Für eine identische Wiedergabe bitte dieselbe Auswahl treffen.")

    def chat(self, messages: list[dict]) -> dict:
        schritte = self.quelle["runden"].get(self.runde, [])
        if self.pos >= len(schritte):
            raise RuntimeError("Die Aufzeichnung ist an dieser Stelle zu Ende.")
        time.sleep(self.pause)
        m = schritte[self.pos]
        self.pos += 1
        out = {"role": "assistant", "content": m.get("content") or ""}
        if m.get("tool_calls"):
            out["tool_calls"] = m["tool_calls"]
        return out


class SkriptAgent:
    """Vorführmodus ohne KI. Runde 1 enthält absichtlich ein falsches Zitat (A4)."""
    art = "skript"
    model = "skript-agent"
    bezeichnung = "Demo-Modus ohne KI (fester Ablauf)"

    def __init__(self, archiv):
        self.archiv = archiv
        self.n = 0

    def _call(self, name, args):
        self.n += 1
        return {"role": "assistant", "content": "", "tool_calls": [{
            "id": f"skript{self.n:04d}"[:9], "type": "function",
            "function": {"name": name, "arguments": json.dumps(args, ensure_ascii=False)}}]}

    def chat(self, messages: list[dict]) -> dict:
        time.sleep(0.9)
        last_user = max(i for i, m in enumerate(messages) if m["role"] == "user")
        runde = sum(1 for m in messages if m["role"] == "user")
        schritt = sum(1 for m in messages[last_user:] if m["role"] == "assistant")
        if runde == 1:
            plan = [("liste_dokumente", {}),
                    ("lies_dokument", {"dokument_id": "DOK-KA-2026-10"}),
                    ("lies_dokument", {"dokument_id": "DOK-KYC-2024-03"}),
                    ("lies_dokument", {"dokument_id": "DOK-GIRO-PRIV"}),
                    ("lies_dokument", {"dokument_id": "DOK-BRIEF-2026-10"}),
                    ("antwort_abgeben", self._antwort1())]
        else:
            plan = [("lies_dokument", {"dokument_id": "DOK-BRIEF-2026-10"}),
                    ("antwort_abgeben", self._antwort2())]
        name, args = plan[min(schritt, len(plan) - 1)]
        return self._call(name, args)

    def _antwort1(self):
        ka = self.archiv.get("DOK-KA-2026-10")["text"]
        zeilen = [l for l in ka.split("\n") if "Bareinzahlung" in l]
        return {"aussagen": [
            {"id": "A1", "typ": "fakt",
             "aussage": "Zwischen dem 02.10. und 20.10.2026 gingen neun Bareinzahlungen von je 9.000 bis 9.800 € ein.",
             "belege": [{"dokument_id": "DOK-KA-2026-10", "zitat": z} for z in zeilen]},
            {"id": "A2", "typ": "fakt",
             "aussage": "Bei Kontoeröffnung wurde ein Jahresumsatz von rund 60.000 € angegeben.",
             "belege": [{"dokument_id": "DOK-KYC-2024-03", "zitat": "Erwarteter Jahresumsatz: ca. 60.000 EUR"}]},
            {"id": "A3", "typ": "schlussfolgerung",
             "aussage": "Das Muster spricht für eine gezielte Stückelung knapp unter 10.000 €.",
             "basiert_auf": ["A1", "A2"],
             "herleitung": "Neun Einzahlungen ergeben 84.700 € in 19 Tagen, also 141 % des angegebenen Jahresumsatzes. Keine Einzahlung erreicht 10.000 €.",
             "belege": [{"dokument_id": "DOK-KA-2026-10", "zitat": zeilen[1], "verwendet_als": "höchster Betrag, unter 10.000 €"},
                        {"dokument_id": "DOK-KYC-2024-03", "zitat": "Erwarteter Jahresumsatz: ca. 60.000 EUR", "verwendet_als": "Vergleichswert Jahresumsatz"}]},
            {"id": "A4", "typ": "fakt",
             "aussage": "Der Kunde begründet die Einzahlungen mit Auftragsspitzen.",
             "belege": [{"dokument_id": "DOK-BRIEF-2026-10",
                         "zitat": "Die Bareinzahlungen im Oktober sind auf Auftragsspitzen im Herbst zurückzuführen."}]}]}

    def _antwort2(self):
        return {"aussagen": [{"id": "A4", "typ": "fakt",
                              "aussage": "Der Kunde begründet die Einzahlungen mit Barzahlungen von Privatkunden für Renovierungsarbeiten.",
                              "belege": [{"dokument_id": "DOK-BRIEF-2026-10",
                                          "zitat": "Die Bareinzahlungen im Oktober stammen aus Barzahlungen mehrerer Privatkunden für Renovierungsarbeiten."}]}]}
