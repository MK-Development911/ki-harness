# Abschluss und Versiegelung (Tresor)

Nur im Rust-Client.

**Vorführmodell (Standard, ohne Einrichtung):** Nach der Freigabe erscheint „Prüfung abschließen und
versiegeln“, danach der Schritt **Abschluss** mit nachgerechneter Prüfliste und vier vorführbaren Angriffen.
Der Tresor ist der schreibgeschützte Ordner `tresor/` auf diesem Rechner, **kein WORM**. Der Prüferschlüssel
`tresor/demo-pruefer.key` liegt daneben, damit die App selbst nachprüfen kann. Das ist nur für Vorführungen gedacht.

Der Rest dieser Datei beschreibt den möglichen Echtbetrieb.

1. **Verankern:** Der Harness legt während der Prüfung laufend das signierte Kettenende ab.
   Kurz aufeinander folgende Einträge werden zusammengefasst, ein späterer Kopf schließt alle früheren ein.
2. **Abschließen:** Letzter Eintrag der Kette ist ein Manifest über alle Dateien, auch `agent_rohausgaben.jsonl`.
3. **Versiegeln:** Paket auf dem PC verschlüsseln (age, X25519), mit Geräteschlüssel signieren (Ed25519),
   optional Zeitstempel nach RFC 3161 (nur der Hash des verschlüsselten Pakets), dann ablegen.

Im Speicher stehen zufällige Namen statt Sitzungs- oder Fallnummern.

## Einrichten (`.env`)

```
HARNESS_TRESOR=s3                      # aus | ordner (Simulation, kein WORM) | s3
HARNESS_TRESOR_EMPFAENGER=age1...      # öffentlicher Schlüssel der Revision
HARNESS_S3_URL=https://s3.intern       # http nur für 127.0.0.1
HARNESS_S3_BUCKET=harness-sitzungen
HARNESS_S3_REGION=us-east-1
HARNESS_TRESOR_CA=C:\pfad\ca.pem       # interne CA
HARNESS_TRESOR_CLIENT_CERT=C:\pfad\pc.pem   # mTLS
HARNESS_TRESOR_CLIENT_KEY=C:\pfad\pc.key
HARNESS_TSA_URL=https://tsa.intern     # leer = kein Zeitstempel
```

S3-Zugang besser als Umgebungsvariable statt in `.env`: `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`,
`AWS_SESSION_TOKEN` (kurzlebig). Den privaten Schlüssel erzeugt die Revision auf **ihrem** Rechner:

```powershell
harness-tresor.exe schluessel revision.key
```

## Bucket (Aufgabe der IT)

Objektlock und Versionierung an, Standardfrist setzen (Test: GOVERNANCE, kurz. Betrieb: COMPLIANCE,
Dauer mit Compliance und Datenschutz klären). Verschlüsselung und Mengenlimit an, Zugriffslog auf ein
getrenntes System, zweite Kopie mit anderen Zugängen. Der PC bekommt nur dieses Recht:

```json
{"Version": "2012-10-17", "Statement": [
  {"Effect": "Allow", "Action": ["s3:PutObject"], "Resource": "arn:aws:s3:::harness-sitzungen/*"},
  {"Effect": "Deny", "Action": ["s3:GetObject*", "s3:DeleteObject*", "s3:PutObjectRetention", "s3:PutObjectLegalHold",
    "s3:BypassGovernanceRetention", "s3:PutBucket*", "s3:ListBucket*"],
   "Resource": ["arn:aws:s3:::harness-sitzungen", "arn:aws:s3:::harness-sitzungen/*"]}]}
```

Der Client darf die Sperre nicht lesen. Er verlangt eine Versions-ID; ob die Sperre wirklich gilt, prüft die IT.

## Prüfen (Revision)

Paket, Siegel, Zeitstempel und alle Anker aus dem Speicher laden, jeweils **die älteste Version** bzw.
die Versions-ID aus `siegel.json`. Die Geräte-ID muss vorab auf eigenem Weg bekannt sein.

```powershell
harness-tresor.exe pruefen paket.age siegel.json anker-ordner GERAETE-ID revision.key ziel-ordner
openssl ts -verify -data paket.age -in paket.tsr -CAfile tsa-ca.pem
```

## Grenzen

- Der Geräteschlüssel liegt als Datei in `daten/geraet.key`, nicht im TPM. Wer den PC übernimmt, kann damit signieren.
- Der private Schlüssel der Revision ist eine Datei, kein HSM.
- Ein Empfängerschlüssel gilt für alle Sitzungen. Eine **einzelne** Sitzung lässt sich daher nicht durch
  Schlüsselvernichtung löschen. Dafür braucht es eine Schlüsselverwaltung mit Schlüssel je Sitzung.
- Fällt der Speicher aus, läuft die Prüfung weiter. Bis zur nächsten Verankerung ist das Fenster für Fälschungen größer.
- Daten, die schon vor dem Verankern falsch sind, bleiben falsch.
- Die lokale Sitzung bleibt im Klartext auf dem PC liegen.
- `ordner` ist nur eine Vorführung: Dateien mit Schreibschutz, jeder lokale Nutzer kann ihn entfernen.
