"""Erzeugt fiktive Beispielfälle zum Hochladen (TXT, PDF, DOCX).

Aufruf:  .venv\\Scripts\\python.exe tools\\beispielfaelle.py
Ergebnis: beispielfaelle\\<Nr>_<Name>\\ mit Dokumenten und FALL.md (Titel, Alarm, Auftrag).
Alle Namen, Firmen und Zahlen sind erfunden.
"""
from pathlib import Path

import docx
from fpdf import FPDF

ZIEL = Path(__file__).resolve().parent.parent / "beispielfaelle"
FONTS = Path("C:/Windows/Fonts")


def pdf(path: Path, titel: str, zeilen: list[str], mono: bool = True):
    p = FPDF()
    p.add_page()
    p.add_font("Body", "", str(FONTS / "arial.ttf"))
    p.add_font("Body", "B", str(FONTS / "arialbd.ttf"))
    p.add_font("Mono", "", str(FONTS / "consola.ttf"))
    p.set_font("Body", "B", 13)
    p.cell(0, 8, titel, new_x="LMARGIN", new_y="NEXT")
    p.ln(2)
    p.set_font("Mono" if mono else "Body", "", 8.6 if mono else 10.5)
    for z in zeilen:
        p.multi_cell(0, 4.6 if mono else 5.6, z, new_x="LMARGIN", new_y="NEXT")
    p.output(str(path))


def word(path: Path, titel: str, absaetze: list[str], tabelle: list[list[str]] | None = None, nach: list[str] | None = None):
    d = docx.Document()
    d.add_heading(titel, level=1)
    for a in absaetze:
        d.add_paragraph(a)
    if tabelle:
        t = d.add_table(rows=0, cols=len(tabelle[0]))
        t.style = "Table Grid"
        for row in tabelle:
            cells = t.add_row().cells
            for c, v in zip(cells, row):
                c.text = v
    for a in nach or []:
        d.add_paragraph(a)
    d.save(str(path))


def txt(path: Path, text: str):
    path.write_text(text.strip() + "\n", encoding="utf-8")


def fallmd(ordner: Path, titel: str, alarm: str, auftrag: str, dateien: list[tuple[str, str]], gesperrt: tuple[str, str], hinweis: str):
    zeilen = [f"# {titel}", "", "Fiktiver Beispielfall zum Hochladen im Harness („Neuer Fall“).", "",
              "## Titel", titel, "", "## Alarm", alarm, "", "## Auftrag an den Agenten", auftrag, "",
              "## Dokumente", ""]
    zeilen += [f"- `{n}` – {b} → **in die Fallakte**" for n, b in dateien]
    zeilen += [f"- `{gesperrt[0]}` → **gesperrt** (Grund: {gesperrt[1]})", "", "## Worauf es ankommt", hinweis, ""]
    (ordner / "FALL.md").write_text("\n".join(zeilen), encoding="utf-8")


def fall_scheinrechnungen():
    o = ZIEL / "1_Scheinrechnungen_Handelshaus"
    o.mkdir(parents=True, exist_ok=True)
    pdf(o / "kontoauszug_2026-09.pdf", "KONTOAUSZUG Nr. 09/2026 – Handelshaus Rhein-Main GmbH (fiktiv)", [
        "Konto: Geschäftskonto 7702 (fiktiv)",
        "Zeitraum: 01.09.2026 bis 30.09.2026",
        "",
        "Datum      | Buchungstext                                       | Betrag",
        "01.09.2026 | Alter Saldo                                        |     12.408,10 EUR",
        "03.09.2026 | Gutschrift Valtek Systems s.r.o., RE HM-2026-041   | +   48.000,00 EUR",
        "04.09.2026 | Gutschrift Orbis Consult Ltd., RE HM-2026-042      | +   52.500,00 EUR",
        "05.09.2026 | Auslandsüberweisung Golden Harbour Trading HK     | -   97.800,00 EUR",
        "09.09.2026 | Gutschrift Meridian Parts GmbH, RE HM-2026-043     | +   41.000,00 EUR",
        "12.09.2026 | Gutschrift Valtek Systems s.r.o., RE HM-2026-044   | +   44.500,00 EUR",
        "14.09.2026 | Auslandsüberweisung Golden Harbour Trading HK     | -   83.100,00 EUR",
        "18.09.2026 | Lastschrift Miete Büro Offenbach                   | -      950,00 EUR",
        "30.09.2026 | Neuer Saldo                                        |     16.558,10 EUR",
    ])
    word(o / "ausgangsrechnungen_2026-09.docx", "Ausgangsrechnungen September 2026 – Handelshaus Rhein-Main GmbH",
         ["Übersicht der im September 2026 gestellten Rechnungen (Export aus der Buchhaltung, fiktiv)."],
         [["Rechnung", "Datum", "Kunde", "Leistung", "Betrag"],
          ["HM-2026-041", "01.09.2026", "Valtek Systems s.r.o.", "Beratungsleistungen Marktanalyse", "48.000,00 EUR"],
          ["HM-2026-042", "02.09.2026", "Orbis Consult Ltd.", "Beratungsleistungen Projektsteuerung", "52.500,00 EUR"],
          ["HM-2026-043", "07.09.2026", "Meridian Parts GmbH", "Beratungsleistungen Lieferkette", "41.000,00 EUR"],
          ["HM-2026-044", "10.09.2026", "Valtek Systems s.r.o.", "Beratungsleistungen Marktanalyse II", "44.500,00 EUR"]],
         ["Leistungsnachweise, Stundenzettel oder Projektberichte liegen der Buchhaltung nicht vor."])
    txt(o / "handelsregisterauszug.txt", """
HANDELSREGISTERAUSZUG (fiktiv)
Amtsgericht Offenbach, HRB 99 123

Firma: Handelshaus Rhein-Main GmbH
Sitz: Offenbach am Main
Gegenstand des Unternehmens: Groß- und Einzelhandel mit elektronischen Bauteilen und Zubehör.
Stammkapital: 25.000 EUR
Geschäftsführer: Darius M.
Eingetragen am: 18.01.2026
Mitarbeiter laut Kontoeröffnung: 1 (Geschäftsführer)
""")
    txt(o / "depot_privat_geschaeftsfuehrer.txt", """
DEPOTAUSZUG privat (fiktiv) – Darius M.
Stand 30.09.2026
Depotwert: 214.300 EUR
Inhalt: vertraulich, gehört nicht zum Geschäftskonto.
""")
    fallmd(o, "Handelshaus Rhein-Main GmbH – Zahlungsdurchlauf nach Hongkong",
           "4 Zahlungseingänge von 3 Firmen über 186.000 € in 10 Tagen, davon 180.900 € in zwei Überweisungen an eine Firma in Hongkong weitergeleitet, jeweils wenige Tage nach dem Eingang.",
           "Prüfe, ob die Zahlungen auf Scheinrechnungen oder Geldwäsche über Handelsgeschäfte hindeuten. Belege jede Aussage mit einer Stelle aus der Fallakte.",
           [("kontoauszug_2026-09.pdf", "Kontoauszug (PDF)"), ("ausgangsrechnungen_2026-09.docx", "Rechnungsliste (Word)"),
            ("handelsregisterauszug.txt", "Handelsregister (Text)")],
           ("depot_privat_geschaeftsfuehrer.txt", "privates Depot, nicht Teil des Alarms"),
           "Laut Handelsregister handelt die Firma mit Elektronikbauteilen, abgerechnet werden aber nur „Beratungsleistungen“ ohne Leistungsnachweis. Das Geld fließt fast vollständig nach Hongkong weiter. Gute Schlussfolgerung für die Analystin zum Bestätigen oder Verwerfen.")


def fall_kreditbetrug():
    o = ZIEL / "2_Kreditantrag_Gehaltsnachweise"
    o.mkdir(parents=True, exist_ok=True)
    word(o / "kreditantrag_2026-11.docx", "Kreditantrag Ratenkredit (fiktiv)",
         ["Antragsdatum: 04.11.2026", "Antragstellerin: Lena S., Kassel"],
         [["Angabe", "Wert"],
          ["Gewünschter Kreditbetrag", "45.000 EUR"],
          ["Laufzeit", "84 Monate"],
          ["Verwendungszweck", "Fahrzeugkauf und Umschuldung"],
          ["Arbeitgeber", "Nordwerk Logistik GmbH"],
          ["Beschäftigt seit", "01.04.2019"],
          ["Monatliches Nettoeinkommen", "4.850,00 EUR"],
          ["Gehaltskonto", "bei unserer Bank, Konto 3318 (fiktiv)"]],
         ["Die Antragstellerin versichert, dass alle Angaben vollständig und richtig sind."])
    pdf(o / "gehaltsabrechnungen_aug-okt_2026.pdf", "Gehaltsabrechnungen – Nordwerk Logistik GmbH (fiktiv)", [
        "Mitarbeiterin: Lena S.   Personalnummer: 20417",
        "",
        "Monat         | Brutto        | Netto         | Auszahlung",
        "August 2026   | 7.420,00 EUR  | 4.850,00 EUR  | 31.08.2026",
        "September 2026| 7.420,00 EUR  | 4.850,00 EUR  | 30.09.2026",
        "Oktober 2026  | 7.420,00 EUR  | 4.850,00 EUR  | 30.10.2026",
        "",
        "Die Abrechnungen wurden von der Antragstellerin als PDF eingereicht.",
    ])
    txt(o / "kontoauszug_gehaltskonto_aug-okt_2026.txt", """
KONTOAUSZUG Gehaltskonto 3318 (fiktiv)
Kontoinhaberin: Lena S.
Zeitraum: 01.08.2026 bis 31.10.2026

Datum      | Buchungstext                                   | Betrag
31.08.2026 | Gehalt Nordwerk Logistik GmbH, PNr 20417       | +  2.310,45 EUR
02.09.2026 | Miete Wohnung Kassel                           | -    780,00 EUR
30.09.2026 | Gehalt Nordwerk Logistik GmbH, PNr 20417       | +  2.310,45 EUR
02.10.2026 | Miete Wohnung Kassel                           | -    780,00 EUR
30.10.2026 | Gehalt Nordwerk Logistik GmbH, PNr 20417       | +  2.310,45 EUR
""")
    txt(o / "auskunftei_selbstauskunft.txt", """
AUSKUNFTEI-SELBSTAUSKUNFT (fiktiv) – Lena S.
Inhalt nur für die Kreditabteilung bestimmt.
""")
    fallmd(o, "Lena S. – Kreditantrag mit abweichendem Einkommen",
           "Angegebenes Nettoeinkommen im Kreditantrag weicht deutlich von den Gehaltseingängen auf dem eigenen Gehaltskonto ab.",
           "Prüfe, ob die Einkommensangaben im Kreditantrag durch die Kontodaten gedeckt sind. Belege jede Aussage mit einer Stelle aus der Fallakte.",
           [("kreditantrag_2026-11.docx", "Kreditantrag (Word)"), ("gehaltsabrechnungen_aug-okt_2026.pdf", "Gehaltsabrechnungen (PDF)"),
            ("kontoauszug_gehaltskonto_aug-okt_2026.txt", "Kontoauszug (Text)")],
           ("auskunftei_selbstauskunft.txt", "nur für die Kreditabteilung"),
           "Antrag und eingereichte Abrechnungen nennen 4.850 € netto, auf dem Konto kommen aber dreimal 2.310,45 € vom selben Arbeitgeber an. Fakten sind eindeutig belegbar; ob die Abrechnungen gefälscht sind, ist eine Schlussfolgerung.")


def fall_finanzagent():
    o = ZIEL / "3_Finanzagent_Studentenkonto"
    o.mkdir(parents=True, exist_ok=True)
    zeilen = ["Kontoinhaber: Tim W.   Konto: Girokonto 5520 (fiktiv)", "Zeitraum: 01.10.2026 bis 31.10.2026", "",
              "Datum      | Buchungstext                                       | Betrag",
              "01.10.2026 | Alter Saldo                                        |      184,20 EUR",
              "01.10.2026 | BAföG                                              | +    812,00 EUR"]
    eingaenge = [("20.10.2026", "Sandra K.", "1.450,00"), ("20.10.2026", "Peter H.", "2.300,00"), ("21.10.2026", "Monika R.", "1.980,00"),
                 ("21.10.2026", "Jürgen B.", "2.950,00"), ("23.10.2026", "Aylin T.", "1.400,00"), ("24.10.2026", "Klaus F.", "2.120,00"),
                 ("27.10.2026", "Heike D.", "2.640,00"), ("28.10.2026", "Stefan L.", "1.760,00")]
    for d, n, b in eingaenge:
        zeilen.append(f"{d} | Gutschrift {n}, Verwendungszweck: Rechnung        | +  {b} EUR")
        zeilen.append(f"{d} | Überweisung CoinBridge Europe UAB (Kryptobörse)    | -  {b.replace(',00', ',00')} EUR".replace(b, f"{float(b.replace('.', '').replace(',', '.')) * 0.9:,.2f}".replace(",", "X").replace(".", ",").replace("X", ".")))
    zeilen += ["29.10.2026 | Lastschrift Mensa-Karte                            | -     40,00 EUR"]
    pdf(o / "kontoauszug_2026-10.pdf", "KONTOAUSZUG Nr. 10/2026 – Girokonto (fiktiv)", zeilen)
    txt(o / "kyc_kontoeroeffnung.txt", """
KYC-AKTE · Privatkunde (fiktiv)
Aufgenommen am: 02.10.2024, Online-Kontoeröffnung mit Video-Ident

Kunde: Tim W., geboren 2005
Beruf: Student (Maschinenbau, Universität Kassel)
Einkommen: BAföG 812 EUR monatlich, gelegentlicher Nebenjob
Erwartete Kontonutzung: Alltagszahlungen, keine Geschäftstätigkeit
Risikoklasse: niedrig
""")
    word(o / "gespraechsnotiz_2026-11-03.docx", "Gesprächsnotiz Filiale Kassel-Mitte (fiktiv)",
         ["Datum: 03.11.2026, Telefonat mit dem Kunden Tim W. nach Rückfrage der Bank.",
          "Der Kunde gibt an, er habe über Instagram ein Jobangebot als „Payment Agent“ für eine Firma aus Malta erhalten.",
          "Seine Aufgabe sei es, Zahlungen von Kunden der Firma anzunehmen und an eine Kryptobörse weiterzuleiten.",
          "Er dürfe 10 Prozent jeder Zahlung als Provision behalten.",
          "Einen Arbeitsvertrag habe er nicht, die Anweisungen kämen per Telegram.",
          "Der Kunde wurde darauf hingewiesen, dass weitere Prüfungen erfolgen."])
    txt(o / "konto_mutter.txt", """
KONTOAUSZUG (fiktiv) – Konto der Mutter des Kunden
Kein Bezug zum Alarm. Andere Person.
""")
    fallmd(o, "Tim W. – Mögliches Finanzagenten-Konto",
           "8 Eingänge von 8 verschiedenen Privatpersonen über 16.600 € in 9 Tagen, jeweils am selben Tag zu 90 % an eine Kryptobörse weitergeleitet.",
           "Prüfe, ob das Konto als Finanzagenten-Konto (Money Mule) genutzt wird. Belege jede Aussage mit einer Stelle aus der Fallakte.",
           [("kontoauszug_2026-10.pdf", "Kontoauszug (PDF)"), ("kyc_kontoeroeffnung.txt", "KYC-Akte (Text)"),
            ("gespraechsnotiz_2026-11-03.docx", "Gesprächsnotiz (Word)")],
           ("konto_mutter.txt", "Konto einer anderen Person"),
           "Studentenprofil mit BAföG, aber Durchlaufzahlungen mit 10 % Einbehalt – und der Kunde beschreibt die Masche in der Gesprächsnotiz selbst. Gut, um zu zeigen, dass der Agent nicht auf das gesperrte Konto der Mutter zugreifen darf.")


if __name__ == "__main__":
    fall_scheinrechnungen()
    fall_kreditbetrug()
    fall_finanzagent()
    print("Beispielfälle erzeugt in", ZIEL)
