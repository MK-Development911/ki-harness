# KI-Harness – Prototyp

Prototyp zum Konzept „KI-Harness“: Ein Agent (Mistral) prüft einen fiktiven AML-Fall.
Der Agent kommt **nur über den Harness** an Daten. Jede Aussage muss er mit einem
wörtlichen Zitat belegen. Ein mechanisches Prüfskript (keine KI) kontrolliert jeden
Beleg am Original. Die Analystin entscheidet, erst dann wird ausgeführt.

## Starten

**Windows-App (ohne Browser, ohne Installation):** Unter [Releases](../../releases/latest)
`KI-Harness-Windows.zip` laden, entpacken, `KI-Harness.exe` doppelklicken.
Ohne Ollama gehen die Modi **Wiedergabe** (mitgelieferte Aufzeichnungen) und **Demo-Agent**.
Selbst bauen: `cd rust`, `cargo build --release`, dann `rust\target\release\KI-Harness.exe` in den Projektordner kopieren.
Siehe Abschnitt „Rust-Client“ unten.

**Web-Version (Python):**

```powershell
cd ki-harness
.\start.ps1
```

Dann http://127.0.0.1:8000 öffnen.

### Mistral lokal über Ollama (Standard)

1. Ollama installieren: https://ollama.com/download
2. Modell einmalig laden:
   ```powershell
   ollama pull mistral
   ```
3. `start.ps1` starten. Auf der Startseite ist „Mistral lokal“ dann wählbar.

Keine Daten verlassen den Rechner.

Technik: Der Harness nutzt bei Ollama nicht das native Tool-Calling (bei `mistral-nemo`
unzuverlässig: Aufrufe kamen als Text, Regeln gingen nach dem ersten Schritt verloren),
sondern **strukturierte Ausgabe**: Ollama erzwingt per JSON-Schema in jedem Schritt
`{"werkzeug": …}`. Der bisherige Verlauf wird pro Anfrage als eine Nachricht übergeben.
Alle Rohausgaben stehen in `sitzungen/<id>/agent_rohausgaben.jsonl`.

Laufzeit auf RTX 3070 (8 GB) mit `mistral`: etwa 25–50 Sekunden pro Runde (mit `mistral-nemo`
1–2 Minuten, siehe `messung/ERGEBNIS.md`). Mehrzeilige Zitate zerlegt der Harness in Einzelzeilen, damit eine
einzelne erfundene Zeile auffällt, ohne die richtigen zu verdecken. Modell und Kontextlänge stehen in `.env`
(`OLLAMA_MODEL`, `OLLAMA_NUM_CTX`). Standard ist `mistral` (7B): passt von der Größe in 8 GB Grafikspeicher,
etwa 60 Token/s. `mistral-nemo` (12B) passt nur teilweise auf 8 GB und schafft etwa 11 Token/s;
`mistral-small3.2` ist stärker, braucht aber etwa 16 GB.

### Weitere Modi

- **Demo ohne KI**: fester Ablauf durch dieselbe Harness-Pipeline (inklusive eines
  absichtlich falschen Zitats, das das Prüfskript abweist). Läuft immer.
- **Mistral Cloud** (optional): erscheint nur, wenn `MISTRAL_API_KEY` in `.env` steht.
  Dokumente gehen dann an Mistral – widerspricht dem Konzept, nur für Testdaten.

## Oberfläche

- **Fälle** – Übersicht aller Fälle. „Neuer Fall“: Titel, Alarm, Dokumente per Drag & Drop
  (TXT, PDF, DOCX). Pro Dokument festlegen: *In Fallakte* oder *Gesperrt* (mit Grund).
  Der erkannte Text ist vor dem Anlegen einsehbar.
- **Prüfung** – geführt in fünf Schritten: Auftrag → Agent → Prüfung → Freigabe → Ergebnis.
  Rechts immer das Detail: Beleg im Original, Protokoll, Rohantwort, Nachweis.
- **Sitzungen** – alle bisherigen Prüfungen mit Status und Zustand der Hash-Kette.
  Nach einem Server-Neustart lassen sie sich weiterhin lesen (Archivansicht).
- **Prüfer** – Sicht eines Abschlussprüfers: nur Zeiten, Rollen, Dateiverweise und Hashes.
  Manipulationen (Text ändern, Eintrag löschen, Datei ändern) lassen sich auf einer
  Kopie simulieren; die betroffenen Einträge werden rot.
- Hell/Dunkel oben rechts umschaltbar (Standard: Systemeinstellung).

## Wiedergabe für Präsentationen

Modus **„Wiedergabe“** auf der Fallseite: spielt einen echten Mistral-Lauf aus dem
Sitzungsordner ab (Rohausgaben in `agent_rohausgaben.jsonl`), etwa 1 Sekunde pro
Agentenschritt statt 1–2 Minuten. Nur die Modellausgaben kommen aus der Aufzeichnung;
Dokumentzugriffe, Sperren, Prüfskript und Hash-Kette laufen echt mit. Bei denselben
Entscheidungen entsteht dasselbe Ergebnis.

- Jeder echte Lauf („Mistral lokal“) wird automatisch zur Aufzeichnung.
- Für identische Wiedergabe dieselben Aussagen zurückgeben wie im Original; die
  Oberfläche zeigt sie an („A1, A4 zurückgeben“).
- Eine Aufzeichnung ist nur gültig, solange Fallakte und Dokument-Hashes unverändert sind.
- Banner, Protokoll und Nachweisdokument kennzeichnen die Sitzung als Wiedergabe
  mit Verweis auf den Original-Lauf. Pausenlänge: `HARNESS_WIEDERGABE_PAUSE` in `.env`.

## Beispielfälle für die Präsentation

Im Ordner `beispielfaelle/` liegen drei fiktive Fälle zum Hochladen, jeweils mit
`FALL.md` (Titel, Alarm, Auftrag, welche Datei gesperrt wird):

1. **Scheinrechnungen** – Handelsfirma rechnet „Beratung“ ab, Geld geht nach Hongkong (PDF, DOCX, TXT)
2. **Kreditantrag** – angegebenes Einkommen passt nicht zu den Gehaltseingängen (DOCX, PDF, TXT)
3. **Finanzagent** – Studentenkonto leitet Zahlungen an eine Kryptobörse weiter (PDF, TXT, DOCX)

Neu erzeugen: `.venv\Scripts\python.exe tools\beispielfaelle.py`.
Eigene Fälle brauchen „Mistral lokal“; der Demo-Modus ohne KI kennt nur den eingebauten Fall.

## Ablauf

1. **Auftrag** – Analystin stellt die Frage. Harness legt Sitzungsordner und Fallakte an.
2. **Zugriff** – Agent nutzt die Werkzeuge `liste_dokumente`, `lies_dokument`.
   Dokumente außerhalb der Fallakte werden verweigert und protokolliert.
3. **Antwort** – Agent gibt über `antwort_abgeben` Aussagen ab:
   `fakt` (mit Zitat) oder `schlussfolgerung` (mit `basiert_auf` und `herleitung`).
4. **Prüfskript** – je Beleg: in Fallakte? Zitat wörtlich im Original? Vom Agenten gelesen?
   Die Position im Text bestimmt der Harness selbst. Bei Fehlschlag wird die
   ähnlichste Originalstelle angezeigt.
5. **Analystin** – abgewiesene Aussagen zurück an den Agenten (max. 3 Runden) oder
   ausschließen; Schlussfolgerungen erst nach Ansicht der Grundlagen bestätigen/verwerfen.
6. **Freigabe** – mit Begründung. Harness erzeugt Entwurf + Nachweisdokument.

## Sitzungsordner

`sitzungen/<Sitzung>/` enthält Auftrag, Fallakte, Antworten je Runde, Prüfergebnisse,
Entwurf, Nachweisdokument und `protokoll.jsonl`. Jeder Protokolleintrag enthält den Hash
seines Vorgängers und den SHA-256 der Datei, auf die er verweist. „Hash-Kette prüfen“
rechnet die Kette nach und erkennt geänderte, gelöschte oder eingefügte Einträge.

## Aufbau

| Datei | Aufgabe |
|---|---|
| `harness/archiv.py` | Originale laden, normalisieren, hashen |
| `harness/agent.py` | Systemprompt, Werkzeuge, Mistral-Client, Skript-Agent |
| `harness/sitzung.py` | Harness-Schleife, Werkzeugausführung, Entscheidungen, Freigabe |
| `harness/pruefung.py` | Prüfskript (mechanisch) |
| `harness/protokoll.py` | Hash-Kette schreiben und prüfen |
| `harness/app.py` | HTTP-API (FastAPI, nur 127.0.0.1) |
| `web/` | Oberfläche |
| `archiv/` | fiktive Dokumente + `archiv.json` (Fall, Fallakte) |

## Test

```powershell
.\.venv\Scripts\python.exe -m tests.test_ablauf
.\.venv\Scripts\python.exe -m tests.test_ollama
```

`test_ablauf` spielt den ganzen Fall mit dem Skript-Agenten durch und prüft, dass eine
nachträgliche Änderung im Protokoll erkannt wird. `test_ollama` prüft die Ollama-Anbindung
gegen einen nachgebauten Ollama-Server (Nachrichtenformat, Kontextlänge, Fehlermeldungen).

## Rust-Client

Native Windows-Anwendung (Rust, Oberfläche mit egui), Quellcode in `rust/`.
Gleicher Ablauf, gleiche Seiten (Fälle, Neuer Fall, Prüfung in sechs Schritten, Sitzungen, Prüfer),
hell/dunkel, orangener Akzent.

- **Kein Browser, kein Server, kein offener Port.** Die Oberfläche ruft den Harness-Kern im selben
  Prozess auf. Der Agent läuft in eigenen Threads; das Fenster bleibt bedienbar, während Mistral rechnet.
- **Ein Programm, keine Installation:** `KI-Harness.exe` (ca. 12 MB). Ohne Projektordner daneben nutzt
  sie den eingebauten Beispielfall und legt `daten/` und `sitzungen/` neben sich an. Ollama wird
  weiterhin separat gebraucht.
- **Kompatibel zur Python-Version:** dieselben Ordner (`archiv/`, `daten/`, `sitzungen/`, `.env`),
  dieselben Dateiformate, dieselbe Hash-Kette, derselbe Prompt-Hash. Aufzeichnungen der einen Version
  lassen sich in der anderen abspielen. Geprüft: alle 16 vorhandenen Hash-Ketten liefern dasselbe Ergebnis,
  alle 4 Wiedergaben echter Mistral-Läufe ergeben dieselben Aussagen, Status, Textstellen und
  Protokolltexte; eine im Rust-Client freigegebene Sitzung besteht die Kettenprüfung der Python-Version.
- Zusätzlich: Dateien per Drag & Drop oder Dateidialog, „Ordner öffnen“ im Explorer, Zurück mit Alt+←.
- Nicht übernommen: der Modus „Mistral Cloud“ (das Konzept sieht lokalen Betrieb vor).

```powershell
cd D:\KI-Harness\rust
cargo build --release                      # baut target\release\KI-Harness.exe
cargo test                                 # Ablauf, Prüfskript, Abgleich, Upload, Prompt-Hash
.\harness-bench.exe vergleich aus.json     # Ketten + Wiedergaben, zum Abgleich mit Python
```

Vorschau ohne Maus: `$env:HARNESS_VORSCHAU="C:\pfad\bilder"` setzen und die .exe starten; sie klickt
alle Seiten einmal durch, speichert je Seite ein PNG und beendet sich (gut für Präsentationsfolien).

**Laufzeit:** Die Wartezeit liegt fast nur beim Modell, nicht beim Harness. Messung in
`messung/ERGEBNIS.md`: mistral-nemo 10–13 Token/s (passt nicht ganz in 8 GB), mistral 7B rund
60 Token/s (Runde 1 etwa 2,2- bis 2,7-mal schneller). Neu messen: `.\rust\messen.ps1`.

Aufbau: `src/archiv.rs`, `pruefung.rs`, `protokoll.rs`, `agent.rs`, `sitzung.rs`, `ablage.rs` entsprechen
den gleichnamigen Python-Modulen; `dienst.rs` ersetzt `app.py`; `gui/` ist die Oberfläche.

**Abschluss und Versiegelung:** siehe `TRESOR.md` (Verankerung, Verschlüsselung, Signatur, S3 mit Objektlock, Zeitstempel).

## Grenzen des Prototyps

- Sitzungen liegen im Speicher; nach Neustart des Servers sind laufende Sitzungen weg
  (die Dateien bleiben).
- Kein Login, keine Rollen, kein qualifizierter Zeitstempel, kein WORM-Speicher.
- Ein wörtlich korrektes Zitat beweist nicht, dass die Aussage dasselbe sagt. Echtes
  Beispiel (Aufzeichnung Kreditantrag): Mistral behauptet, auf dem Gehaltskonto gingen
  4.850 € ein, und belegt das mit korrekten Zeilen aus den *Gehaltsabrechnungen*.
  Der mechanische **Abgleich** fängt solche Fälle teilweise ab (Status „Weicht vom Beleg ab“):
  - jede Zahl und jedes Datum der Aussage muss in ihren Zitaten stehen (oder das Datum des Dokuments sein),
  - nennt die Aussage ein anderes Dokument der Fallakte als das, aus dem die Belege stammen, wird das markiert.
  Die Analystin entscheidet dann: zurück an den Agenten, trotzdem bestätigen (wird protokolliert)
  oder ausschließen. Bedeutungsfehler ohne Zahlen- oder Dokumentbezug erkennt der Abgleich
  nicht – die Verantwortung bleibt beim Menschen.
