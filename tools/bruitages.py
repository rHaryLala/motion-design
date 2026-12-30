#!/usr/bin/env python3
"""Range les bruitages du SFX Kit (Wyzowl, CC0 1.0) dans le logiciel.

    python3 -I tools/bruitages.py <dossier du kit>

Kit : https://huggingface.co/datasets/wyzowl/sfx-kit. Les sons sont gardés tels quels, en FLAC 16 bits ; leurs noms
français sont donnés ici. Écrit crates/motion-core/assets/sfx/*.flac et crates/motion-core/src/kit.rs. Il faut ffmpeg.
« feu.flac » n'en vient pas : le kit n'a pas de bruit de feu, celui-ci a été calculé pour Hetsika.
"""
import hashlib, json, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates/motion-core/assets/sfx")

# Familles de l'onglet, et leurs rayons : (dossier du kit, titre français).
FAMILIES = [
    ("Passages", [("whooshes", "Souffles"), ("swishes-and-zips", "Gestes vifs"), ("swipes", "Doigt sur un écran"),
                  ("reverse-whooshes", "Aspirations"), ("risers-and-fallers", "Montées et descentes"),
                  ("bounce-spin-zoom", "Rebonds, tours et zooms")]),
    ("Impacts", [("impacts", "Chocs"), ("cinematic-hits", "Cinéma"), ("booms-and-bass", "Graves")]),
    ("Apparitions", [("pops", "Pops"), ("appear-and-vanish", "Apparaître, disparaître"), ("shape-changes", "Formes qui changent"),
                     ("shimmers", "Scintillements"), ("tones", "Notes")]),
    ("Écran et clavier", [("interface", "Boutons et clics"), ("keyboard", "Clavier"), ("notifications", "Notifications"), ("phone", "Téléphone")]),
    ("Logos et fête", [("logo-stings", "Signatures de logo"), ("celebration", "Fête")]),
    ("Objets", [("writing-and-drawing", "Écrire et dessiner"), ("foley", "Matières"), ("everyday-props", "Objets de tous les jours"),
                ("mechanical", "Mécanismes"), ("time", "Temps"), ("money", "Argent")]),
    ("Numérique", [("digital", "Technologie"), ("data", "Chiffres et graphiques")]),
]

SOFT = {"soft": "doux", "medium": "moyen", "hard": "fort", "strong": "fort", "firm": "net", "subtle": "discret", "clear": "clair"}
SOFTE = {"soft": "douce", "medium": "moyenne", "hard": "forte", "strong": "forte", "firm": "nette", "subtle": "discrète", "clear": "claire"}
LONG = {"long": "long", "medium": "moyen", "short": "court"}
LONGE = {"long": "longue", "medium": "moyenne", "short": "courte"}
SPEED = {"fast": "rapide", "medium": "moyen", "slow": "lent"}
STUFF = {"card": "Carton", "fabric": "Tissu", "glass": "Verre", "paper": "Papier", "plastic": "Plastique", "wood": "Bois"}

NAMES = {
    "move-bounce": "Rebond", "move-spin": "Tour sur soi", "move-spring": "Ressort", "move-zoom-in": "Zoom avant", "move-zoom-out": "Zoom arrière",
    "appear-burst": "Éclatement", "appear-dissolve": "Dissolution", "appear-flip-quick": "Carte retournée, vif",
    "appear-flip-slow": "Carte retournée, lent", "appear-materialise": "Matérialisation", "appear-poof": "Pouf",
    "transform-deflate": "Se dégonfle", "transform-empty": "Se vide", "transform-fill": "Se remplit", "transform-grow": "Grandit",
    "transform-inflate": "Se gonfle", "transform-morph": "Se transforme", "transform-shrink": "Rétrécit", "transform-stretch": "S'étire",
    "tone-ding-high": "Ding aigu", "tone-ding-low": "Ding grave", "tone-ding-mid": "Ding",
    "phone-keypad": "Numéro composé", "phone-ring-classic": "Sonnerie classique", "phone-ring-modern": "Sonnerie moderne",
    "phone-vibrate-hand": "Vibreur dans la main", "phone-vibrate-table": "Vibreur sur une table",
    "celebration-applause-big": "Grands applaudissements", "celebration-applause-small": "Petits applaudissements",
    "celebration-confetti": "Confettis", "celebration-fireworks": "Feu d'artifice", "celebration-popper": "Cotillon",
    "writing-eraser": "Gomme", "writing-highlighter": "Surligneur", "writing-scribble": "Gribouillis", "writing-wipe": "Tableau essuyé",
    "props-book-close": "Livre fermé", "props-box-open": "Carton ouvert", "props-doorbell": "Sonnette", "props-drip": "Gouttes d'eau",
    "props-page-turn": "Page tournée", "props-scissors": "Ciseaux", "props-shop-bell": "Clochette de magasin", "props-splash": "Plouf",
    "props-tape": "Ruban adhésif arraché", "props-zip": "Fermeture éclair",
    "time-alarm": "Réveil", "time-clock": "Horloge", "time-clock-fast": "Horloge rapide", "time-countdown": "Compte à rebours",
    "time-stopwatch": "Chronomètre", "time-timer": "Minuteur",
    "money-card-tap": "Paiement par carte", "money-coin-drop": "Pièce qui tombe", "money-coin-spin": "Pièce qui tourne",
    "money-coin-stack": "Pièces empilées", "money-coins-pour": "Pièces versées", "money-notes": "Billets comptés", "money-register": "Caisse",
    "digital-breach": "Intrusion", "digital-corrupt": "Fichier abîmé", "digital-decrypt": "Accès trouvé", "digital-denied": "Accès refusé",
    "digital-hacker": "Pirate au clavier", "digital-interference": "Interférences", "digital-power-down": "Extinction",
    "digital-power-up": "Allumage", "digital-radio": "Radio cherchée", "digital-scramble": "Brouillage", "digital-signal-drop": "Signal perdu",
    "digital-static": "Neige d'écran",
    "data-bar-grow": "Barre qui monte", "data-chart-reveal": "Graphique qui arrive", "data-number-land": "Chiffre posé",
    "data-progress-long": "Progression longue", "data-progress-short": "Progression courte", "data-tick": "Petit cran",
    "notification-failure-deflate": "Échec, ballon dégonflé", "notification-failure-fall": "Échec, chute", "notification-failure-knock": "Échec, toc",
    "notification-failure-low": "Échec, grave", "notification-failure-minor": "Échec, triste", "notification-failure-pluck": "Échec, corde",
    "notification-failure-thud": "Échec, choc sourd", "notification-failure-wobble": "Échec, tremblant",
    "notification-success-bubble": "Réussite, bulle", "notification-success-chime": "Réussite, carillon", "notification-success-clear": "Réussite claire",
    "notification-success-ding-ding": "Réussite, ding ding", "notification-success-fanfare": "Réussite, fanfare",
    "notification-success-flourish": "Réussite, envolée", "notification-success-pluck": "Réussite, corde", "notification-success-soft": "Réussite douce",
    "notification-success-sparkle": "Réussite, étincelle", "notification-success-warm": "Réussite chaleureuse",
}

# (motif, nom à partir de ses morceaux)
RULES = [
    (r"whoosh-(\w+)-(\w+)", lambda a, b: f"Souffle {SPEED[a]}, {SOFT[b]}"),
    (r"swish-(\w+)", lambda a: f"Coup de fouet {SOFT[a]}"),
    (r"zip-in-(\w+)", lambda a: f"Arrivée éclair {SOFTE[a]}"),
    (r"zip-out-(\w+)", lambda a: f"Départ éclair {SOFT[a]}"),
    (r"swipe-(\w+)-(\w+)", lambda a, b: f"Glissé {SPEED[a]}, {SOFT[b]}"),
    (r"reverse-whoosh-(\w+)-(\w+)", lambda a, b: f"Aspiration {LONGE[a]}, {SOFTE[b]}"),
    (r"riser-(\d)s-(\w+)", lambda a, b: f"Montée {a} s, {SOFTE[b]}"),
    (r"faller-(\d)s-(\w+)", lambda a, b: f"Descente {a} s, {SOFTE[b]}"),
    (r"impact-(\w+)-(\w+)", lambda a, b: "Choc " + {"deep": "profond", "heavy": "lourd", "light": "léger", "medium": "moyen"}[a]
        + ", " + {"soft": "amorti", "firm": "net", "hard": "dur"}[b]),
    (r"cinematic-(\w+)-(\w+)", lambda a, b: {"drum": "Tambour", "metal": "Métal", "slam": "Claque", "thunder": "Tonnerre"}[a]
        + " de cinéma" + {"big": "", "massive": ", énorme"}[b]),
    (r"bass-808-(\w+)", lambda a: f"Basse 808 {LONGE[a]}"),
    (r"bass-rumble-(\w+)", lambda a: f"Grondement {LONG[a]}"),
    (r"bass-sub-drop-(\w+)", lambda a: f"Chute grave {LONGE[a]}"),
    (r"boom-drop-(\w+)", lambda a: f"Boum qui descend, {SOFT[a]}"),
    (r"boom-hit-(\w+)", lambda a: f"Boum {SOFT[a]}"),
    (r"pop-(\w+)-(\w+)", lambda a, b: {"in": "Pop", "out": "Pop de départ", "bubble": "Bulle"}[b] + ", "
        + {"large": "grand", "medium": "moyen", "small": "petit"}[a] + (("ne" if a == "medium" else "e") if b == "bubble" else "")),
    (r"click-toggle-(on|off)-(\w+)", lambda a, b: f"Interrupteur {'allumé' if a == 'on' else 'éteint'}, {SOFT[b]}"),
    (r"click-(\w+)-(\w+)", lambda a, b: {"button": "Bouton", "clap": "Claquement de mains", "clip": "Clip", "hover": "Survol", "latch": "Loquet",
        "mouse": "Clic de souris", "rocker": "Bascule", "snap": "Claquement de doigts", "tap": "Doigt sur l'écran", "toggle": "Interrupteur"}[a]
        + ", " + (SOFTE if a == "rocker" else SOFT)[b]),
    (r"keyboard-typing-(\w+)-(\w+)", lambda a, b: f"Frappe {'rapide' if a == 'quick' else 'régulière'}, {LONGE[b]}"),
    (r"keyboard-(\w+)-(\w+)", lambda a, b: f"Touche {dict(letter='lettre', space='espace')[a]}, {SOFTE[b]}" if a != "return" else f"Touche Entrée, {SOFTE[b]}"),
    (r"writing-(\w+)-(draw|tick|write)", lambda a, b: {"chalk": "Craie", "marker": "Feutre", "pen": "Stylo", "pencil": "Crayon"}[a]
        + ", " + {"draw": "dessin", "tick": "coche", "write": "écriture"}[b]),
    (r"mechanical-(\w+)-(\w+)", lambda a, b: {"latch": "Loquet mécanique", "lock": "Serrure", "ratchet": "Cliquet", "shutter": "Appareil photo",
        "slider": "Glissière", "switch": "Gros interrupteur"}[a] + ", " + {"heavy": "lourd", "light": "léger"}[b]
        .replace("léger", "légère" if a in ("lock", "slider") else "léger") + ("e" if b == "heavy" and a in ("lock", "slider") else "")),
    (r"foley-(\w+)-(slide|touch)", lambda a, b: f"{STUFF[a]}, {'frotté' if b == 'slide' else 'touché'}"),
    (r"notification-(alert|attention|error)-(\w+)", lambda a, b: {"alert": "Alerte", "attention": "Attention", "error": "Erreur"}[a] + f", {SOFTE[b]}"),
    (r"notification-message-(in|out)-(\w+)", lambda a, b: f"Message {'reçu' if a == 'in' else 'envoyé'}, {SOFT[b]}"),
    (r"tone-step-(\d)", lambda a: f"Note {a} sur 5"),
    (r"shimmer-(\w+)-(\w+)", lambda a, b: f"Scintillement {LONG[a]}, " + {"bright": "clair", "soft": "doux", "sparkle": "pétillant"}[b]),
    (r"sting-(\w+)-(\w+)", lambda a, b: "Logo " + {"airy": "aérien", "bold": "affirmé", "bright": "lumineux", "minimal": "sobre",
        "playful": "joueur", "tech": "techno", "warm": "chaleureux"}[a] + f", {LONG[b]}"),
    (r"digital-(\w+)-(\w+)", lambda a, b: {"blip": "Bip", "glitch": "Glitch", "process": "Calcul en cours", "scan": "Balayage"}[a] + f", {SOFT[b]}"),
    (r"data-countup-(\w+)", lambda a: f"Compteur qui monte, {LONG[a]}"),
    (r"data-decrease-(\w+)", lambda a: f"Compteur qui descend, {LONG[a]}"),
]


def name(i):
    if i in NAMES:
        return NAMES[i]
    for pat, f in RULES:
        if m := re.fullmatch(pat, i):
            return f(*m.groups())
    sys.exit(f"pas de nom français pour {i}")


def main(kit):
    sounds = json.load(open(os.path.join(kit, "sounds.json"), encoding="utf-8"))["sounds"]
    by = {}
    for s in sounds:
        assert re.fullmatch(r"[a-z0-9-]+", s["id"]) and re.fullmatch(r"[a-z-]+", s["category"])
        by.setdefault(s["category"], []).append(s)
    os.makedirs(OUT, exist_ok=True)

    def pack(s):
        src = os.path.join(kit, "sounds", s["category"], s["id"] + ".wav")
        assert hashlib.sha256(open(src, "rb").read()).hexdigest() == s["sha256"], src
        cmd = ["ffmpeg", "-v", "error", "-y", "-i", src, "-map_metadata", "-1", "-bitexact", "-sample_fmt", "s16", "-compression_level", "12"]
        subprocess.run(cmd + [os.path.join(OUT, s["id"] + ".flac")], check=True)

    with ThreadPoolExecutor(4) as pool:
        list(pool.map(pack, sounds))

    rows, families, names = [], [], set()
    for family, shelves in FAMILIES:
        titles = []
        for folder, title in shelves:
            titles.append(title)
            for s in by.pop(folder):
                n = name(s["id"])
                assert n not in names, n
                names.add(n)
                words = " ".join(dict.fromkeys(s["tags"]))
                assert '"' not in n + words
                rows.append((s["id"], n, title, s["sync"]["at"], words))
        if family == "Passages":
            titles.append("Feu")
            rows.append(("feu", "Feu", "Feu", 0.55, "fire flame burn flamme brûle"))
        families.append((family, titles))
    assert not by, by.keys()
    with open(os.path.join(ROOT, "crates/motion-core/src/kit.rs"), "w", encoding="utf-8") as f:
        f.write("//! Liste des bruitages du logiciel. Écrite par tools/bruitages.py : ne pas modifier à la main.\n\nuse crate::sfx::Entry;\n\n")
        f.write("macro_rules! e {\n    ($id:literal, $name:literal, $group:literal, $hit:literal, $words:literal) => {\n")
        f.write('        Entry { id: $id, name: $name, group: $group, hit: $hit, words: $words, bytes: include_bytes!(concat!("../assets/sfx/", $id, ".flac")) }\n    };\n}\n\n')
        f.write("/// Familles de l'onglet « Sons », et les rayons de chacune.\n")
        f.write(f"pub const FAMILIES: [(&str, &[&str]); {len(families)}] = [\n")
        for n, t in families:
            f.write(f"    ({json.dumps(n, ensure_ascii=False)}, &{json.dumps(t, ensure_ascii=False)}),\n")
        f.write(f"];\n\npub static KIT: [Entry; {len(rows)}] = [\n")
        for i, n, g, hit, w in rows:
            f.write(f'    e!("{i}", "{n}", "{g}", {float(hit)}, "{w}"),\n')
        f.write("];\n")


main(sys.argv[1])
