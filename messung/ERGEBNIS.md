# Laufzeitmessung (22.11.2026, RTX 3070 8 GB, Rust-Client, `harness-bench messen`)

Je Konfiguration ein echter Lauf pro Fall: Runde 1, danach einmal alle abgewiesenen oder
abweichenden Aussagen zurück an den Agenten. Rohdaten: `laufzeit.jsonl` (Zeit je Modellaufruf,
Token, Status je Aussage).

| Fall | Modell | Kontext | Runde 1 | Runde 2 | Ausgabe | Zitate wörtlich (Runde 1) |
|---|---|---|---|---|---|---|
| Malerbetrieb | mistral-nemo 12B | bis 16k | 122 s | 133 s | 10,4 Token/s | 11 von 15 |
| Malerbetrieb | mistral-nemo 12B | fest 8k | 112 s | 115 s | 10,5 Token/s | 11 von 14 |
| Malerbetrieb | mistral 7B | bis 16k | **46 s** | **23 s** | **61 Token/s** | 10 von 16 |
| Kreditantrag | mistral-nemo 12B | bis 16k | 56 s | – | 13,3 Token/s | 3 von 3 |
| Kreditantrag | mistral-nemo 12B | fest 8k | 49 s | – | 13,1 Token/s | 2 von 2 |
| Kreditantrag | mistral 7B | bis 16k | **25 s** | **9 s** | **63 Token/s** | 12 von 12 |

## Was die Zeit kostet

- **Fast alles ist Textausgabe des Modells.** Beim Malerbetrieb mit mistral-nemo: 242 s Ausgabe,
  7 s Einlesen des Prompts. Harness, Prüfskript und Hash-Kette: Millisekunden.
- **mistral-nemo (7,1 GB) passt nicht ganz in 8 GB Grafikspeicher.** Ein Teil läuft auf der CPU,
  daher nur 10–13 Token/s. **mistral 7B (4,4 GB): rund 60 Token/s; vermutlich ganz auf der Grafikkarte (nicht gemessen).**
  Das ist etwa 5-mal schnellere Ausgabe, Runde 1 dauert 2,2- bis 2,7-mal kürzer.
- **Kleinerer Kontext (8k statt 16k) bringt nur 5–10 %.** Der Harness hält den Kontext ohnehin klein.
- **Rust vs. Python ändert an diesen Zeiten nichts.** Der Rust-Client spart Startzeit, Speicher und
  den Browser, nicht Modellzeit.

## Qualität (nur 2 Fälle, je 1 Lauf – Tendenz, kein Beweis)

- Wörtliche Zitate in Runde 1: mistral-nemo 14 von 18, mistral 7B 22 von 28. Beide machen
  Fehler, die das Prüfskript abfängt (z. B. Datum 03.10. statt 05.10.).
- mistral 7B liefert mehr Aussagen (6–7 statt 3–6) und hat beim Kreditantrag die Abweichung
  zwischen Aussage und Beleg in Runde 2 korrigiert.
- Beim Malerbetrieb hat keines der Modelle die abgewiesenen Aussagen in Runde 2 behoben.

## Hebel für mehr Tempo

1. **Modell, das ganz in den Grafikspeicher passt** (hier: mistral 7B, `OLLAMA_MODEL=mistral` in `.env`).
2. **Grafikkarte mit ≥ 12 GB** für mistral-nemo, ≥ 16–24 GB für mistral-small (stärker beim Zitieren).
3. Für Präsentationen: Wiedergabe-Modus (≈ 1 s pro Schritt).
