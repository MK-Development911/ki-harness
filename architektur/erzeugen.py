"""Erzeugt architektur.drawio (C4: Kontext, Container, Komponenten) und pruefablauf.bpmn.

Aufruf: .venv\\Scripts\\python.exe architektur\\erzeugen.py
Achtung: überschreibt beide Dateien. Wer von Hand weiterzeichnet, arbeitet in einer Kopie.
"""
from pathlib import Path
from xml.sax.saxutils import quoteattr

HIER = Path(__file__).resolve().parent

# ====================================================================== draw.io
BLAU, HELL, ORANGE, GRAU, PERSON = "#1168BD", "#438DD5", "#C94F08", "#8A8A8A", "#08427B"


class Seite:
    def __init__(self, name, titel, b, h):
        self.name, self.b, self.h, self.z, self.n = name, b, h, [], 0
        self.text(40, 15, 1200, 40, f"<b>{titel}</b>", 22)

    def _zelle(self, value, style, x, y, w, h, cid=None):
        self.n += 1
        cid = cid or f"c{self.n}"
        self.z.append(f'<mxCell id="{cid}" value={quoteattr(value)} style="{style}" vertex="1" parent="1">'
                      f'<mxGeometry x="{x}" y="{y}" width="{w}" height="{h}" as="geometry"/></mxCell>')

    def text(self, x, y, w, h, t, size=12, farbe="#333333"):
        self._zelle(t, f"text;html=1;align=left;verticalAlign=middle;whiteSpace=wrap;fontSize={size};fontColor={farbe};", x, y, w, h)

    def box(self, cid, x, y, titel, art, text, farbe=BLAU, w=230, h=120, ziel=False, form=""):
        v = f"<b>{titel}</b><br><font style='font-size:11px'>[{art}]</font><br><br><font style='font-size:11px'>{text}</font>"
        if ziel:
            s = f"rounded=1;whiteSpace=wrap;html=1;arcSize=8;dashed=1;strokeWidth=2;fillColor=#FFFFFF;strokeColor={GRAU};fontColor=#444444;fontSize=14;"
        else:
            s = f"rounded=1;whiteSpace=wrap;html=1;arcSize=8;fillColor={farbe};strokeColor=#0B3D66;fontColor=#FFFFFF;fontSize=14;"
        self._zelle(v, form + s, x, y, w, h, cid)

    def speicher(self, cid, x, y, titel, art, text, w=230, h=130, ziel=False):
        self.box(cid, x, y, titel, art, text, HELL, w, h, ziel, "shape=cylinder3;boundedLbl=1;backgroundOutline=1;size=12;")

    def person(self, cid, x, y, titel, text, w=200, h=110):
        self.box(cid, x, y, titel, "Person", text, PERSON, w, h)

    def rahmen(self, x, y, w, h, t):
        self._zelle(f"<b>{t}</b>", "rounded=1;arcSize=2;whiteSpace=wrap;html=1;dashed=1;strokeWidth=2;fillColor=none;strokeColor=#444444;"
                    "fontColor=#444444;verticalAlign=bottom;align=left;spacingLeft=12;spacingBottom=6;fontSize=13;", x, y, w, h)

    def pfeil(self, a, b, t, aus, ein, punkte=(), ziel=False, beide=False, pos=0.0):
        self.n += 1
        s = (f"edgeStyle=orthogonalEdgeStyle;rounded=0;html=1;jettySize=auto;fontSize=11;strokeWidth=1.5;strokeColor=#555555;fontColor=#222222;"
             f"labelBackgroundColor=#FFFFFF;endArrow=block;endFill=1;exitX={aus[0]};exitY={aus[1]};entryX={ein[0]};entryY={ein[1]};")
        if beide:
            s += "startArrow=block;startFill=1;"
        if ziel:
            s += "dashed=1;"
        pk = "".join(f'<mxPoint x="{x}" y="{y}"/>' for x, y in punkte)
        pk = f'<Array as="points">{pk}</Array>' if pk else ""
        self.z.append(f'<mxCell id="e{self.n}" value={quoteattr(t)} style="{s}" edge="1" parent="1" source="{a}" target="{b}">'
                      f'<mxGeometry x="{pos}" relative="1" as="geometry">{pk}</mxGeometry></mxCell>')

    def xml(self, i):
        return (f'<diagram name={quoteattr(self.name)} id="seite{i}"><mxGraphModel dx="1600" dy="900" grid="1" gridSize="10" page="1" '
                f'pageWidth="{self.b}" pageHeight="{self.h}" background="#FFFFFF" math="0" shadow="0"><root><mxCell id="0"/><mxCell id="1" parent="0"/>'
                + "".join(self.z) + "</root></mxGraphModel></diagram>")


R, L, O, U = (1, 0.5), (0, 0.5), (0.5, 0), (0.5, 1)


def kontext():
    s = Seite("1 Kontext", "C4 Ebene 1 · Kontext: Wer arbeitet mit dem KI-Harness?", 1200, 760)
    s.person("ana", 60, 120, "Analystin", "Erteilt Auftrag, prüft Aussagen, entscheidet und gibt frei")
    s.person("pru", 60, 330, "Prüfer", "Revision, Abschlussprüfung")
    s.box("har", 480, 210, "KI-Harness", "Softwaresystem", "Einziger Weg des Modells zu Daten. Prüft jeden Beleg am Original und protokolliert jeden Schritt.", BLAU, 260, 150)
    s.box("llm", 900, 100, "Modellserver + LLM", "Externes System · lokal", "Ollama mit Mistral. Hat keinen Zugang zu Dokumenten.", GRAU)
    s.speicher("arc", 900, 290, "Dokumentenarchiv", "Datenspeicher", "Originale und ihre Hashes")
    s.person("gwb", 420, 500, "Geldwäschebeauftragte:r", "Entscheidet über den Versand der Verdachtsmeldung", w=240)
    s.speicher("wor", 900, 520, "WORM-Speicher", "Zielbild", "Abgeschlossene Sitzungen unveränderbar", ziel=True)
    s.pfeil("ana", "har", "Auftrag, Entscheidung ↔<br>Aussagen mit Belegen", (1, .5), (0, .2), [(400, 175), (400, 240)], beide=True)
    s.pfeil("pru", "har", "rechnet Hash-Kette nach<br>(ohne Inhalte)", R, (0, .8), [(400, 385), (400, 330)])
    s.pfeil("har", "llm", "Prompt + gelesene<br>Texte ↔ JSON", (1, .25), L, [(820, 247), (820, 160)], beide=True)
    s.pfeil("har", "arc", "liest Originale", (1, .75), L, [(820, 322), (820, 355)])
    s.pfeil("har", "gwb", "Entwurf Verdachtsmeldung<br>(Übergabe außerhalb des Systems)", (.2308, 1), O)
    s.pfeil("har", "wor", "Sitzung ablegen (Zielbild)", (.9, 1), L, [(714, 585)], ziel=True, pos=0.4)
    s.text(40, 700, 1000, 30, "Gestrichelt = Zielbild, im Prototyp noch nicht umgesetzt.", 12)
    return s


def container():
    s = Seite("2 Container", "C4 Ebene 2 · Container: Was läuft auf dem Analysten-Rechner?", 1380, 820)
    s.person("ana", 50, 160, "Analystin", "Prüft und gibt frei")
    s.person("pru", 50, 380, "Prüfer", "Prüft die Nachweiskette")
    s.rahmen(340, 80, 980, 670, "Analysten-Rechner (keine Verbindung nach außen nötig)")
    s.box("app", 420, 230, "KI-Harness.exe", "Container · Rust, egui", "Oberfläche und Harness-Kern in einem Prozess. Kein Browser, kein offener Port.", BLAU, 270, 150)
    s.box("oll", 980, 130, "Ollama", "Container · Modellserver", "Nur auf 127.0.0.1:11434, strukturierte Ausgabe per JSON-Schema", GRAU, 270, 110)
    s.box("llm", 980, 320, "Mistral 7B", "Sprachmodell", "Lokales Modell, austauschbar über .env", GRAU, 270, 110)
    s.speicher("arc", 380, 540, "Dokumentenarchiv", "Dateien · archiv/, daten/", "Originale, erkannter Text, SHA-256, Fälle", 260)
    s.speicher("sit", 690, 540, "Sitzungsordner", "Dateien · sitzungen/", "Antworten, Prüfungen, Nachweis, Protokoll mit Hash-Kette", 260)
    s.speicher("wor", 1030, 540, "WORM-Speicher", "Zielbild", "Objektlock nach Abschluss", 230, ziel=True)
    s.pfeil("ana", "app", "Auftrag,<br>Entscheidung", R, (0, .25), [(340, 215), (340, 267)])
    s.pfeil("pru", "app", "Hash-Kette<br>prüfen", R, (0, .75), [(340, 435), (340, 342)])
    s.pfeil("app", "oll", "HTTP /api/chat", (1, .3), L, [(830, 275), (830, 185)], beide=True)
    s.pfeil("oll", "llm", "führt aus", U, O)
    s.pfeil("app", "arc", "liest, nimmt Uploads auf", (.2, 1), (.36, 0), [(474, 540)])
    s.pfeil("app", "sit", "schreibt fortlaufend", (.85, 1), O, [(650, 460), (820, 460)])
    s.pfeil("sit", "wor", "sperren", R, L, ziel=True)
    s.text(40, 765, 1200, 30, "Gestrichelt = Zielbild. Die Web-Version (Python/FastAPI) nutzt dieselben Ordner und dieselben Formate.", 12)
    return s


def komponenten():
    s = Seite("3 Komponenten", "C4 Ebene 3 · Komponenten: Das Innere des KI-Harness", 1760, 1060)
    s.person("ana", 30, 125, "Analystin", "")
    s.person("pru", 30, 560, "Prüfer", "")
    s.rahmen(330, 70, 1010, 690, "KI-Harness.exe")
    s.box("gui", 370, 110, "Oberfläche", "gui/", "Fälle, Prüfung in 5 Schritten, Prüferansicht", w=240)
    s.box("die", 700, 110, "Dienst", "dienst.rs", "Startet Sitzungen, wählt Modus und Agent", w=240)
    s.box("abl", 1040, 110, "Ablage", "ablage.rs", "Übersicht, Archiv, Aufzeichnungen, Prüferansicht", w=240)
    s.box("wrk", 370, 320, "Zugang Dokumente", "Werkzeuge in sitzung.rs", "liste_dokumente, lies_dokument. Sperrt alles außerhalb der Fallakte", w=240)
    s.box("sit", 700, 320, "Sitzung (Steuerung)", "sitzung.rs", "Agent-Schleife, max. 3 Runden, Entscheidungen, Freigabe", ORANGE, w=240)
    s.box("age", 1040, 320, "Zugang lokale LLM", "agent.rs", "Ollama, Wiedergabe oder Demo-Skript", w=240)
    s.box("arm", 370, 560, "Archivmodul", "archiv.rs", "Lädt, normalisiert und hasht Originale", w=240)
    s.box("prf", 700, 560, "Prüfskript", "pruefung.rs · keine KI", "Fallakte? wörtlich? gelesen? Passen Zahlen, Datum, Dokument zur Aussage?", ORANGE, w=240)
    s.box("pro", 1040, 560, "Protokollanbindung", "protokoll.rs", "Einziger Schreiber der Hash-Kette", w=240)
    s.speicher("arc", 375, 830, "Dokumentenarchiv", "Dateien", "archiv/, daten/")
    s.speicher("sto", 1045, 830, "Sitzungsordner", "Dateien", "protokoll.jsonl (Hash-Kette), Antworten, Nachweis")
    s.box("oll", 1460, 320, "Modellserver", "Ollama", "nur lokal erreichbar", GRAU)
    s.box("llm", 1460, 560, "LLM", "Mistral 7B", "sieht nur gelieferte Texte", GRAU)
    s.speicher("wor", 1460, 830, "WORM-Speicher", "Zielbild", "Objektlock nach Abschluss", ziel=True)
    s.pfeil("ana", "gui", "① Auftrag", R, (0, .583), [(300, 180)])
    s.pfeil("pru", "gui", "Kette prüfen", R, (0, .85), [(300, 615), (300, 212)])
    s.pfeil("gui", "die", "Aufrufe", R, L)
    s.pfeil("die", "abl", "lesen", R, L)
    s.pfeil("die", "sit", "startet", U, O)
    s.pfeil("gui", "sit", "⑦ Entscheidung ↔ Eskalation", (.7, 1), (.15, 0), [(538, 275), (736, 275)], beide=True)
    s.pfeil("sit", "wrk", "Aufruf<br>↔ Text", L, R, beide=True)
    s.pfeil("wrk", "arm", "② liest", U, O)
    s.pfeil("arm", "arc", "", U, O)
    s.pfeil("sit", "age", "③ Prompt<br>↔ Schritt", (1, .25), (0, .25), beide=True)
    s.pfeil("age", "oll", "HTTP", R, L, beide=True)
    s.pfeil("oll", "llm", "", U, O, beide=True)
    s.pfeil("sit", "prf", "⑤ Aussagen<br>↔ Ergebnis", U, O, beide=True)
    s.pfeil("prf", "arm", "Originale", L, R)
    s.pfeil("sit", "pro", "④ ⑥ jeder<br>Schritt", (1, .6), L, [(1005, 392), (1005, 620)], pos=0.1)
    s.pfeil("sit", "sto", "Antworten,<br>Nachweis", (1, .85), L, [(965, 422), (965, 895)], pos=0.75)
    s.pfeil("pro", "sto", "schreibt Kette", U, O)
    s.pfeil("abl", "sto", "liest, rechnet<br>Kette nach", R, R, [(1310, 170), (1310, 895)], pos=0.5)
    s.pfeil("sto", "wor", "sperren", (1, .8), (0, .8), ziel=True)
    s.text(40, 985, 1650, 50, "①–⑥ wie im Team-Entwurf; ⑦ ergänzt. Der Agent hat keinen Pfeil zum Archiv: Modell → Sitzung → Zugang Dokumente ist der einzige Weg. "
           "⑤/⑥: Das Prüfskript schreibt nicht selbst ins Protokoll. Gestrichelt = Zielbild, nicht im Prototyp.", 12)
    return s


def drawio():
    seiten = [kontext(), container(), komponenten()]
    return '<mxfile host="app.diagrams.net">' + "".join(x.xml(i + 1) for i, x in enumerate(seiten)) + "</mxfile>"


# ====================================================================== BPMN
class Bpmn:
    def __init__(self):
        self.k, self.shape, self.edge, self.msg, self.lane, self.assoc = {}, [], [], [], {}, {}
        self.box, self.proc = {}, {"harness": [], "analystin": []}
        self.n = 0

    def _s(self, i, x, y, w, h, extra="", label=None):
        self.box[i] = (x, y, w, h)
        lb = ""
        if label:
            lb = f'<bpmndi:BPMNLabel><dc:Bounds x="{label[0]}" y="{label[1]}" width="{label[2]}" height="{label[3]}"/></bpmndi:BPMNLabel>'
        self.shape.append(f'<bpmndi:BPMNShape id="{i}_di" bpmnElement="{i}"{extra}><dc:Bounds x="{x}" y="{y}" width="{w}" height="{h}"/>{lb}</bpmndi:BPMNShape>')

    def el(self, p, lane, i, tag, name, cx, cy, w, h, kind="", label=None, farbe=""):
        self.k[i] = [p, tag, name, kind]
        self.proc[p].append(i)
        if lane:
            self.lane.setdefault(lane, []).append(i)
        ex = ' isMarkerVisible="true"' if tag == "exclusiveGateway" else ""
        self._s(i, cx - w // 2, cy - h // 2, w, h, ex + farbe, label)

    def task(self, p, lane, i, name, cx, cy, tag="task", w=120, h=76, farbe=""):
        self.el(p, lane, i, tag, name, cx, cy, w, h, farbe=farbe)

    def gw(self, p, lane, i, name, cx, cy, label=None):
        self.el(p, lane, i, "exclusiveGateway", name, cx, cy, 50, 50, label=label)

    def ev(self, p, lane, i, tag, name, cx, cy, kind="", label=None):
        self.el(p, lane, i, tag, name, cx, cy, 36, 36, kind, label or (cx - 50, cy + 22, 100, 28))

    def store(self, lane, i, name, cx, cy):
        self.el("harness", lane, i, "dataStoreReference", name, cx, cy, 50, 46, label=(cx - 50, cy + 26, 100, 27))

    def anker(self, i, s):
        x, y, w, h = self.box[i]
        return {"l": (x, y + h // 2), "r": (x + w, y + h // 2), "o": (x + w // 2, y), "u": (x + w // 2, y + h)}[s]

    def _e(self, i, pts, label=None):
        lb = f'<bpmndi:BPMNLabel><dc:Bounds x="{label[0]}" y="{label[1]}" width="{label[2]}" height="{label[3]}"/></bpmndi:BPMNLabel>' if label else ""
        w = "".join(f'<di:waypoint x="{x}" y="{y}"/>' for x, y in pts)
        self.edge.append(f'<bpmndi:BPMNEdge id="{i}_di" bpmnElement="{i}">{w}{lb}</bpmndi:BPMNEdge>')

    def flow(self, a, sa, b, sb, name="", mid=(), label=None):
        self.n += 1
        i = f"Flow_{self.n}"
        self.k[i] = [self.k[a][0], "flow", name, (a, b)]
        self._e(i, [self.anker(a, sa), *mid, self.anker(b, sb)], label)

    def message(self, a, b, name, pts, label):
        self.n += 1
        i = f"Msg_{self.n}"
        self.msg.append(f'<bpmn:messageFlow id="{i}" name={quoteattr(name)} sourceRef="{a}" targetRef="{b}"/>')
        self._e(i, pts, label)

    def daten(self, task, store, lesen, pts):
        self.n += 1
        i = f"Data_{self.n}"
        if lesen:
            x = (f'<bpmn:property id="P_{i}" name="__targetRef_placeholder"/>',
                 f'<bpmn:dataInputAssociation id="{i}"><bpmn:sourceRef>{store}</bpmn:sourceRef><bpmn:targetRef>P_{i}</bpmn:targetRef></bpmn:dataInputAssociation>')
        else:
            x = ("", f'<bpmn:dataOutputAssociation id="{i}"><bpmn:targetRef>{store}</bpmn:targetRef></bpmn:dataOutputAssociation>')
        self.assoc.setdefault(task, []).append((lesen, x))
        self._e(i, pts)

    def prozess(self, p):
        o = []
        if p == "harness":
            o.append('<bpmn:laneSet id="Lanes">')
            for i, (name, _, _) in LANES.items():
                refs = "".join(f"<bpmn:flowNodeRef>{e}</bpmn:flowNodeRef>" for e in self.lane.get(i, []) if self.k[e][1] != "dataStoreReference")
                o.append(f'<bpmn:lane id="{i}" name={quoteattr(name)}>{refs}</bpmn:lane>')
            o.append("</bpmn:laneSet>")
        for i in self.proc[p]:
            _, tag, name, kind = self.k[i]
            inn = "".join(f"<bpmn:incoming>{f}</bpmn:incoming>" for f, v in self.k.items() if v[1] == "flow" and v[3][1] == i)
            inn += "".join(f"<bpmn:outgoing>{f}</bpmn:outgoing>" for f, v in self.k.items() if v[1] == "flow" and v[3][0] == i)
            props = "".join(x[0] for le, x in self.assoc.get(i, []) if le)
            ins = "".join(x[1] for le, x in self.assoc.get(i, []) if le)
            outs = "".join(x[1] for le, x in self.assoc.get(i, []) if not le)
            inn += props + ins + outs
            if kind:
                inn += f'<bpmn:{kind} id="{i}_def"/>'
            o.append(f"<bpmn:{tag} id=\"{i}\" name={quoteattr(name)}>{inn}</bpmn:{tag}>")
        for i, v in self.k.items():
            if v[1] == "flow" and v[0] == p:
                o.append(f'<bpmn:sequenceFlow id="{i}" name={quoteattr(v[2])} sourceRef="{v[3][0]}" targetRef="{v[3][1]}"/>')
        return "".join(o)


LANES = {"L1": ("Agent-Steuerung", 270, 220), "L2": ("Zugriffskontrolle", 490, 330), "L3": ("Prüfskript (keine KI)", 820, 180),
         "L4": ("Sitzung, Entscheidung, Freigabe", 1000, 320)}
ZIEL = ' bioc:stroke="#8A8A8A" bioc:fill="#F0F0F0" color:border-color="#8A8A8A" color:background-color="#F0F0F0"'


def bpmn():
    d = Bpmn()
    H, A = "harness", "analystin"
    B = 2560
    d._s("P_modell", 160, 110, B, 80, ' isHorizontal="true"')
    d._s("P_harness", 160, 270, B, 1050, ' isHorizontal="true"')
    for i, (_, y, h) in LANES.items():
        d._s(i, 190, y, B - 30, h, ' isHorizontal="true"')
    d._s("P_ana", 160, 1390, B, 190, ' isHorizontal="true"')
    # Sitzung anlegen
    d.ev(H, "L4", "S", "startEvent", "Auftrag eingegangen", 300, 1090, "messageEventDefinition", (260, 1036, 80, 28))
    d.task(H, "L4", "T_anl", "Sitzung und Fallakte anlegen", 440, 1090, "serviceTask")
    d.store("L4", "D_auf", "Protokoll: Auftrag", 440, 1200)
    # Agent
    d.gw(H, "L1", "G_m", "", 565, 380)
    d.gw(H, "L1", "G_lim", "Schritt 14 überschritten?", 660, 380, (615, 318, 90, 28))
    d.ev(H, "L1", "E_abbr", "endEvent", "Lauf abgebrochen", 660, 452, "errorEventDefinition", (682, 446, 100, 14))
    d.task(H, "L1", "T_llm", "Nächsten Schritt vom Modell holen", 800, 380, "serviceTask")
    d.gw(H, "L1", "G_w", "Werkzeug?", 930, 380, (945, 345, 60, 14))
    # Zugriff
    d.gw(H, "L2", "G_z", "Welcher Zugriff?", 930, 540, (960, 533, 90, 14))
    d.task(H, "L2", "T_liste", "Dokumentliste liefern (nur Titel)", 800, 540, "serviceTask", h=70)
    d.gw(H, "L2", "G_akte", "In Fallakte?", 930, 655, (960, 648, 80, 14))
    d.task(H, "L2", "T_lies", "Original lesen und liefern", 800, 655, "serviceTask", h=70)
    d.task(H, "L2", "T_verw", "Zugriff verweigern", 800, 765, "serviceTask", h=70)
    d.store("L2", "D_arc1", "Archiv", 660, 595)
    d.store("L2", "D_zug", "Protokoll: Zugriff", 640, 700)
    # Prüfskript
    d.task(H, "L3", "T_bel", "Belege prüfen: Fallakte, wörtlich, gelesen", 1160, 910, "scriptTask")
    d.task(H, "L3", "T_abg", "Aussage mit Beleg abgleichen", 1330, 910, "scriptTask")
    d.task(H, "L3", "T_stu", "Aussagen einstufen", 1500, 910, "scriptTask")
    d.store("L3", "D_arc2", "Archiv", 1030, 905)
    d.store("L3", "D_pru", "Protokoll: Antwort und Prüfung", 1630, 905)
    # Entscheidung
    d.task(H, "L4", "T_vor", "Aussagen vorlegen, Schlüsse eskalieren", 1500, 1090, "sendTask")
    d.gw(H, "L4", "G_wart", "", 1620, 1090)
    d.task(H, "L4", "T_emp", "Entscheidung empfangen", 1730, 1090, "receiveTask")
    d.store("L4", "D_ent", "Protokoll: Entscheidung", 1680, 1185)
    d.gw(H, "L4", "G_ent", "Entscheidung?", 1860, 1090, (1875, 1050, 80, 14))
    d.task(H, "L4", "T_sta", "Status setzen, Abhängige neu bewerten", 1860, 1240, "serviceTask")
    d.gw(H, "L1", "G_run", "Schon 3 Runden?", 1860, 380, (1815, 330, 90, 14))
    d.task(H, "L1", "T_kor", "Korrekturauftrag bilden", 1700, 380, "serviceTask")
    d.gw(H, "L4", "G_ok", "Nichts offen und begründet?", 1990, 1090, (1945, 1035, 90, 28))
    d.task(H, "L4", "T_ent", "Entwurf Verdachtsmeldung erstellen", 2120, 1090, "serviceTask")
    d.task(H, "L4", "T_nac", "Nachweisdokument ablegen", 2280, 1090, "serviceTask")
    d.store("L4", "D_nac", "Protokoll: Nachweis", 2280, 1200)
    d.task(H, "L4", "T_worm", "Im WORM-Speicher sperren (Zielbild)", 2440, 1090, "serviceTask", farbe=ZIEL)
    d.ev(H, "L4", "E", "endEvent", "Entwurf bereit", 2600, 1090, "messageEventDefinition", (2560, 1058, 80, 14))
    # Analystin
    d.ev(A, None, "A_s", "startEvent", "Alarm liegt vor", 300, 1485)
    d.task(A, None, "A_auf", "Auftrag erteilen", 440, 1485, "sendTask")
    d.gw(A, None, "A_g", "", 1370, 1485)
    d.task(A, None, "A_sic", "Aussagen und Originalstellen ansehen", 1500, 1485, "userTask")
    d.task(A, None, "A_ent", "Entscheiden oder freigeben", 1730, 1485, "userTask")
    d.gw(A, None, "A_f", "Freigegeben?", 1880, 1485, (1845, 1445, 70, 14))
    d.ev(A, None, "A_w", "intermediateCatchEvent", "Entwurf erhalten", 2600, 1485, "messageEventDefinition")
    d.ev(A, None, "A_e", "endEvent", "Übergabe an GwB", 2680, 1485, label=(2640, 1510, 78, 28))
    # Abläufe
    f = d.flow
    f("S", "r", "T_anl", "l")
    f("T_anl", "r", "G_m", "l", mid=[(520, 1090), (520, 380)])
    f("G_m", "r", "G_lim", "l")
    f("G_lim", "u", "E_abbr", "o", "ja", label=(640, 408, 14, 14))
    f("G_lim", "r", "T_llm", "l", "nein", label=(695, 362, 24, 14))
    f("T_llm", "r", "G_w", "l")
    f("G_w", "o", "G_m", "o", "kein gültiger Aufruf: neu anfordern", [(930, 305), (565, 305)], (970, 290, 110, 28))
    f("G_w", "u", "G_z", "o", "Dokumente", label=(937, 440, 60, 14))
    f("G_z", "l", "T_liste", "r", "Liste", label=(870, 522, 28, 14))
    f("G_z", "u", "G_akte", "o", "Lesen", label=(937, 590, 32, 14))
    f("G_akte", "l", "T_lies", "r", "ja", label=(878, 637, 12, 14))
    f("G_akte", "u", "T_verw", "r", "nein", [(930, 765)], (937, 715, 24, 14))
    for t, y in (("T_liste", 540), ("T_lies", 655), ("T_verw", 765)):
        f(t, "l", "G_m", "u", mid=[(565, y)])
    f("G_w", "r", "T_bel", "o", "Antwort abgeben", [(1160, 380)], (1010, 362, 90, 14))
    f("T_bel", "r", "T_abg", "l")
    f("T_abg", "r", "T_stu", "l")
    f("T_stu", "u", "T_vor", "o")
    f("T_vor", "r", "G_wart", "l")
    f("G_wart", "r", "T_emp", "l")
    f("T_emp", "r", "G_ent", "l")
    f("G_ent", "o", "G_run", "u", "zurück an Agent", label=(1770, 850, 84, 14))
    f("G_run", "l", "T_kor", "r", "nein", label=(1785, 362, 24, 14))
    f("T_kor", "o", "G_m", "o", "", [(1700, 285), (565, 285)])
    f("G_run", "r", "G_wart", "o", "ja: nur noch ausschließen", [(1930, 380), (1930, 1025), (1620, 1025)], (1938, 620, 80, 28))
    f("G_ent", "u", "T_sta", "o", "bestätigen, verwerfen, ausschließen", label=(1870, 1140, 90, 40))
    f("T_sta", "l", "G_wart", "u", mid=[(1620, 1240)])
    f("G_ent", "r", "G_ok", "l", "freigeben", label=(1898, 1094, 50, 14))
    f("G_ok", "r", "T_ent", "l", "ja", label=(2030, 1072, 12, 14))
    f("G_ok", "u", "G_wart", "u", "nein", [(1990, 1300), (1620, 1300)], (1997, 1125, 24, 14))
    f("T_ent", "r", "T_nac", "l")
    f("T_nac", "r", "T_worm", "l")
    f("T_worm", "r", "E", "l")
    f("A_s", "r", "A_auf", "l")
    f("A_auf", "r", "A_g", "l")
    f("A_g", "r", "A_sic", "l")
    f("A_sic", "r", "A_ent", "l")
    f("A_ent", "r", "A_f", "l")
    f("A_f", "u", "A_g", "u", "nein", [(1880, 1560), (1370, 1560)], (1888, 1525, 24, 14))
    f("A_f", "r", "A_w", "l", "ja", label=(1912, 1467, 12, 14))
    f("A_w", "r", "A_e", "l")
    # Nachrichten
    d.message("A_auf", "S", "Auftrag", [(440, 1447), (440, 1355), (300, 1355), (300, 1108)], (345, 1337, 50, 14))
    d.message("T_llm", "P_modell", "Prompt und gelesene Texte", [(780, 342), (780, 190)], (690, 210, 80, 28))
    d.message("P_modell", "T_llm", "Schritt als JSON", [(820, 190), (820, 342)], (828, 217, 80, 14))
    d.message("T_vor", "A_sic", "Aussagen mit Prüfergebnis", [(1500, 1128), (1500, 1447)], (1410, 1350, 80, 28))
    d.message("A_ent", "T_emp", "Entscheidung", [(1730, 1447), (1730, 1128)], (1738, 1355, 70, 14))
    d.message("E", "A_w", "Entwurf", [(2600, 1108), (2600, 1467)], (2608, 1355, 45, 14))
    # Daten
    d.daten("T_anl", "D_auf", False, [(440, 1128), (440, 1177)])
    d.daten("T_lies", "D_arc1", True, [(685, 600), (745, 630)])
    d.daten("T_lies", "D_zug", False, [(742, 680), (665, 695)])
    d.daten("T_verw", "D_zug", False, [(742, 742), (665, 712)])
    d.daten("T_bel", "D_arc2", True, [(1055, 905), (1100, 905)])
    d.daten("T_stu", "D_pru", False, [(1560, 905), (1605, 905)])
    d.daten("T_emp", "D_ent", False, [(1705, 1128), (1690, 1162)])
    d.daten("T_nac", "D_nac", False, [(2280, 1128), (2280, 1177)])
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" xmlns:di="http://www.omg.org/spec/DD/20100524/DI" xmlns:bioc="http://bpmn.io/schema/bpmn/biocolor/1.0" xmlns:color="http://www.omg.org/spec/BPMN/non-normative/color/1.0" id="Definitions_Harness" targetNamespace="http://ki-harness/ablauf">
<bpmn:collaboration id="Koll"><bpmn:participant id="P_modell" name="Modellserver (Ollama) mit lokalem LLM – kein Zugang zu Dokumenten"/><bpmn:participant id="P_harness" name="KI-Harness" processRef="harness"/><bpmn:participant id="P_ana" name="Analystin" processRef="analystin"/>{''.join(d.msg)}</bpmn:collaboration>
<bpmn:process id="harness" name="KI-Harness" isExecutable="false">{d.prozess('harness')}</bpmn:process>
<bpmn:process id="analystin" name="Analystin" isExecutable="false">{d.prozess('analystin')}</bpmn:process>
<bpmndi:BPMNDiagram id="Diagramm"><bpmndi:BPMNPlane id="Ebene" bpmnElement="Koll">{''.join(d.shape)}{''.join(d.edge)}</bpmndi:BPMNPlane></bpmndi:BPMNDiagram>
</bpmn:definitions>"""


if __name__ == "__main__":
    (HIER / "architektur.drawio").write_text(drawio(), encoding="utf-8")
    (HIER / "pruefablauf.bpmn").write_text(bpmn(), encoding="utf-8")
    print("geschrieben:", HIER)
