"""Fabrique les objets détourés fournis avec les templates (micro, mégaphone, trophée…).

Chaque objet est décrit par des volumes simples et éclairé comme en studio, puis enregistré
en niveaux de gris avec transparence. Aucune image extérieure n'est utilisée.

    python3 tools/objects.py crates/motion-core/assets/objects [nom...]
"""
import sys
import numpy as np
from PIL import Image

F = np.float32


def norm(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)


def rot(rx=0, ry=0, rz=0):
    rx, ry, rz = np.radians([rx, ry, rz])
    cx, sx, cy, sy, cz, sz = np.cos(rx), np.sin(rx), np.cos(ry), np.sin(ry), np.cos(rz), np.sin(rz)
    X = np.array([[1, 0, 0], [0, cx, -sx], [0, sx, cx]])
    Y = np.array([[cy, 0, sy], [0, 1, 0], [-sy, 0, cy]])
    Z = np.array([[cz, -sz, 0], [sz, cz, 0], [0, 0, 1]])
    return (Z @ X @ Y).astype(F)


class Lathe:
    """Volume tourné : distance à un profil fermé (rayon, hauteur), précalculée sur une grille."""

    N = 700

    def __init__(self, pts, size=2.2):
        self.size = size
        r = np.linspace(-0.1, size, self.N)
        y = np.linspace(-size, size, self.N * 2)
        R, Y = np.meshgrid(r, y)
        d = np.full(R.shape, 1e9)
        inside = np.zeros(R.shape, bool)
        p = np.array(pts, float)
        for a, b in zip(p, np.roll(p, -1, 0)):
            e = b - a
            w = np.stack([R - a[0], Y - a[1]], -1)
            h = np.clip((w @ e) / max(e @ e, 1e-12), 0, 1)
            d = np.minimum(d, np.hypot(w[..., 0] - e[0] * h, w[..., 1] - e[1] * h))
            c = (a[1] > Y) != (b[1] > Y)
            with np.errstate(divide="ignore", invalid="ignore"):
                x = (b[0] - a[0]) * (Y - a[1]) / (b[1] - a[1]) + a[0]
            inside ^= c & (R < x)
        # L'axe n'est pas une surface.
        self.g = np.where(inside, -d, d).astype(F)

    def __call__(self, p, r=0.0):
        q = np.hypot(p[:, 0], p[:, 2])
        u = np.clip((q + 0.1) / (self.size + 0.1) * (self.N - 1), 0, self.N - 1.001)
        v = np.clip((p[:, 1] + self.size) / (2 * self.size) * (2 * self.N - 1), 0, 2 * self.N - 1.001)
        i, j = u.astype(int), v.astype(int)
        a, b = u - i, v - j
        g = self.g
        return (g[j, i] * (1 - a) + g[j, i + 1] * a) * (1 - b) + (g[j + 1, i] * (1 - a) + g[j + 1, i + 1] * a) * b - r


def smooth_curve(pts, n=8):
    """Arrondit une ligne brisée ouverte (Catmull-Rom)."""
    p = np.array([pts[0]] + list(pts) + [pts[-1]], float)
    out = []
    for i in range(1, len(p) - 2):
        for t in np.linspace(0, 1, n, endpoint=False):
            a, b, c, d = p[i - 1 : i + 3]
            out.append(0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t**2 + (3 * b - a - 3 * c + d) * t**3))
    return out + [p[-2]]


def solid(pts, n=8):
    """Profil plein : courbe du haut vers le bas, refermée sur l'axe."""
    c = smooth_curve(pts, n)
    return [(-0.05, c[0][1])] + [tuple(q) for q in c] + [(-0.05, c[-1][1])]


def shell(pts, th, n=8):
    """Profil creux d'épaisseur `th` : la courbe puis son double vers l'intérieur."""
    c = np.array(smooth_curve(pts, n))
    t = np.gradient(c, axis=0)
    t /= np.maximum(np.linalg.norm(t, axis=1, keepdims=True), 1e-9)
    k = np.stack([-t[:, 1], t[:, 0]], 1) * th
    if (c + k)[:, 0].mean() > c[:, 0].mean():
        k = -k
    return [tuple(q) for q in c] + [tuple(q) for q in (c + k)[::-1]]


def ball(p, c, r):
    return np.linalg.norm(p - np.array(c, F), axis=1) - r


def box(p, c, b, r):
    q = np.abs(p - np.array(c, F)) - (np.array(b, F) - r)
    return np.linalg.norm(np.maximum(q, 0), axis=1) + np.minimum(q.max(1), 0) - r


def torus(p, c, R, r, axis=2):
    q = p - np.array(c, F)
    o = [i for i in range(3) if i != axis]
    return np.hypot(np.hypot(q[:, o[0]], q[:, o[1]]) - R, q[:, axis]) - r


def disc(p, c, r, h, e, axis=0):
    """Cylindre à bords arrondis."""
    q = p - np.array(c, F)
    o = [i for i in range(3) if i != axis]
    a = np.hypot(q[:, o[0]], q[:, o[1]]) - r + e
    b = np.abs(q[:, axis]) - h + e
    return np.minimum(np.maximum(a, b), 0) + np.hypot(np.maximum(a, 0), np.maximum(b, 0)) - e


def segment(p, a, b, r):
    a, b = np.array(a, F), np.array(b, F)
    h = np.clip((p - a) @ (b - a) / ((b - a) @ (b - a)), 0, 1)[:, None]
    return np.linalg.norm(p - a - h * (b - a), axis=1) - r


# Chaque objet renvoie une liste (distance, clarté, brillance).


def micro():
    body = Lathe(solid([(0.30, 0.30), (0.29, 0.0), (0.24, -0.9), (0.21, -1.5), (0.16, -1.55)], 6))
    collar = Lathe([(-0.05, 0.42), (0.40, 0.42), (0.43, 0.38), (0.43, 0.28), (0.36, 0.22), (-0.05, 0.22)])

    def f(p):
        c = np.array([0, 0.92, 0], F)
        q = p - c
        r = np.linalg.norm(q * np.array([1, 0.92, 1], F), axis=1)
        lat = np.arctan2(q[:, 1], np.hypot(q[:, 0], q[:, 2]))
        lon = np.arctan2(q[:, 0], q[:, 2])
        # Grille métallique : mailles croisées en relief.
        net = np.abs(np.sin(lat * 26 + lon * 13)) * np.abs(np.sin(lat * 26 - lon * 13))
        head = r - 0.56 + 0.022 * net
        band = torus(p, (0, 0.92, 0), 0.555, 0.035, 1)
        flag = box(p, (0, -0.28, 0), (0.44, 0.34, 0.44), 0.05)
        return [(head * 0.7, 0.62, 0.8), (band, 0.85, 1), (collar(p), 0.8, 1), (body(p), 0.10, 0.7), (flag, 0.93, 0.15)]

    return f, rot(10, 32, 24), 1.75, (0, 0.05)


def megaphone():
    horn = Lathe(shell([(1.05, 1.0), (0.98, 0.93), (0.72, 0.62), (0.5, 0.25), (0.36, -0.2), (0.32, -0.45)], 0.05))
    rim = lambda p: torus(p, (0, 1.0, 0), 1.03, 0.06, 1)
    back = Lathe(solid([(0.34, -0.40), (0.40, -0.46), (0.42, -0.9), (0.36, -1.08), (0.2, -1.12)], 6))
    plug = Lathe(solid([(0.16, 0.45), (0.2, 0.3), (0.22, -0.2), (0.2, -0.5)], 6))

    def f(p):
        grip = box(p, (0, -0.72, 0.72), (0.12, 0.17, 0.42), 0.08)
        trig = box(p, (0, -0.5, 0.52), (0.05, 0.06, 0.16), 0.03)
        return [(horn(p) * 0.8, 0.9, 0.35), (rim(p), 0.35, 0.6), (back(p), 0.16, 0.6), (plug(p), 0.3, 0.5), (grip, 0.13, 0.5), (trig, 0.7, 0.8)]

    # L'axe du pavillon pointe vers la droite et un peu vers nous.
    return f, rot(0, 0, -72) @ rot(0, 90, 0) @ rot(-32, 0, 0), 1.8, (0.22, -0.12)


def trophee():
    cup = Lathe(shell([(0.86, 1.2), (0.84, 1.12), (0.82, 0.8), (0.72, 0.4), (0.46, 0.05), (0.16, -0.12)], 0.05))
    foot = Lathe(solid([(0.18, -0.05), (0.13, -0.25), (0.17, -0.36), (0.11, -0.46), (0.14, -0.62), (0.40, -0.78), (0.44, -0.84)], 6))
    lip = lambda p: torus(p, (0, 1.2, 0), 0.84, 0.045, 1)

    def f(p):
        q = p * np.array([1, 1, 1], F)
        s = np.abs(q[:, 0])
        m = np.stack([s, q[:, 1], q[:, 2]], 1)
        ear = np.hypot(np.hypot((m[:, 0] - 0.86) * 0.95, (m[:, 1] - 0.68) * 0.8) - 0.34, m[:, 2]) - 0.055
        ear = np.maximum(ear, 0.70 - s)
        base = disc(p, (0, -0.95, 0), 0.52, 0.10, 0.03, 1)
        block = box(p, (0, -1.25, 0), (0.55, 0.22, 0.55), 0.04)
        plate = box(p, (0, -1.25, 0.55), (0.32, 0.11, 0.02), 0.01)
        return [(cup(p) * 0.85, 0.78, 1), (lip(p), 0.9, 1), (foot(p) * 0.85, 0.78, 1), (ear * 0.8, 0.78, 1), (base, 0.7, 0.9), (block, 0.09, 0.6), (plate, 0.85, 0.8)]

    return f, rot(12, -28, 0), 1.72, (0, -0.10)


def ampoule():
    glass = Lathe(solid([(0.02, 1.25), (0.38, 1.18), (0.72, 0.88), (0.82, 0.5), (0.68, 0.1), (0.44, -0.25), (0.34, -0.5), (0.33, -0.62)], 8))
    tip = Lathe(solid([(0.30, -1.10), (0.24, -1.22), (0.12, -1.30), (0.04, -1.31)], 6))

    def f(p):
        a = np.arctan2(p[:, 0], p[:, 2]) / (2 * np.pi)
        th = (p[:, 1] / 0.145 + a) % 1 - 0.5
        screw = np.maximum(np.hypot(p[:, 0], p[:, 2]) - 0.335 - 0.035 * np.cos(th * 2 * np.pi), np.abs(p[:, 1] + 0.86) - 0.28)
        ring = torus(p, (0, -0.6, 0), 0.33, 0.04, 1)
        return [(glass(p), 0.97, 0.9), (screw * 0.6, 0.55, 1), (ring, 0.6, 1), (tip(p), 0.12, 0.6)]

    return f, rot(8, 0, 20), 1.62, (0, 0)


def fusee():
    hull = Lathe(solid([(0.02, 1.5), (0.17, 1.22), (0.36, 0.75), (0.44, 0.2), (0.40, -0.4), (0.28, -0.85), (0.24, -0.9)], 8))
    nose = Lathe(solid([(0.02, 1.53), (0.18, 1.23), (0.31, 0.93), (0.3, 0.9)], 8))
    jet = Lathe(shell([(0.20, -0.85), (0.22, -0.98), (0.30, -1.14)], 0.04))

    def f(p):
        fins = np.full(len(p), 9.0, F)
        for a in (20, 140, 260):
            q = p @ rot(0, a, 0).T
            x, y = q[:, 0], q[:, 1]
            # Aileron : un parallélogramme mince au bord courbe.
            d = np.maximum.reduce([x - 0.82, 0.25 - x, (y + 0.28) + (x - 0.4) * 1.15, -(y + 1.0) - (x - 0.4) * 0.62])
            fins = np.minimum(fins, np.maximum(d * 0.6, np.abs(q[:, 2]) - 0.035) - 0.012)
        w = p @ rot(0, -8, 0).T
        ring = torus(w, (0, 0.42, 0.42), 0.17, 0.045, 2)
        pane = disc(w, (0, 0.42, 0.40), 0.15, 0.05, 0.02, 2)
        band = np.maximum(np.abs(hull(p)) - 0.012, np.abs(p[:, 1] + 0.32) - 0.05)
        return [(hull(p), 0.93, 0.5), (nose(p), 0.10, 0.7), (jet(p), 0.3, 0.8), (fins, 0.12, 0.6), (ring, 0.6, 1), (pane, 0.05, 1), (band, 0.15, 0.6)]

    return f, rot(0, 0, -26) @ rot(8, 0, 0), 1.72, (0, 0.05)


def casque():
    def f(p):
        # Arceau : un tore aplati, dont on ne garde que la moitié haute.
        q = p - np.array([0, 0.12, 0], F)
        rr = np.hypot(q[:, 0], q[:, 1] * 0.92)
        band = np.hypot(np.maximum(np.abs(rr - 0.98) - 0.02, 0), np.maximum(np.abs(q[:, 2]) - 0.14, 0)) - 0.05
        band = np.maximum(band, -(q[:, 1] + 0.05))
        pad = np.hypot(np.maximum(np.abs(rr - 0.89) - 0.02, 0), np.maximum(np.abs(q[:, 2]) - 0.10, 0)) - 0.06
        pad = np.maximum(pad, -(q[:, 1] - 0.45))
        m = np.stack([np.abs(p[:, 0]), p[:, 1], p[:, 2]], 1)
        arm = segment(m, (1.03, 0.1, 0), (1.03, -0.3, 0), 0.055)
        t = m @ rot(0, 0, 8).T
        cup = disc(t, (0.98, -0.62, 0), 0.50, 0.13, 0.08, 0)
        ring = torus(t, (1.12, -0.62, 0), 0.30, 0.02, 0)
        foam = disc(t, (0.78, -0.62, 0), 0.47, 0.13, 0.12, 0)
        return [(band * 0.9, 0.14, 0.7), (pad * 0.9, 0.3, 0.1), (arm, 0.75, 1), (cup, 0.92, 0.5), (ring, 0.4, 1), (foam, 0.12, 0.1)]

    return f, rot(6, 40, 0), 1.6, (0, 0.03)


OBJECTS = dict(micro=micro, megaphone=megaphone, trophee=trophee, ampoule=ampoule, fusee=fusee, casque=casque)


def scene(f, p):
    parts = f(p)
    d = np.stack([q[0] for q in parts], 1)
    i = d.argmin(1)
    return d[np.arange(len(p)), i].astype(F), i, parts


def shade(name, W=900, H=1125, ss=2):
    f, m, extent, (ox, oy) = OBJECTS[name]()
    w, h = W * ss, H * ss
    x = (np.arange(w) + 0.5) / w * 2 - 1
    y = 1 - (np.arange(h) + 0.5) / h * 2
    X, Y = np.meshgrid(x * extent * W / H, y * extent)
    o = np.stack([X.ravel() + ox, Y.ravel() + oy, np.full(X.size, 0.0)], 1).astype(F)
    eye = np.array([ox, oy, 9.0], F)
    d = norm(o - eye).astype(F)
    # Repère de l'objet.
    to = lambda v: v @ m
    eo, do = to(eye[None]), to(d)
    t = np.full(len(d), 6.0, F)
    live = np.arange(len(d))
    hit = np.zeros(len(d), bool)
    for _ in range(110):
        p = eo + do[live] * t[live, None]
        s, _, _ = scene(f, p)
        near = s < 0.0008
        hit[live[near]] = True
        t[live] += np.where(near, 0, s * 0.9)
        live = live[~near & (t[live] < 12.5)]
        if len(live) == 0:
            break
    idx = np.flatnonzero(hit)
    p = eo + do[idx] * t[idx, None]
    e = 0.0015
    n = np.stack([scene(f, p + np.eye(3, dtype=F)[k] * e)[0] - scene(f, p - np.eye(3, dtype=F)[k] * e)[0] for k in range(3)], 1)
    n = norm(n)
    _, part, parts = scene(f, p)
    tone = np.array([q[1] for q in parts])[part]
    gloss = np.array([q[2] for q in parts])[part]
    ao = np.ones(len(p))
    for k in range(1, 6):
        r = 0.07 * k
        ao -= np.clip(r - scene(f, p + n * r)[0], 0, None) * 0.62 / (1.5 ** (k - 1)) * 2.4
    ao = np.clip(ao, 0.12, 1)

    def light(v):
        return norm(to(np.array([v], F)))[0]

    key, rim, fill = light([-0.75, 0.8, 0.75]), light([0.95, 0.25, -0.15]), light([0.35, -0.25, 1.0])
    # Ombre portée douce de la lumière principale.
    sh = np.ones(len(p))
    s = np.full(len(p), 0.03)
    for _ in range(28):
        q = scene(f, p + n * 0.01 + key * s[:, None])[0]
        sh = np.minimum(sh, np.clip(9 * q / s, 0, 1))
        s += np.clip(q, 0.02, 0.18)
    dif = lambda l: np.clip(n @ l, 0, 1)
    view = -do[idx]
    spec = lambda l, k: np.clip(np.sum(n * norm(l + view), 1), 0, 1) ** k
    fres = (1 - np.clip(np.sum(n * view, 1), 0, 1)) ** 3
    # Grande boîte à lumière reflétée par les parties brillantes.
    refl = view * -1 + 2 * np.sum(n * view, 1, keepdims=True) * n
    refl = refl @ m.T
    soft = np.exp(-(((refl[:, 0] + 0.55) / 0.22) ** 2)) * np.clip(refl[:, 1] * 0.5 + 0.9, 0, 1)
    strip = np.exp(-(((refl[:, 0] - 0.78) / 0.10) ** 2))
    lum = tone * (0.16 * ao + 0.95 * dif(key) * sh + 0.30 * dif(rim) + 0.22 * dif(fill) * ao)
    lum += gloss * (0.55 * spec(key, 40) * sh + 0.42 * soft * ao + 0.45 * strip * ao + 0.35 * fres * ao)
    lum = 1 - np.exp(-1.45 * lum)
    lum = np.clip((lum - 0.02) * 1.08, 0, 1) ** 0.95
    img = np.zeros(len(d))
    img[idx] = lum
    a = hit.astype(float)
    down = lambda v: v.reshape(H, ss, W, ss).mean((1, 3))
    A, L = down(a), down(img)
    L = np.where(A > 0, L / np.maximum(A, 1e-6), 0)
    return Image.fromarray(np.stack([(L * 255).round(), (A * 255).round()], -1).astype(np.uint8), "LA")


if __name__ == "__main__":
    out = sys.argv[1]
    for name in sys.argv[2:] or OBJECTS:
        im = shade(name)
        im = im.crop(im.getchannel("A").getbbox())
        im.save(f"{out}/{name}.png", optimize=True)
        print(name, im.size)
