"""Fabrique les trois listes de mots du correcteur, à partir de dictionnaires libres.

    python3 -I tools/dictionnaires.py <fr: dossier index.aff/.dic> <en: idem> <en-gb: idem> <mg: dossier des textes> <sortie>

Le français (Grammalecte, MPL 2.0) et l'anglais (SCOWL, américain et britannique) sont des dictionnaires Hunspell : toutes leurs formes sont
écrites, une par ligne. Le malgache vient de textes du domaine public (Baiboly de 1909, Déclaration universelle des droits
de l'homme) : un mot y compte s'il y est écrit plusieurs fois, et `tools/malgache.txt` ajoute les mots d'aujourd'hui.
Les listes sont triées ; chaque mot ne garde que ce qui change par rapport au précédent, puis tout est comprimé.
"""
import collections, html, json, pathlib, re, sys, zlib


def hunspell(folder):
    folder = pathlib.Path(folder)
    long, bad, rules = False, set(), collections.defaultdict(list)
    for line in (folder / "index.aff").read_text("utf-8").splitlines():
        f = line.split()
        if not f:
            continue
        if f[0] == "FLAG":
            long = f[1] == "long"
        elif f[0] in ("FORBIDDENWORD", "NEEDAFFIX", "ONLYINCOMPOUND"):
            bad.add((f[0], f[1]))
        elif f[0] in ("SFX", "PFX") and len(f) >= 5:
            add = f[3].split("/")[0]
            # L'élision (l'été, d'été) se lit en séparant les deux mots.
            if "'" in add and f[0] == "PFX":
                continue
            strip, add, cond = f[2].replace("0", ""), "" if add == "0" else add, f[4]
            test = re.compile(f"(?:{cond})$" if f[0] == "SFX" else f"^(?:{cond})")
            rules[f[1]].append((f[0], strip, add, test))
        elif f[0] in ("SFX", "PFX") and len(f) == 4 and f[3].isdigit():
            rules[f[1]].insert(0, f[2] == "Y")
    flag = {k: v for k, v in bad}
    words = set()

    def apply(w, group, kind):
        for r in group[1:]:
            k, strip, add, test = r
            if k != kind or not test.search(w):
                continue
            if kind == "SFX" and w.endswith(strip):
                yield w[: len(w) - len(strip)] + add
            elif kind == "PFX" and w.startswith(strip):
                yield add + w[len(strip) :]

    for line in (folder / "index.dic").read_text("utf-8").splitlines()[1:]:
        w, _, fl = line.split("\t")[0].split(" ")[0].partition("/")
        flags = [fl[i : i + 2] for i in range(0, len(fl), 2)] if long else list(fl)
        if flag.get("FORBIDDENWORD") in flags or flag.get("ONLYINCOMPOUND") in flags:
            continue
        if flag.get("NEEDAFFIX") not in flags:
            words.add(w)
        ends = [(x, rules[g][0]) for g in flags if rules.get(g) for x in apply(w, rules[g], "SFX")]
        words.update(x for x, _ in ends)
        for g in flags:
            if rules.get(g):
                words.update(apply(w, rules[g], "PFX"))
                if rules[g][0]:
                    for x, cross in ends:
                        if cross:
                            words.update(apply(x, rules[g], "PFX"))
    return words


def malagasy(folder, extra):
    folder, seen = pathlib.Path(folder), collections.Counter()
    for f in sorted(folder.glob("*.json")):
        for chapter in json.loads(f.read_text("utf-8")).values():
            for verse in chapter.values():
                seen.update(split(verse))
    for f in sorted(folder.glob("*.html")):
        text = html.unescape(re.sub(r"<[^>]+>", " ", re.sub(r"(?s)<(style|head).*?</\1>", " ", f.read_text("utf-8"))))
        # Un texte court et relu : chacun de ses mots compte.
        seen.update({w: 3 for w in split(text)})
    low = {w for w, n in seen.items() if w.islower() and n >= 2}
    names = {w for w, n in seen.items() if not w.islower() and w.lower() not in low and n >= 4}
    more = set(pathlib.Path(extra).read_text("utf-8").split())
    return low | names | more


def split(text):
    return re.findall(r"[^\W\d_]+", text.replace("’", "'"))


def keep(words):
    ok = re.compile(r"[^\W\d_]+$")
    out = set()
    for w in words:
        # Un mot composé se lit morceau par morceau.
        for part in re.split(r"[-'’.·]", w):
            if ok.match(part) and len(part) <= 28:
                out.add(part)
    return sorted(out, key=lambda w: w.encode())


def pack(words):
    out, last = bytearray(), b""
    for w in words:
        b = w.encode()
        n = 0
        while n < min(len(last), len(b)) and last[n] == b[n]:
            n += 1
        out += bytes([n, len(b) - n]) + b[n:]
        last = b
    return zlib.compress(bytes(out), 9)


fr, en, gb, mg, to = sys.argv[1:]
here = pathlib.Path(__file__).parent
for name, words in [("fr", hunspell(fr)), ("en", hunspell(en) | hunspell(gb)), ("mg", malagasy(mg, here / "malgache.txt"))]:
    words = keep(words)
    data = pack(words)
    (pathlib.Path(to) / f"{name}.bin").write_bytes(data)
    print(name, len(words), len(data))
