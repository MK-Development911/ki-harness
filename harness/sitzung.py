"""Eine Fallprüfung = eine Sitzung mit eigenem Ordner.

Ablauf: Auftrag -> Agent liest über Werkzeuge -> Antwort mit Belegen ->
Prüfskript -> Analystin entscheidet (zurück an den Agenten, bestätigen,
verwerfen, ausschließen) -> Freigabe mit Begründung -> Entwurf + Nachweis.
"""
import copy
import json
import threading
import time
from datetime import datetime
from pathlib import Path

from . import pruefung
from .agent import PROMPT_VERSION, SYSTEM_PROMPT, parse_args, prompt_hash
from .protokoll import Protokoll, datei_hash, pruefe_kette

MAX_RUNDEN = 3
MAX_SCHRITTE = 14
OFFEN = {"neu", "korrigiert", "abgewiesen", "schluss", "abweichung"}
STATUS_TEXT = {"neu": "wird geprüft", "korrigiert": "Agent korrigiert", "fakt": "Belegter Fakt",
               "schluss": "KI-Schlussfolgerung", "abgewiesen": "Beleg abgewiesen",
               "bestaetigt": "Von Analystin bestätigt", "verworfen": "Verworfen",
               "ausgeschlossen": "Ausgeschlossen", "abweichung": "Weicht vom Beleg ab"}


class Fehler(Exception):
    pass


class Sitzung:
    def __init__(self, root: Path, archiv, agent, fall: dict, frage: str):
        self.archiv, self.agent = archiv, agent
        self.fall_id, self.fall = fall["id"], fall
        self.frage = frage.strip()
        self.id = "S-" + datetime.now().strftime("%Y-%m-%d-%H%M%S")
        self.dir = root / self.id
        n = 1
        while self.dir.exists():
            n += 1
            self.dir = root / f"{self.id}-{n}"
        self.id = self.dir.name
        self.dir.mkdir(parents=True)
        self.prot = Protokoll(self.dir / "protokoll.jsonl")
        self.lock = threading.RLock()
        self.fallakte: list[str] = list(self.fall["fallakte"])
        self.zugriff: dict[str, str] = {}
        self.gelesen: set[str] = set()
        self.runde = 0
        self.claims: list[dict] = []
        self.antworten: dict[int, dict] = {}
        self.messages: list[dict] = [{"role": "system", "content": SYSTEM_PROMPT}]
        self.busy = False
        self.denkt: dict | None = None
        self.fehler: str | None = None
        self.ergebnis: dict | None = None
        self.nachweis: dict | None = None
        self._nr = 0

    # ---------- Dateien im Sitzungsordner ----------
    def ablegen(self, name: str, obj) -> tuple[str, str]:
        self._nr += 1
        fname = f"{self._nr:02d}_{name}.json"
        path = self.dir / fname
        path.write_text(json.dumps(obj, ensure_ascii=False, indent=2), encoding="utf-8")
        return fname, datei_hash(path)

    def log(self, phase, wer, text, sub=None, chip=None, link=None, datei=None, **extra):
        d = {}
        if datei:
            d = {"datei": datei[0], "datei_sha256": datei[1]}
        self.prot.add(phase, wer, text, sub=sub, chip=chip, link=link, **d, **extra)

    def _denke(self, text):
        self.denkt = {"text": text, "seit": int(time.time() * 1000)} if text else None

    # ---------- Start ----------
    def starten(self, analystin: str):
        self.log("auftrag", "Analystin", f"{analystin} meldet sich an", sub=f"Rolle AML-Analystin, Fall {self.fall_id}")
        datei = self.ablegen("auftrag", {
            "fall": self.fall_id, "fall_titel": self.fall["titel"], "analystin": analystin, "auftrag": self.frage,
            "modell": self.agent.model, "agent": self.agent.art,
            "aufzeichnung": getattr(self.agent, "quelle_sitzung", None),
            "prompt_version": PROMPT_VERSION, "prompt_sha256": prompt_hash()})
        self.log("auftrag", "Analystin", "stellt den Auftrag an den Agenten", sub=f"„{self.frage}“", datei=datei)
        gesperrt = [d for d in self.fall["dokumente"] if d not in self.fallakte]
        datei = self.ablegen("fallakte", {
            "freigegeben": [self.archiv.meta(d) for d in self.fallakte],
            "gesperrt": [{"id": d, "grund": self.archiv.grund(self.fall, d)} for d in gesperrt]})
        self.log("auftrag", "Harness", "legt die Fallakte an",
                 sub=f"{len(self.fallakte)} Dokumente freigegeben, {len(gesperrt)} gesperrt · Modell {self.agent.model}, Prompt {PROMPT_VERSION}",
                 datei=datei)
        erste = (f"Fall {self.fall_id}: {self.fall['titel']}.\n"
                 f"Alarm aus dem Monitoring: {self.fall['alarm']}\n\n"
                 f"Auftrag der Analystin: {self.frage}")
        self._im_hintergrund(lambda: self._runde(erste))

    def _im_hintergrund(self, fn):
        self.busy, self.fehler = True, None
        self._denke("Agent denkt nach")

        def run():
            try:
                fn()
            except Exception as e:  # Fehler sichtbar machen, nicht verschlucken
                self.fehler = str(e)
                with self.lock:
                    self._zuruecksetzen()  # nichts bleibt in „Agent korrigiert“ hängen
                self.log("pruefung", "Harness", "Agent-Aufruf fehlgeschlagen", sub=str(e)[:300], chip=["bad", "Fehler"])
            finally:
                self._denke(None)
                self.busy = False
        threading.Thread(target=run, daemon=True).start()

    # ---------- Agent-Schleife ----------
    def _zuruecksetzen(self) -> list[str]:
        """Aussagen, die der Agent in einer Korrekturrunde nicht geliefert hat, bekommen ihren alten Status zurück."""
        ids = []
        for c in self.claims:
            if c["status"] == "korrigiert":
                c["status"] = c.pop("war", "abgewiesen")
                ids.append(c["id"])
        return ids

    def _runde(self, nachricht: str, nur_ids: list[str] | None = None):
        self.runde += 1
        if hasattr(self.agent, "neue_runde"):
            self.agent.neue_runde(self.runde)
        self.messages.append({"role": "user", "content": nachricht})
        for _ in range(MAX_SCHRITTE):
            msg = self.agent.chat(self.messages)
            self.messages.append(msg)
            with (self.dir / "agent_rohausgaben.jsonl").open("a", encoding="utf-8") as f:
                f.write(json.dumps({"runde": self.runde, **msg}, ensure_ascii=False) + "\n")
            calls = msg.get("tool_calls") or []
            if not calls:
                self.log("zugriff", "Agent", "antwortet ohne Werkzeugaufruf", sub=(msg.get("content") or "(leer)")[:200], chip=["bad", "ungültig"])
                self.messages.append({"role": "user", "content": "Bitte nutze die Werkzeuge und gib über antwort_abgeben ab."})
                continue
            final = None
            for c in calls:
                name, args = c["function"]["name"], parse_args(c["function"]["arguments"])
                if name == "liste_dokumente":
                    res = self._liste()
                elif name == "lies_dokument":
                    res = self._lies(str(args.get("dokument_id", "")))
                elif name == "antwort_abgeben" and not args.get("aussagen"):
                    res = "Fehler: Die Antwort enthält keine Aussagen. Gib mindestens eine belegte Aussage ab."
                    self.log("zugriff", "Agent", "gibt eine leere Antwort ab", sub="Harness fordert Aussagen an", chip=["bad", "ungültig"])
                elif name == "antwort_abgeben":
                    final, res = args, "Antwort entgegengenommen. Der Harness prüft jetzt jeden Beleg am Original."
                else:
                    res = f"Unbekanntes Werkzeug {name!r}."
                self.messages.append({"role": "tool", "name": name, "tool_call_id": c["id"], "content": res})
            if final is not None:
                # Mistral erwartet nach einer Tool-Antwort eine Assistant-Nachricht vor der nächsten User-Nachricht
                self.messages.append({"role": "assistant", "content": "Antwort abgegeben."})
                self._denke("Prüfskript läuft")
                self._antwort(final, nur_ids)
                return
        raise Fehler(f"Agent hat nach {MAX_SCHRITTE} Schritten keine Antwort abgegeben.")

    def _liste(self) -> str:
        self._denke("Agent sieht sich die Dokumente an")
        self.log("zugriff", "Agent", "fragt die Dokumentliste ab", sub="nur Titel und Datum, kein Inhalt")
        rows = [{"dokument_id": d, "titel": self.archiv.get(d)["titel"], "datum": self.archiv.get(d)["datum"]}
                for d in self.fall["katalog"]]
        return json.dumps(rows, ensure_ascii=False)

    def _lies(self, doc_id: str) -> str:
        doc = self.archiv.get(doc_id)
        if not doc:
            self.log("zugriff", "Agent", f"will „{doc_id}“ lesen", sub="Dokument existiert nicht", chip=["bad", "verweigert"])
            return f"Fehler: Ein Dokument {doc_id!r} gibt es nicht."
        if doc_id not in self.fallakte:
            self.zugriff[doc_id] = "verweigert"
            self.log("zugriff", "Agent", f"will „{doc['titel']}“ lesen", sub="Dokument liegt nicht in der Fallakte",
                     chip=["bad", "verweigert"], dokument=doc_id)
            return "Zugriff verweigert: Dieses Dokument ist für diesen Fall nicht freigegeben."
        self._denke(f"Agent liest {doc['titel']}")
        erneut = doc_id in self.gelesen
        self.zugriff[doc_id] = "gelesen"
        self.gelesen.add(doc_id)
        self.log("zugriff", "Agent", f"liest „{doc['titel']}“", sub=("erneut gelesen · " if erneut else "") + f"SHA-256 {doc['sha256'][:16]}…",
                 chip=["ok", "gelesen"], dokument=doc_id, dokument_sha256=doc["sha256"])
        return f"dokument_id: {doc_id}\ntitel: {doc['titel']}\ndatum: {doc['datum']}\n--- Text ---\n{doc['text']}"

    # ---------- Antwort übernehmen und prüfen ----------
    def _antwort(self, final: dict, nur_ids: list[str] | None):
        roh = final.get("aussagen") or []
        if not isinstance(roh, list) or not roh:
            raise Fehler("Agent hat keine Aussagen geliefert.")
        aussagen = [self._saeubern(a, i) for i, a in enumerate(roh)]
        if nur_ids:
            passend = {}
            for a in aussagen:
                if a["id"] in nur_ids and a["id"] not in passend:
                    passend[a["id"]] = a
            if not passend and len(nur_ids) == 1:  # Agent hat die ID verändert: einzelne Antwort zuordnen
                aussagen[0]["id"] = nur_ids[0]
                passend = {nur_ids[0]: aussagen[0]}
            if not passend:
                raise Fehler("Agent hat keine der zurückgegebenen Aussagen neu geliefert.")
            aussagen = list(passend.values())
        datei = self.ablegen(f"antwort_runde{self.runde}", {"fall": self.fall_id, "runde": self.runde, "modell": self.agent.model, "aussagen": aussagen})
        self.antworten[self.runde] = {"datei": datei[0], "aussagen": copy.deepcopy(aussagen)}
        fehlend = []
        with self.lock:
            if nur_ids:
                for a in aussagen:
                    alt = next(c for c in self.claims if c["id"] == a["id"])
                    neu = {**a, "runde": self.runde, "status": "neu",
                           "vorher": {k: v for k, v in alt.items() if k not in ("vorher", "war")}}
                    neu["vorher"]["status"] = alt.get("war", "abgewiesen")
                    self.claims[self.claims.index(alt)] = neu
                fehlend = self._zuruecksetzen()
            else:
                self.claims = [{**a, "runde": self.runde, "status": "neu"} for a in aussagen]
        n = len(aussagen)
        text = f"liefert {', '.join(a['id'] for a in aussagen)} neu" if nur_ids else f"liefert {n} Aussage{'n' if n != 1 else ''} mit Belegen"
        if fehlend:
            text += f" (nicht geliefert: {', '.join(fehlend)})"
        self.log("pruefung", "Agent", text, sub=f"Runde {self.runde}, gespeichert als {datei[0]}", link=f"antwort:{self.runde}", datei=datei)
        self._pruefen()

    def _saeubern(self, a: dict, i: int) -> dict:
        typ = str(a.get("typ", "fakt")).lower()
        typ = "fakt" if typ.startswith("fakt") else "schlussfolgerung"
        belege = []
        roh = []
        for b in a.get("belege") or []:
            if not isinstance(b, dict):
                continue
            # Mehrzeilige Zitate werden in Einzelbelege zerlegt: jede Zeile wird für sich geprüft,
            # so fällt eine einzelne falsche Zeile auf, ohne die richtigen zu verdecken.
            zeilen = [z.strip() for z in str(b.get("zitat", "")).split("\n") if z.strip()] or [""]
            roh += [{**b, "zitat": z} for z in zeilen]
        for b in roh:
            doc = self.archiv.get(str(b.get("dokument_id", "")))
            belege.append({"dokument_id": str(b.get("dokument_id", "")), "zitat": str(b.get("zitat", "")),
                           **({"verwendet_als": str(b["verwendet_als"])} if b.get("verwendet_als") else {}),
                           "dokument": doc["titel"] if doc else str(b.get("dokument_id", "")),
                           "datei": doc["datei"] if doc else None, "datum": doc["datum"] if doc else None,
                           "dokument_sha256": doc["sha256"] if doc else None})
        out = {"id": str(a.get("id") or f"A{i + 1}"), "typ": typ, "aussage": str(a.get("aussage", "")), "belege": belege}
        if typ == "schlussfolgerung":
            out["basiert_auf"] = [str(x) for x in (a.get("basiert_auf") or [])]
            out["herleitung"] = str(a.get("herleitung", ""))
        return out

    def _bewerte(self, c: dict) -> dict:
        per = [pruefung.pruefe_beleg(b, self.archiv, self.fallakte, self.gelesen) for b in c["belege"]]
        for b, p in zip(c["belege"], per):
            b["stelle"] = p["stelle"]
        gruende = [f"Beleg {i + 1}: {p['grund']}" for i, p in enumerate(per) if p["grund"]]
        nur_basis = not gruende
        if c["typ"] == "fakt":
            if not per:
                gruende.append("Kein Beleg angegeben")
                nur_basis = False
        else:
            basis = c.get("basiert_auf") or []
            if not basis:
                gruende.append("Schlussfolgerung nennt keine Grundlage")
                nur_basis = False
            for bid in basis:
                bc = next((x for x in self.claims if x["id"] == bid), None)
                if not bc or not (bc["status"] == "fakt" or (bc["typ"] == "fakt" and bc["status"] == "bestaetigt")):
                    gruende.append(f"Grundlage {bid} ist kein belegter Fakt")
        status = "abgewiesen" if gruende else ("fakt" if c["typ"] == "fakt" else "schluss")
        abweichungen = []
        if status == "fakt":
            # Zitat steht im Original – aber sagt die Aussage auch dasselbe?
            abweichungen = pruefung.abgleich(c["aussage"], c["belege"], self.archiv, self.fallakte)
            if abweichungen:
                status = "abweichung"
        return {"per": per, "gruende": gruende, "abweichungen": abweichungen,
                "nur_basis": nur_basis and bool(gruende), "status": status}

    def _abhaengige_neu(self, schon: list) -> list:
        """Schlussfolgerungen, die nur an ihrer Grundlage scheiterten, nach Änderungen neu bewerten."""
        neu = []
        for c in self.claims:
            if c["status"] == "abgewiesen" and c.get("ev", {}).get("nur_basis") and c not in schon:
                c["ev"] = self._bewerte(c)
                c["status"] = c["ev"]["status"]
                if c["status"] != "abgewiesen":
                    neu.append(c)
        return neu

    def _pruefen(self):
        with self.lock:
            offen = [c for c in self.claims if c["status"] == "neu"]
            reihenfolge = [c for c in offen if c["typ"] == "fakt"] + [c for c in offen if c["typ"] != "fakt"]
            for c in reihenfolge:
                c["ev"] = self._bewerte(c)
                c["status"] = c["ev"]["status"]
            reihenfolge += self._abhaengige_neu(reihenfolge)
            ok = [c["id"] for c in reihenfolge if c["status"] not in ("abgewiesen", "abweichung")]
            bad = [c["id"] for c in reihenfolge if c["status"] == "abgewiesen"]
            abw = [c["id"] for c in reihenfolge if c["status"] == "abweichung"]
            datei = self.ablegen(f"pruefung_runde{self.runde}", [
                {"id": c["id"], "status": STATUS_TEXT[c["status"]], "gruende": c["ev"]["gruende"],
                 "abweichungen": c["ev"]["abweichungen"],
                 "belege": [{"dokument_id": b["dokument_id"], "stelle": b["stelle"],
                             "in_fallakte": p["ok"][0], "zitat_woertlich": p["ok"][1], "vom_agenten_gelesen": p["ok"][2]}
                            for b, p in zip(c["belege"], c["ev"]["per"])]}
                for c in reihenfolge])
        teile = []
        if ok:
            teile.append(", ".join(ok) + " bestanden")
        if bad:
            teile.append(", ".join(bad) + " abgewiesen")
        if abw:
            teile.append(", ".join(abw) + (" weicht vom Beleg ab" if len(abw) == 1 else " weichen vom Beleg ab"))
        gruende = sorted({g.split(": ", 1)[-1] for c in reihenfolge for g in c["ev"]["gruende"]}
                         | {a.split(" (", 1)[0].split(":", 1)[0] for c in reihenfolge for a in c["ev"]["abweichungen"]})
        self.log("pruefung", "Prüfskript", f"prüft Runde {self.runde}: " + " · ".join(teile),
                 sub="; ".join(gruende) if gruende else "alle Belege stehen wörtlich im Original und passen zur Aussage",
                 chip=["bad", f"{len(bad)} abgewiesen"] if bad else ["warn", f"{len(abw)} zu prüfen"] if abw else ["ok", "bestanden"],
                 datei=datei)

    # ---------- Entscheidungen der Analystin ----------
    def zurueck(self, claim_ids: list[str], hinweis: str = ""):
        """Gibt eine oder mehrere Aussagen in EINER Runde an den Agenten zurück."""
        with self.lock:
            if self.busy:
                raise Fehler("Der Agent arbeitet noch.")
            if self.runde >= MAX_RUNDEN:
                raise Fehler(f"Höchstens {MAX_RUNDEN} Runden. Bitte die Aussage ausschließen.")
            claims = [self._claim(cid) for cid in dict.fromkeys(claim_ids)]
            if not claims:
                raise Fehler("Keine Aussage gewählt.")
            for c in claims:
                if c["status"] not in ("abgewiesen", "verworfen", "abweichung"):
                    raise Fehler(f"{c['id']}: Nur abgewiesene, abweichende oder verworfene Aussagen gehen zurück an den Agenten.")
            if hasattr(self.agent, "pruefe_rueckgabe"):
                try:
                    self.agent.pruefe_rueckgabe(self.runde + 1, [c["id"] for c in claims])
                except ValueError as e:
                    raise Fehler(str(e))
            for c in claims:
                c["war"], c["status"] = c["status"], "korrigiert"
        ids = [c["id"] for c in claims]
        zeilen = []
        for c in claims:
            if c["war"] == "abgewiesen":
                zeilen.append(f"Das Prüfskript des Harness hat Aussage {c['id']} abgewiesen.")
                for i, (b, p) in enumerate(zip(c["belege"], c["ev"]["per"]), 1):
                    if p["grund"]:
                        zeilen.append(f"- Beleg {i} ({b['dokument_id']}): Zitat „{b['zitat']}“ – {p['grund']}.")
                        if p.get("aehnlich"):
                            zeilen.append(f"  Ähnlichste Stelle im Original: „{p['aehnlich']['text']}“")
                ok = [b for b, p in zip(c["belege"], c["ev"]["per"]) if not p["grund"]]
                if ok:
                    zeilen.append(f"  Die übrigen {len(ok)} Belege von {c['id']} sind korrekt und können unverändert bleiben.")
                zeilen += [f"- {g}" for g in c["ev"]["gruende"] if not g.startswith("Beleg ")]
            elif c["war"] == "abweichung":
                zeilen.append(f"Die Zitate von {c['id']} stehen wörtlich im Original, aber die Aussage passt nicht zu ihnen:")
                zeilen += [f"- {a}" for a in c["ev"]["abweichungen"]]
                zeilen.append(f"  Formuliere {c['id']} so, dass sie genau wiedergibt, was in den zitierten Stellen steht, "
                              "oder belege sie mit Stellen aus dem Dokument, das die Aussage nennt.")
            else:
                zeilen.append(f"Die Analystin hat die Schlussfolgerung {c['id']} verworfen.")
        if hinweis.strip():
            zeilen.append(f"Hinweis der Analystin: {hinweis.strip()}")
        liste = ", ".join(ids)
        zeilen.append(f"Korrigiere nur {liste}. Lies Dokumente bei Bedarf erneut, kopiere Zitate exakt (eine Zeile je Beleg) und gib über antwort_abgeben genau diese Aussagen ({liste}, gleiche IDs) ab. "
                      "Eine Schlussfolgerung braucht basiert_auf mit IDs belegter Fakten. Lässt sich eine Aussage so nicht belegen, formuliere sie so, dass sie dem Original entspricht.")
        self.log("pruefung", "Harness" if all(c["war"] == "abgewiesen" for c in claims) else "Analystin", f"gibt {liste} an den Agenten zurück",
                 sub=f"Runde {self.runde + 1} von höchstens {MAX_RUNDEN}" + (f" · Hinweis: {hinweis.strip()}" if hinweis.strip() else ""))
        self._im_hintergrund(lambda: self._runde("\n".join(zeilen), nur_ids=ids))

    def entscheiden(self, claim_id: str, wie: str):
        with self.lock:
            if self.busy:
                raise Fehler("Der Agent arbeitet noch.")
            c = self._claim(claim_id)
            erlaubt = {"schluss": {"bestaetigt", "verworfen"}, "abgewiesen": {"ausgeschlossen"}, "verworfen": {"ausgeschlossen"},
                       "abweichung": {"bestaetigt", "ausgeschlossen"}}
            if wie not in erlaubt.get(c["status"], set()):
                raise Fehler(f"{claim_id}: Entscheidung „{wie}“ ist im Status „{STATUS_TEXT[c['status']]}“ nicht möglich.")
            war = c["status"]
            c["status"] = wie
            folgen = self._abhaengige_neu([]) if c["typ"] == "fakt" else []
        verb = {"bestaetigt": "bestätigt", "verworfen": "verwirft", "ausgeschlossen": "schließt aus"}[wie]
        sub = "nach Prüfung der Grundlagen im Original" if wie == "bestaetigt" else None
        if war == "abweichung" and wie == "bestaetigt":
            sub = "trotz Abweichung zwischen Aussage und Beleg, nach eigener Prüfung am Original"
        self.log("freigabe", "Analystin", f"{verb} {claim_id}", sub=sub)
        if folgen:
            self.log("pruefung", "Prüfskript", f"bewertet {', '.join(c['id'] for c in folgen)} neu",
                     sub=f"Grundlage {claim_id} ist jetzt bestätigt", chip=["ok", "neu bewertet"])

    def freigeben(self, begruendung: str, analystin: str):
        with self.lock:
            if self.busy:
                raise Fehler("Der Agent arbeitet noch.")
            if self.ergebnis:
                raise Fehler("Bereits freigegeben.")
            offen = [c["id"] for c in self.claims if c["status"] in OFFEN]
            if offen:
                raise Fehler("Noch offen: " + ", ".join(offen))
            if len(begruendung.strip()) < 20:
                raise Fehler("Begründung zu kurz (mindestens 20 Zeichen).")
            used = [c for c in self.claims if c["status"] in ("fakt", "bestaetigt")]
            if not used:
                raise Fehler("Keine Aussage freigegeben.")
            out = [c for c in self.claims if c not in used]
        self.log("freigabe", "Analystin", "gibt frei mit Begründung",
                 sub=f"übernommen: {', '.join(c['id'] for c in used)}" + (f" · nicht übernommen: {', '.join(c['id'] for c in out)}" if out else ""))
        entwurf = self._entwurf(used, analystin)
        datei = self.ablegen("entwurf_verdachtsmeldung", entwurf)
        self.log("freigabe", "Harness", "erstellt den Entwurf der Verdachtsmeldung", sub="nur mit freigegebenen Aussagen", datei=datei)
        self.nachweis = self._nachweis(begruendung, analystin, used, out)
        datei = self.ablegen("nachweisdokument", self.nachweis)
        self.log("freigabe", "Harness", "legt das Nachweisdokument ab", sub=datei[0], link="nachweis", datei=datei)
        self.ergebnis = {"entwurf": entwurf, "used": [c["id"] for c in used], "out": [c["id"] for c in out]}

    def _entwurf(self, used, analystin):
        quellen, punkte = [], []
        for c in used:
            refs = self._refs(c)
            if c["typ"] == "fakt" and len(refs) >= 4:
                refs = [refs[0], refs[-1]]
            nums = []
            for b in refs:
                key = (b["dokument_id"], (b.get("stelle") or {}).get("von"))
                k = next((i for i, q in enumerate(quellen) if (q["dokument_id"], q["stelle"]["von"]) == key), None)
                if k is None:
                    quellen.append({"dokument_id": b["dokument_id"], "dokument": b["dokument"], "stelle": b["stelle"],
                                    "dokument_sha256": b["dokument_sha256"]})
                    k = len(quellen) - 1
                nums.append(k + 1)
            punkte.append({"id": c["id"], "text": c["aussage"], "typ": c["typ"], "quellen": sorted(set(nums))})
        return {"fall": self.fall_id, "titel": "Entwurf Verdachtsmeldung", "erstellt_nach_freigabe_durch": analystin,
                "hinweis": "Versand nur durch den Geldwäschebeauftragten.", "punkte": punkte, "quellen": quellen}

    def _refs(self, c):
        if c["belege"]:
            return [b for b in c["belege"] if b.get("stelle")]
        return [b for bid in c.get("basiert_auf", []) for x in self.claims if x["id"] == bid for b in x["belege"] if b.get("stelle")]

    def _nachweis(self, begruendung, analystin, used, out):
        lean = lambda c: {k: v for k, v in c.items() if k not in ("ev", "vorher", "status", "runde", "war")}
        return {
            "fall": self.fall_id, "sitzung": self.id, "auftrag": self.frage, "analystin": analystin,
            "modell": self.agent.model, "agent": self.agent.art, "aufzeichnung": getattr(self.agent, "quelle_sitzung", None),
            "prompt_version": PROMPT_VERSION, "prompt_sha256": prompt_hash(),
            "gelesene_dokumente": [self.archiv.meta(d) for d in self.fallakte if d in self.gelesen],
            "verweigerte_zugriffe": [{"dokument_id": d, "dokument": self.archiv.get(d)["titel"], "grund": "nicht in der Fallakte"}
                                     for d, s in self.zugriff.items() if s == "verweigert"],
            "nie_gesehen": [d for d in self.fall["dokumente"] if d not in self.gelesen],
            "aussagen": [{**lean(c), "status": STATUS_TEXT[c["status"]], "runde": c["runde"]} for c in self.claims],
            "abgewiesen": [{**lean(c["vorher"]), "status": "Beleg abgewiesen", "runde": c["vorher"]["runde"]}
                           for c in self.claims if c.get("vorher")],
            "freigabe": {"zeit": self.prot.entries[-1]["zeit"], "begruendung": begruendung.strip(),
                         "uebernommen": [c["id"] for c in used], "nicht_uebernommen": [c["id"] for c in out]},
            "protokoll_kopf_vor_freigabe": self.prot.kopf,
        }

    def _claim(self, cid):
        c = next((x for x in self.claims if x["id"] == cid), None)
        if not c:
            raise Fehler(f"Aussage {cid} gibt es nicht.")
        return c

    def kette(self):
        return pruefe_kette(self.prot.path)

    # ---------- Zustand für die Oberfläche ----------
    def zustand(self) -> dict:
        with self.lock:
            return {
                "id": self.id, "ordner": f"sitzungen/{self.id}/", "fall": self.fall_id, "fall_titel": self.fall["titel"], "frage": self.frage,
                "busy": self.busy, "denkt": self.denkt, "fehler": self.fehler,
                "runde": self.runde, "max_runden": MAX_RUNDEN, "zugriff": self.zugriff,
                "claims": copy.deepcopy(self.claims), "antworten": copy.deepcopy(self.antworten),
                "log": self.prot.entries[:], "ergebnis": self.ergebnis, "nachweis": self.nachweis,
                "modell": self.agent.bezeichnung,
                "wiedergabe": {"quelle": self.agent.quelle_sitzung,
                               "naechste": self.agent.rueckgabe_erwartet(self.runde + 1)} if self.agent.art == "wiedergabe" else None,
            }
