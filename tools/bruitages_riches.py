#!/usr/bin/env python3
"""Enrichit les passages, les impacts et les graves du logiciel, en superposant plusieurs sons.

    python3 -I tools/bruitages_riches.py <dossier du SFX Kit> <dossier de bank-sfx> [début d'un nom...]

À lancer après tools/bruitages.py. Part toujours des sons d'origine du kit, jamais d'un son déjà enrichi. Écrit les
FLAC dans crates/motion-core/assets/sfx et corrige leur moment fort dans kit.rs. Il faut ffmpeg et numpy.

Sons ajoutés, tous CC0 1.0, tirés de https://huggingface.co/datasets/Jacob121294/bank-sfx :
  586 slam_01, OpenGameArt « 100 CC0 SFX » (rubberduck)      755 dark riser buildup, freesound.org/s/683667
  867 big stone door slamming shut, freesound.org/s/465807   1144 Impact SFX PS 043, freesound.org/s/812709
  1146 Impact SFX PS 084, freesound.org/s/812750             1231 Swinging staff whoosh 03, freesound.org/s/422495
  1238 Swinging staff whoosh 07, freesound.org/s/422499      1250 BASIC RISER ONE, freesound.org/s/806664
  1252 Cinematic Woosh SFX-011, freesound.org/s/648732       1299 Impact SFX PS 106, freesound.org/s/827565
  1304 Deep Metal Hit 2, freesound.org/s/636877              1686 Blanket Shaking, freesound.org/s/493283
  1687 Fabric Flap, freesound.org/s/389170
"""
import glob, os, re, subprocess, sys, zlib
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates/motion-core/assets/sfx")
KIT_RS = os.path.join(ROOT, "crates/motion-core/src/kit.rs")
SR = 48000
KIT = BANK = ""
rng = np.random.default_rng(7)


# --- Outils ---------------------------------------------------------------------------------------------------------

@lru_cache(None)
def load(src):
    path = os.path.join(BANK, f"{src:05d}.flac") if isinstance(src, int) else glob.glob(os.path.join(KIT, "sounds", "*", src + ".wav"))[0]
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "f32le", "-ac", "2", "-ar", str(SR), "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.float32).reshape(-1, 2).astype(np.float64)


def n(t):
    return int(round(t * SR))


def db(v):
    return 10 ** (v / 20)


def eq(x, gain):
    size = len(x) + n(0.05)
    return np.fft.irfft(np.fft.rfft(x, size, axis=0) * gain(np.fft.rfftfreq(size, 1 / SR))[:, None], size, axis=0)[: len(x)]


def hp(x, fc, o=2):
    return eq(x, lambda f: 1 / np.sqrt(1 + (fc / np.maximum(f, 1e-3)) ** (2 * o)))


def lp(x, fc, o=2):
    return eq(x, lambda f: 1 / np.sqrt(1 + (f / fc) ** (2 * o)))


def pitch(x, r):
    """Plus de 1 : plus aigu et plus court."""
    t = np.arange(0, len(x) - 1, r)
    return x if r == 1 else np.stack([np.interp(t, np.arange(len(x)), x[:, c]) for c in (0, 1)], 1)


def power(x, w):
    return np.convolve((x ** 2).mean(1), np.ones(w) / w, "same")


def unit(x):
    return x / (np.sqrt(power(x, min(n(0.02), len(x))).max()) + 1e-9)


def canvas(d):
    return np.zeros((n(d), 2))


def put(c, x, at, g=0.0):
    i = n(at)
    if i < 0:
        x, i = x[-i:], 0
    k = min(len(x), len(c) - i)
    if k > 0:
        c[i:i + k] += x[:k] * db(g)


def ends(x, a=0.002, b=0.03):
    x, i, j = x.copy(), min(n(a), len(x)), min(n(b), len(x))
    x[:i] *= np.linspace(0, 1, i)[:, None]
    x[-j:] *= (np.cos(np.linspace(0, np.pi, j))[:, None] + 1) / 2
    return x


def bump(d, h, up, down):
    """Monte jusqu'à h, puis retombe."""
    t = np.arange(n(d)) / SR
    return np.where(t < h, np.clip(t / h, 0, 1) ** up, np.exp(-np.maximum(t - h, 0) / down))[:, None]


def noise(k, tilt=-0.5):
    s = np.fft.rfft(rng.standard_normal((k, 2)), axis=0)
    return np.fft.irfft(s * (np.maximum(np.fft.rfftfreq(k, 1 / SR), 20) / 1000)[:, None] ** tilt, k, axis=0)


def sweep(x, at, wide):
    """Passe-bande dont le centre se déplace : at(t) en Hz, largeur en octaves."""
    size, hop = 2048, 512
    w = np.hanning(size + 1)[:-1]
    p = np.pad(x, ((size // 2, size), (0, 0)))
    f = np.maximum(np.fft.rfftfreq(size, 1 / SR), 1)
    out, total = np.zeros_like(p), np.zeros(len(p))
    for i in range(0, len(x) + size // 2, hop):
        s = p[i:i + size]
        if len(s) < size:
            break
        g = np.exp(-(np.log2(f / at(min(i, len(x)) / SR)) / wide) ** 2)
        out[i:i + size] += np.fft.irfft(np.fft.rfft(s * w[:, None], axis=0) * g[:, None], size, axis=0) * w[:, None]
        total[i:i + size] += w ** 2
    return (out / np.maximum(total, 0.1)[:, None])[size // 2:size // 2 + len(x)]


def cross(x, h, amount, speed):
    """Traverse de gauche à droite, au milieu à l'instant h."""
    a = (np.tanh((np.arange(len(x)) / SR - h) * speed) * amount + 1) * np.pi / 4
    m = x.mean(1)
    return np.stack([m * np.cos(a), m * np.sin(a)], 1) * 1.41 + (x - m[:, None]) * 0.8


def room(x, d, dark=5000, pre=0.012, low=180):
    t = np.arange(n(d * 1.6)) / SR
    ir = noise(len(t), 0) * np.exp(-6.9 * t / d)[:, None] * np.clip(t / 0.006, 0, 1)[:, None]
    mix = np.clip(t / d, 0, 1)[:, None]
    ir = hp(lp(ir, dark) * (1 - mix) + lp(ir, dark * 0.45) * mix, low)
    ir /= np.sqrt((ir ** 2).sum(0))
    size = len(x) + len(t)
    return np.concatenate([np.zeros((n(pre), 2)), np.fft.irfft(np.fft.rfft(x, size, axis=0) * np.fft.rfft(ir, size, axis=0), size, axis=0)])


def attack(x):
    """Instant où un choc atteint la moitié de sa force."""
    e = np.sqrt(power(x, 480))
    return int(np.argmax(e > e.max() * 0.5))


def drive(x, g):
    return np.tanh(x * g) / np.tanh(g)


def glide(d, f0, f1, fall, dec):
    t = np.arange(n(d)) / SR
    s = np.sin(2 * np.pi * np.cumsum(f1 + (f0 - f1) * np.exp(-t * fall)) / SR) * np.exp(-t / dec) * np.clip(t / 0.003, 0, 1)
    return np.stack([s, s], 1)


def force(x):
    """Force ressentie, comme sfx::loudness."""
    def g(f):
        z = np.exp(-2j * np.pi * f / SR)
        a = (1.53512485958697 - 2.69169618940638 * z + 1.19839281085285 * z * z) / (1 - 1.69065929318241 * z + 0.73248077421585 * z * z)
        return abs(a * (1 - 2 * z + z * z) / (1 - 1.99004745483398 * z + 0.99007225036621 * z * z))
    w = n(0.1)
    return -0.691 + 10 * np.log10(np.convolve((eq(np.pad(x, ((w, w), (0, 0))), g) ** 2).sum(1), np.ones(w) / w, "same").max())


def on_a_phone(x):
    """Ce que perd le son sur un petit haut-parleur, en décibels."""
    return force(hp(x, 300, 4)) - force(x)


def limit(x, top=-1.0):
    k = n(0.004)
    v = np.lib.stride_tricks.sliding_window_view(np.pad(abs(x).max(1), (k, k)), 2 * k + 1).max(1)
    w = np.hanning(2 * k + 3)[1:-1]
    return x * np.convolve(np.pad(np.minimum(1, db(top) / np.maximum(v, 1e-9)), (k, k), "edge"), w / w.sum(), "valid")[:, None]


# --- Couches --------------------------------------------------------------------------------------------------------

def lay(c, src, h, g, r=1.0, low=40, amount=None, speed=8, trim=None):
    """Pose un enregistrement, son moment le plus fort en h."""
    x = unit(hp(pitch(load(src), r), low, 3))
    k = int(power(x, 480).argmax())
    x = ends(x[: k + n(trim)] if trim else x, 0.004, min(0.25, len(x) / SR / 3))
    put(c, x if amount is None else cross(x, k / SR, amount, speed), h - k / SR, g)


def knock(c, src, h, g, r=1.0, low=40, dec=0.4, grit=0.0):
    """Pose un choc, coupé juste à son attaque, qui s'éteint sans saccade."""
    x = hp(pitch(load(src), r), low, 3)
    x = drive(unit(x), grit) if grit else x
    x = np.pad(x, ((n(0.008), 0), (0, 0)))
    e, w = np.concatenate([[0], np.cumsum((x ** 2).mean(1))]), n(0.006)
    i = np.arange(w, len(x) - w)
    k = int(i[(np.sqrt(np.maximum(e[i + w] - e[i], 0)) - np.sqrt(np.maximum(e[i] - e[i - w], 0))).argmax()])
    x = x[k - n(0.002):]
    x = unit(x * np.exp(-np.arange(len(x)) / SR / dec)[:, None])
    put(c, ends(x, 0.001, min(0.2, len(x) / SR / 3)), h - 0.002, g)


def air(c, h, d, speed, g, low=350, high=2800):
    f = lambda t: low * (high / low) ** min(t / h, 1) if t < h else low * 1.3 + (high - low * 1.3) * np.exp(-(t - h) / (h * 0.6))
    put(c, cross(unit(sweep(noise(n(d), -0.4), f, 0.9) * bump(d, h, 3.2, h * 0.34)), h, 0.8, speed), 0, g)


def body(c, h, d, g):
    put(c, unit(hp(lp(noise(n(d)), 190, 3), 45) * bump(d, h, 2.4, h * 0.45)), 0, g)


# Force du son : 0 doux, 1 moyen, 2 fort. Un son doux est plus sourd, avec moins de matière.
STEP = {"soft": 0, "medium": 1, "firm": 1, "hard": 2, "strong": 2}
DARK = (4200, 7500, None)


def tone(x, s, cut=DARK):
    return lp(x, cut[s], 1) if cut[s] else x


# --- Sons -----------------------------------------------------------------------------------------------------------

def whoosh(i, speed, how):
    s = STEP[how]
    h, d, turn, rev, more = {
        "fast": (0.14, 1.0, 11, 0.65, [(1231, -3, 1.0, 120, 0.7), (1687, -8, 1.2, 300, 0.5)]),
        "medium": (0.28, 1.6, 6, 1.0, [(1238, -5, 0.6, 90, 0.8), (1686, -9, 1.0, 300, 0.6), (1252, -6, 1.5, 120, None)]),
        "slow": (0.60, 2.6, 3, 1.5, [(1252, -2, 1.05, 70, None), (1231, -8, 0.4, 80, 0.8), (1686, -11, 0.8, 300, 0.6)]),
    }[speed]
    c = canvas(d)
    lay(c, i, h, 0, 1, 80, 0.6, turn)
    for src, g, r, low, amount in more:
        lay(c, src, h, g - (2 - s) * 1.5, r * (0.88 + 0.06 * s), low, amount, turn)
    air(c, h, d, turn, -9)
    body(c, h, d, -7 + s * 1.5)
    put(c, room(hp(c, 150), rev, 6500), 0, -10 - s * 0.5)
    return tone(c, s), h


def swish(i, how):
    s, h, c = STEP[how], 0.10, canvas(0.8)
    lay(c, i, h, 0, 1, 300, 0.5, 16)
    lay(c, 1238, h, -5 + s, 1.05 + 0.1 * s, 200, 0.7, 16)
    lay(c, 1231, h, -9 + s, 1.6, 300, 0.7, 16)
    air(c, h, 0.8, 16, -9, 500, 3600)
    body(c, h, 0.8, -10 + s * 1.5)
    put(c, room(hp(c, 150), 0.5, 6500), 0, -12)
    return tone(c, s), h


def zip_in(i, how):
    s, h, d = STEP[how], (0.30, 0.25, 0.20)[STEP[how]], 0.9
    c = canvas(d)
    lay(c, i, h, 0, 1, 80, 0.5, 10)
    rise = sweep(noise(n(h), -0.3), lambda t: 500 * 9 ** (t / h), 0.8) * (np.linspace(0, 1, n(h)) ** 2.6)[:, None]
    put(c, ends(cross(unit(rise), h * 0.7, 0.7, 9), 0.004, 0.012), 0, -5)
    lay(c, 1238, h - 0.02, -7, 1.5, 250, 0.6, 14)
    put(c, unit(lp(noise(n(h)), 170, 3) * (np.linspace(0, 1, n(h)) ** 3)[:, None]), 0, -11 + s)
    c[n(h + 0.03):] *= 0.35
    put(c, room(hp(c, 200), 0.5, 7000), 0, -12)
    return tone(c, s), h


def zip_out(i, how):
    s, d = STEP[how], 0.9
    c, h = canvas(d), 0.02
    lay(c, i, h, 0, 1, 80, 0.5, 10)
    knock(c, 1231, h, -5, 1.4, 250, 0.09)
    t = np.arange(n(0.35)) / SR
    put(c, cross(unit(sweep(noise(n(0.35), -0.3), lambda u: 4200 * 0.12 ** (u / 0.35), 0.8) * (np.clip(t / 0.008, 0, 1) * np.exp(-t / 0.08))[:, None]), 0.08, 0.8, 9), h - 0.008, -5)
    put(c, unit(lp(noise(n(0.3)), 190, 3) * np.exp(-np.arange(n(0.3)) / SR / 0.06)[:, None]), h - 0.005, -10 + s)
    put(c, room(hp(c, 200), 0.6, 7000), 0, -11)
    return tone(c, s), h


def suck(i, long, how):
    s = STEP[how]
    h = {"short": 0.42, "medium": 0.80, "long": 1.40}[long]
    u = np.linspace(0, 1, n(h))[:, None]
    x = canvas(h)
    metal = hp(room(hp(load(1304)[n(0.16):n(0.5)], 250), 1.2 + h, 8000), 250)[n(0.05):n(0.05 + h)][::-1]
    put(x, unit(metal * u ** 0.8), h - len(metal) / SR, -6 + s)
    lay(x, i, h - 0.03, -2, 1, 60)
    put(x, unit(lp(noise(n(h), -0.6), 170, 3) * u ** 3), 0, -8 + s)
    put(x, unit(sweep(noise(n(h), -0.3), lambda t: 400 * 14 ** (t / h), 0.9) * u ** 4), 0, -6)
    c = canvas(h + 0.25)
    put(c, ends(x, min(0.06, h / 6), 0.012), 0)
    put(c, room(hp(c, 250), 0.35, 5000), 0, -20)
    return tone(c, s, (4200, None, None)), h - 0.03


def chord(d, path, shape, shake):
    """Une nappe dont la hauteur suit path(q), en octaves au-dessus de 110 Hz."""
    q = np.arange(n(d)) / n(d)
    out = canvas(d)
    for j, m in enumerate((1, 1.004, 1.5, 2.003, 3.01)):
        turn = 2 * np.pi * np.cumsum(110 * m * 2 ** path(q)) / SR
        v = sum(np.sin(turn * z + j) / z for z in range(1, 7))
        out[:, j % 2] += v
        out[:, 1 - j % 2] += 0.45 * v
    beat = 1 - 0.45 * (0.5 + 0.5 * np.cos(2 * np.pi * np.cumsum(shake(q)) / SR))
    return unit(lp(out, 2600) * (shape(q) * beat)[:, None])


def riser(i, sec, how):
    s, h = STEP[how], float(sec)
    c, u = canvas(h + 0.7), np.linspace(0, 1, n(h))[:, None]
    lay(c, i, h - 0.02, 0, 1, 60)
    put(c, unit(sweep(noise(n(h), -0.3), lambda t: 250 * 28 ** (t / h), 0.8) * u ** 2.2), 0, -4)
    put(c, chord(h, lambda q: q ** 1.6, lambda q: q ** 2.6, lambda q: 3 + 13 * q * q), 0, -10 + s)
    put(c, unit(lp(noise(n(h), -0.6), 160, 3) * u ** 2), 0, -9 + s)
    lay(c, 755, h - 0.02, -9 + s * 1.5, 3.5 / max(h, 1.6), 45)
    c[n(h):] *= np.exp(-np.arange(len(c) - n(h)) / SR / 0.03)[:, None]
    put(c, room(hp(c, 150), 1.1, 6000), 0, -13)
    return tone(c, s, (4500, None, None)), h - 0.02


def faller(i, sec, how):
    s, long, h = STEP[how], float(sec), 0.02
    d = long + 0.4
    c, q = canvas(d), np.arange(n(long)) / n(long)
    off = np.exp(-q * 3.2) * (1 - q) ** 0.6 * np.clip(q * long / 0.012, 0, 1)
    lay(c, i, max(h, 0.04), 0, 1, 60)
    put(c, unit(sweep(noise(n(long), -0.3), lambda t: 5200 * 0.035 ** (t / long), 0.8) * off[:, None]), 0, -4)
    put(c, chord(long, lambda q: 1 - 1.6 * q ** 0.7, lambda q: np.exp(-q * 2.6) * (1 - q) * np.clip(q * long / 0.02, 0, 1), lambda q: 14 - 11 * q), 0, -10 + s)
    put(c, unit(lp(noise(n(long), -0.6), 160, 3) * off[:, None]), 0, -9 + s)
    put(c, room(hp(c, 150), 1.0, 5500), 0, -13)
    return tone(c, s, (4200, None, None)), h


def zoom(i, inside):
    if inside:
        h, d = 0.48, 1.1
        c, u = canvas(d), np.linspace(0, 1, n(h))[:, None]
        lay(c, i, h, 0, 1, 60)
        put(c, ends(unit(sweep(noise(n(h), -0.3), lambda t: 300 * 11 ** (t / h), 0.8) * u ** 2.6), 0.01, 0.012), 0, -4)
        put(c, unit(lp(noise(n(h)), 170, 3) * u ** 2.6), 0, -9)
    else:
        h, d = 0.03, 1.1
        t = np.arange(n(0.6)) / SR
        c, off = canvas(d), (np.clip(t / 0.015, 0, 1) * np.exp(-t / 0.13))[:, None]
        put(c, unit(hp(load(i), 60)), h - 0.01, 0)
        put(c, unit(sweep(noise(n(0.6), -0.3), lambda u: 3600 * 0.08 ** (u / 0.6), 0.8) * off), h - 0.015, -4)
        put(c, unit(lp(noise(n(0.6)), 180, 3) * off), h - 0.015, -9)
    put(c, room(hp(c, 150), 0.7, 6500), 0, -12)
    return c, h


def impact(i, size, how):
    """Attaque nette, matière, grave qui tombe, traîne. Un choc léger reste court et sec."""
    s, h = STEP[how], 0.01
    d, slow, sub, rev, tail = {
        "light": (0.45, 1.5, (210, 120, 30, 0.04, -9), 0.25, -19),
        "medium": (0.75, 1.15, (170, 80, 26, 0.09, -6), 0.45, -17),
        "heavy": (1.2, 0.9, (140, 56, 22, 0.18, -4), 0.8, -15),
        "deep": (1.9, 0.75, (120, 46, 22, 0.30, -3), 1.0, -14),
    }[size]
    big = size in ("heavy", "deep")
    c = canvas(d)
    knock(c, i, h, 0 if size != "deep" else -4, 1, 45, 0.25, 1.5 + 0.3 * s)
    if size == "deep":
        knock(c, "impact-heavy-hard", h, 0, 0.85, 45, 0.25, 2)
    knock(c, 586, h, -3.5 + 2.5 * s if big else -8 + 3.5 * s, slow, 300, 0.05 if not big else 0.12, 1.5 + 0.3 * s)
    knock(c, "click-clap-firm", h, -6.5 + 2.5 * s if big else -11 + 3.5 * s, slow * 1.05, 900, 0.04)
    if big:
        knock(c, 1144, h, -6 + s, 1, 45, 0.35, 1.5)
        knock(c, 1304, h, -11 + s, 1.7, 350, 0.35, 3)
    put(c, unit(glide(d - h, *sub[:4])), h, sub[4])
    put(c, room(hp(c, 250), rev, 8000, 0.015, 250), 0, tail)
    return tone(c, s, (3000, 8000, None)), h


def cinema(i, kind, size):
    big = size == "massive"
    x, h = unit(hp(load(i), 30)), 0.01
    x = x[max(0, attack(x) - n(h)):]
    d = max(4.0 if big else 2.6, len(x) / SR)
    crack, stuff = {
        "slam": (-3, [(867, -3, 0.8, 250, 0.18, 2), (586, -3, 0.55, 250, 0.18, 2), (1146, -4, 0.85, 40, 0.7, 1.5), (1304, -7, 1.4, 250, 0.9, 3)]),
        "drum": (-7, [("impact-medium-hard", -2, 0.6, 150, 0.25, 2.5), (586, -6, 0.5, 300, 0.1, 2), (1146, -5, 0.8, 40, 0.6, 1.5)]),
        "metal": (-5, [(1304, -1, 1.25, 200, 1.4, 3), (1304, -6, 2.1, 500, 0.9, 3), (586, -4, 0.7, 300, 0.12, 2)]),
        "thunder": (-6, [(867, -4, 0.6, 200, 0.4, 2), (1299, -3, 0.8, 120, 0.8, 2), (586, -6, 0.45, 250, 0.2, 2)]),
    }[kind]
    c = canvas(d)
    knock(c, "impact-heavy-hard", h, 0, 0.6 if big else 0.75, 40, 0.35, 2)
    put(c, ends(x[: n(d)], 0.001, 0.8), 0, -3)
    # Les médiums du son d'origine, presque effacés, remontés par saturation : il se reconnaît sur un téléphone.
    put(c, ends(unit(hp(drive(x, 4), 280))[: n(d)], 0.001, 0.8), 0, -9)
    for src, g, r, low, dec, grit in stuff:
        knock(c, src, h, g, r, low, dec if big else dec * 0.7, grit)
    knock(c, "click-clap-firm", h, crack, 0.6 if big else 0.75, 900, 0.05)
    put(c, unit(glide(d - h, 130, 36 if big else 44, 13, 0.75 if big else 0.45)), h, -3)
    put(c, room(hp(c, 250), 2.6 if big else 1.7, 8000, 0.02, 250), 0, -12)
    return c, h


def low(i, kind, how):
    """Un grave garde son caractère ; ses harmoniques le font entendre sur un petit haut-parleur."""
    x = unit(hp(load(i), 24))
    h = 0.012 if kind == "rumble" else max(0.012, attack(x) / SR)
    c = canvas(len(x) / SR + (0.5 if kind.startswith("boom") else 0.1))
    put(c, x, 0)
    put(c, unit(hp(drive(x, 5), 220)), 0, {"808": -8, "sub-drop": -9, "rumble": -9, "boom-hit": -7, "boom-drop": -8}[kind])
    if kind == "rumble":
        e = np.sqrt(power(x, n(0.08)))[:, None]
        put(c, unit(hp(lp(noise(len(x), -0.6), 900), 200) * e), 0, -11)
    else:
        s = STEP.get(how, 1)
        knock(c, "impact-heavy-hard", h, -7 + 1.5 * s, 0.9, 60, 0.12, 2)
        knock(c, "click-clap-firm", h, -15 + 2 * s, 0.7, 900, 0.03)
        if kind.startswith("boom"):
            knock(c, 1146, h, -9 + s, 0.9, 60, 0.4, 1.5)
            knock(c, 1304, h, -14 + s, 1.5, 300, 0.5, 3)
            put(c, room(hp(c, 250), 1.6, 6500, 0.02, 250), 0, -14)
    return c, h


RULES = [
    (r"whoosh-(\w+)-(\w+)", whoosh), (r"swish-(\w+)", swish), (r"zip-in-(\w+)", zip_in), (r"zip-out-(\w+)", zip_out),
    (r"reverse-whoosh-(\w+)-(\w+)", suck), (r"riser-(\d)s-(\w+)", riser), (r"faller-(\d)s-(\w+)", faller),
    (r"move-zoom-(in|out)", lambda i, way: zoom(i, way == "in")), (r"impact-(\w+)-(\w+)", impact),
    (r"cinematic-(\w+)-(\w+)", cinema), (r"bass-(808|rumble|sub-drop)-(\w+)", low), (r"(boom-hit|boom-drop)-(\w+)", low),
]


def make(i):
    global rng
    rng = np.random.default_rng(zlib.crc32(i.encode()))
    was = load(i)
    f, m = next((f, m) for p, f in RULES if (m := re.fullmatch(p, i)))
    x, h = f(i, *m.groups())
    x = hp(x, 26)
    # Même force que l'original, pour ne rien changer à l'équilibre des modèles.
    for _ in range(3):
        x = limit(x * db(force(was) - force(x)))
    e = np.sqrt(power(x, 480))
    x = ends(x[: min(len(x), int(np.where(e > e.max() * db(-52))[0][-1]) + n(0.06))], 0.001, 0.06)
    raw = (np.clip(x, -1, 1) * 32767).round().astype("<i2").tobytes()
    cmd = ["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", str(SR), "-ac", "2", "-i", "-", "-bitexact", "-compression_level", "12"]
    subprocess.run(cmd + [os.path.join(OUT, i + ".flac")], input=raw, check=True)
    top = e.argmax() / SR
    return i, round(h, 3), f"{i:30s} {len(was)/SR:5.2f} -> {len(x)/SR:5.2f} s, fort {h:.3f} (mesuré {top:.3f}), force {force(was):6.1f} -> {force(x):6.1f}, téléphone {on_a_phone(was):6.1f} -> {on_a_phone(x):6.1f}"


def start(kit, bank):
    global KIT, BANK
    KIT, BANK = kit, bank


def main(kit, bank, *only):
    text = open(KIT_RS, encoding="utf-8").read()
    ids = [i for i in re.findall(r'e!\("([a-z0-9-]+)"', text) if any(re.fullmatch(p, i) for p, _ in RULES)]
    ids = [i for i in ids if not only or i.startswith(only)]
    with ProcessPoolExecutor(3, initializer=start, initargs=(kit, bank)) as pool:
        for i, h, line in pool.map(make, ids):
            print(line)
            text, k = re.subn(rf'(e!\("{i}", "[^"]*", "[^"]*", )[\d.]+', rf"\g<1>{h}", text)
            assert k == 1, i
    open(KIT_RS, "w", encoding="utf-8").write(text)
    print(len(ids), "sons enrichis")


if __name__ == "__main__":
    main(*sys.argv[1:])
