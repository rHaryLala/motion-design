#!/usr/bin/env python3
"""Fabrique les petites vidéos d'essai de motion-core (demande ffmpeg).

Chaque image porte son numéro : huit bandes, claires pour 1 et sombres pour 0, le bit de poids fort à
gauche. Le coin haut gauche est rouge, pour reconnaître le sens. Un claquement retentit à une seconde.

`suivi.mp4` montre un carré qui traverse un décor immobile, puis à une seconde un tout autre plan.

`drone.mp4` montre la petite ombre d'un drone, qui se perd un moment dans celle d'un arbre ; `chemin.mp4`, le même sol
sans elle ; `fondu.mp4`, son début, qui sort du
noir ; `volet.mp4`, son début, où passe une barre noire.

`sol.mp4` survole un sol tacheté ; `ombre.mp4` y ajoute une ombre douce, et `objet.mp4` un damier opaque, tous deux
sur le chemin que donne `path`.

`tremble.mp4` est filmé par une main qui tremble, comme le dit `hand` ; un rond rouge est peint sur le décor. À l'image 75,
un tout autre plan. `tremble-telephone.mp4` est le même, tenu comme un téléphone.
"""
import math
import random
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates/motion-core/tests/videos"
W, H = 160, 96
FF = ["ffmpeg", "-v", "error", "-y"]


def picture(n, w=W, h=H):
    """Image n en RVB."""
    row = bytearray()
    for x in range(w):
        bit = 7 - x * 8 // w
        row += bytes([225] * 3 if n >> bit & 1 else [30] * 3)
    red = bytearray(row)
    red[: w // 8 * 3] = bytes([220, 20, 20]) * (w // 8)
    return bytes(red) * (h // 4) + bytes(row) * (h - h // 4)


def turned(n):
    """Image droite (96 x 160) couchée comme le fait un téléphone : un quart de tour à gauche."""
    w, h = H, W
    src = picture(n, w, h)
    out = bytearray(w * h * 3)
    for y in range(h):
        for x in range(w):
            # Redressée d'un quart de tour à droite, l'image retrouve (x, y).
            i, j = (w - 1 - x) * h + y, y * w + x
            out[i * 3 : i * 3 + 3] = src[j * 3 : j * 3 + 3]
    return bytes(out)


def cloth(w, h, seed):
    """Texture douce et sans répétition, en gris."""
    def dot(i, j):
        n = (i * 374761393 ^ j * 668265263 ^ seed * 69069) & 0xFFFFFFFF
        n = (n ^ n >> 13) * 1274126177 & 0xFFFFFFFF
        return (n ^ n >> 16 & 1023) % 1024 / 1023

    def one(x, y):
        i, j = int(x), int(y)
        u, v = ((t * t * (3 - 2 * t)) for t in (x - i, y - j))
        a, b = (dot(i, k) + (dot(i + 1, k) - dot(i, k)) * u for k in (j, j + 1))
        return a + (b - a) * v

    return [[int(255 * (one(x / 23, y / 23) * 0.6 + one(x / 7, y / 7) * 0.4)) for x in range(w)] for y in range(h)]


def walk(n):
    """Milieu du carré qui se promène, à l'image n."""
    return 50 + 2 * n, 68 + round(20 * math.sin(n / 10))


def stroll():
    """Un carré de 44 pixels traverse le décor ; à l'image 60, changement de plan."""
    w, h, side = 240, 136, 44
    back, other, tile = cloth(w, h, 1), cloth(w, h, 2), cloth(side, side, 3)
    for n in range(90):
        rows = [list(r) for r in (back if n < 60 else other)]
        if n < 60:
            cx, cy = walk(n)
            for y in range(side):
                rows[cy - side // 2 + y][cx - side // 2 : cx + side // 2] = tile[y]
        yield bytes(v for r in rows for v in r)


def raw(path, frames):
    path.write_bytes(b"".join(frames))


def click(path, secs=2.0, at=1.0, rate=48000):
    n, k = int(secs * rate), int(at * rate)
    pcm = b"".join(struct.pack("<hh", *([24000 if (i // 24) % 2 else -24000] * 2 if k <= i < k + 480 else [0, 0])) for i in range(n))
    head = struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(pcm), b"WAVE", b"fmt ", 16, 1, 2, rate, rate * 4, 4, 16, b"data", len(pcm))
    path.write_bytes(head + pcm)


def make(name, *args):
    subprocess.run([*FF, *map(str, args), OUT / name], check=True)
    print(f"{name}: {(OUT / name).stat().st_size} octets")


def path(n):
    """Milieu de l'ombre ou de l'objet à l'image `n`, en points."""
    return 120 + 22 * math.sin(n / 11), 68 + 12 * math.cos(n / 8)


def flight(what, count=60):
    """Un sol tacheté qui défile de deux points par image, avec ou sans ce qui passe dessus."""
    w, h = 240, 136
    rng = random.Random(7)
    grids = [(step, [[rng.random() for _ in range(80)] for _ in range(40)]) for step in (5, 13)]

    def spot(x, y):
        v = 0
        for (step, g), k in zip(grids, (70, 90)):
            a, b = x / step, y / step
            i, j, a, b = int(a), int(b), a % 1, b % 1
            v += k * ((g[j][i] * (1 - a) + g[j][i + 1] * a) * (1 - b) + (g[j + 1][i] * (1 - a) + g[j + 1][i + 1] * a) * b)
        return v + 45

    ground = [[spot(x, y) for x in range(w + 2 * count)] for y in range(h)]
    for n in range(count):
        cx, cy = path(n)
        out = bytearray()
        for y in range(h):
            for x in range(w):
                v = ground[y][x + 2 * n]
                dx, dy = x - cx, y - cy
                if what == "ombre":
                    v *= 1 - 0.5 * min(1, max(0, (21 - math.hypot(dx, dy * 1.3)) / 5))
                elif what == "objet" and abs(dx) < 19 and abs(dy) < 14:
                    v = 235 if (int(dx + 40) // 7 + int(dy + 40) // 7) % 2 else 20
                out.append(int(v + 0.5))
        yield bytes(out)


def shadow(n):
    """Milieu et taille de la petite ombre de `drone.mp4`, à l'image `n`."""
    return 250 + 26 * math.sin(n / 23), 150 + 14 * math.cos(n / 17), 1 - n / 400


def drone(small, count=150):
    """Un chemin vu d'un drone : sa petite ombre glisse sur le sol, et se perd un moment dans celle d'un arbre."""
    w, h, pace = 480, 270, 3
    rng = random.Random(11)
    grids = [(step, k, [[rng.random() for _ in range(w * 2 // step + 3)] for _ in range(h // step + 3)]) for step, k in ((5, 26), (17, 34))]

    def spot(x, y):
        v = 125
        for step, k, g in grids:
            i, j, a, b = x // step, y // step, x % step / step, y % step / step
            v += k * ((g[j][i] * (1 - a) + g[j][i + 1] * a) * (1 - b) + (g[j + 1][i] * (1 - a) + g[j + 1][i + 1] * a) * b)
        return v

    wide = w + pace * count
    ground = [[spot(x, y) for x in range(wide)] for y in range(h)]
    # Ce qui passe du soleil à travers l'arbre : un bord doux, un peu dentelé.
    tree = [[min(1, max(0, (abs(x - 505 - 9 * math.sin(y / 13)) - 48) / 12)) for x in range(wide)] for y in range(h)]
    for n in range(count):
        cx, cy, k = shadow(n)
        out = bytearray()
        for y in range(h):
            row, sun = ground[y][pace * n:pace * n + w], tree[y][pace * n:pace * n + w]
            if small and abs(y - cy) < 16:
                for x in range(int(cx) - 22, int(cx) + 23):
                    dx, dy = abs(x - cx) / k, abs(y - cy) / k
                    sun[x] *= 1 - min(1, max(0, (max(dx - 13, dy - 8, dx + dy - 17) - 2) / -4))
            out += bytes(int(v * (0.32 + 0.68 * s) + 0.5) for v, s in zip(row, sun))
        yield bytes(out)


def hand(n):
    """Place et angle d'une caméra qui avance vers la droite en tremblant."""
    x = 0.35 * n + 2.6 * math.sin(1.9 * n) + 1.7 * math.sin(0.83 * n + 1)
    return x, 2.2 * math.sin(1.3 * n + 2) + 1.5 * math.sin(2.3 * n), 0.012 * math.sin(1.1 * n + 0.5)


def shaky(count=90):
    w, h, dw, dh = 320, 180, 400, 220
    for n in range(count):
        if n in (0, 75):
            back = cloth(dw, dh, 5 if n else 4)
        x, y, r = hand(n)
        c, s = math.cos(r), math.sin(r)
        out = bytearray()
        for j in range(h):
            for i in range(w):
                u, v = i - w / 2 + 0.5, j - h / 2 + 0.5
                u, v = c * u - s * v + x + 185, s * u + c * v + y + dh / 2
                red = min(max(9.5 - math.hypot(u - 195, v - 100), 0), 1)
                a, b = int(u), int(v)
                fu, fv = u - a, v - b
                up = back[b][a] * (1 - fu) + back[b][a + 1] * fu
                down = back[b + 1][a] * (1 - fu) + back[b + 1][a + 1] * fu
                gray = up * (1 - fv) + down * fv
                out += bytes([int(gray + (230 - gray) * red), int(gray * (1 - red)), int(gray * (1 - red))])
        yield bytes(out)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        t = Path(tmp)
        raw(t / "v.rgb", [picture(i) for i in range(60)])
        raw(t / "tel.rgb", [turned(i) for i in range(40)])
        click(t / "s.wav")
        flat = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", 30, "-i", t / "v.rgb"]
        sound = ["-i", t / "s.wav"]
        bt709 = ["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]
        x264 = ["-c:v", "libx264", "-crf", 20, "-g", 24, "-bf", 3, "-pix_fmt", "yuv420p", *bt709]
        exact = ["-fflags", "+bitexact", "-flags", "+bitexact", "-map_metadata", "-1"]
        # Images B et liste de montage, index à la fin.
        make("images-b.mp4", *flat, *sound, *x264, "-c:a", "aac", "-b:a", "64k", *exact)
        make("fragments.mp4", *flat, *sound, *x264, "-c:a", "aac", "-b:a", "64k", "-movflags", "frag_keyframe+delay_moov+default_base_moof", *exact)
        make("ecran.mkv", *flat, *sound, *x264, "-c:a", "libopus", "-b:a", "48k", *exact)
        # Tenu droit, cadence irrégulière : le fichier est couché, avec une consigne de rotation.
        jitter = "settb=1/90000,setpts='(N+0.35*mod(N*7\\,3)/2)/20/TB'"
        make("couche.mp4", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", 20, "-i", t / "tel.rgb",
             "-vf", jitter + ",scale=out_color_matrix=bt709:out_range=tv", "-fps_mode", "passthrough", "-enc_time_base", "1:90000", "-c:v", "libx264", "-crf", 20, "-g", 20,
             "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-video_track_timescale", 90000, *exact)
        subprocess.run([*FF, "-display_rotation", "-90", "-i", OUT / "couche.mp4", "-c", "copy", *map(str, exact), OUT / "telephone.mp4"], check=True)
        (OUT / "couche.mp4").unlink()
        print("telephone.mp4:", (OUT / "telephone.mp4").stat().st_size, "octets")
        make("iphone.mov", *flat, *sound, "-c:v", "libx265", "-tag:v", "hvc1", "-crf", 22, "-pix_fmt", "yuv420p10le",
             "-x265-params", "log-level=error:keyint=24:open-gop=1:bframes=3", *bt709, "-c:a", "aac", "-b:a", "64k", *exact)
        # Un carré à suivre, à 60 images par seconde ; le même tenu comme un téléphone.
        raw(t / "suivi.gray", stroll())
        gray = ["-f", "rawvideo", "-pix_fmt", "gray", "-s", "240x136", "-r", 60, "-i", t / "suivi.gray"]
        slim = ["-c:v", "libx264", "-crf", 26, "-g", 30, "-pix_fmt", "yuv420p"]
        make("suivi.mp4", *gray, *slim, *exact)
        make("couche.mp4", *gray, "-vf", "transpose=2", *slim, *exact)
        subprocess.run([*FF, "-display_rotation", "-90", "-i", OUT / "couche.mp4", "-c", "copy", *map(str, exact), OUT / "suivi-telephone.mp4"], check=True)
        (OUT / "couche.mp4").unlink()
        # Une ombre et un objet à effacer, au-dessus d'un sol qui défile.
        for name in ("sol", "ombre", "objet"):
            raw(t / name, flight(name))
            make(f"{name}.mp4", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "240x136", "-r", 30, "-i", t / name, "-c:v", "libx264", "-preset", "slow",
                 "-crf", 22, "-pix_fmt", "yuv420p", *exact)
        # La petite ombre d'un drone sur un chemin, et le même chemin sans elle.
        for name in ("drone", "chemin"):
            raw(t / name, drone(name == "drone"))
            make(f"{name}.mp4", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "480x270", "-r", 30, "-i", t / name, "-c:v", "libx264", "-preset", "slow",
                 "-crf", 24, "-pix_fmt", "yuv420p", *exact)
        # Les deux premières secondes de `drone.mp4`, qui sortent du noir.
        make("fondu.mp4", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "480x270", "-r", 30, "-i", t / "drone", "-vf", "fade=in:0:16", "-frames:v", 58,
             "-c:v", "libx264", "-preset", "slow", "-crf", 24, "-pix_fmt", "yuv420p", *exact)
        # Sa première demi-seconde, où une barre noire recouvre peu à peu le sol que l'ombre vient de quitter.
        make("volet.mp4", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "480x270", "-r", 30, "-i", t / "drone", "-f", "lavfi", "-i", "color=black:s=70x270:r=30",
             "-lavfi", "[0][1]overlay=x='80+n*6'", "-frames:v", 14,
             "-c:v", "libx264", "-preset", "slow", "-crf", 24, "-pix_fmt", "yuv420p", *exact)
        # Une main qui tremble, puis la même tenue comme un téléphone.
        raw(t / "tremble", shaky())
        hand_held = ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "320x180", "-r", 30, "-i", t / "tremble"]
        tight = ["-c:v", "libx264", "-preset", "slow", "-crf", 24, "-pix_fmt", "yuv420p", "-colorspace", "bt709"]
        to709 = "scale=out_color_matrix=bt709:out_range=tv"
        make("tremble.mp4", *hand_held, "-vf", to709, *tight, *exact)
        make("couche.mp4", *hand_held, "-vf", "transpose=2," + to709, *tight, *exact)
        subprocess.run([*FF, "-display_rotation", "-90", "-i", OUT / "couche.mp4", "-c", "copy", *map(str, exact), OUT / "tremble-telephone.mp4"], check=True)
        (OUT / "couche.mp4").unlink()
        # Refusées, en nommant leur format.
        make("vp9.webm", *flat, "-frames:v", 2, "-c:v", "libvpx-vp9", "-crf", 50, "-b:v", 0, *exact)
        make("prores.mov", *flat, "-frames:v", 1, "-c:v", "prores_ks", "-profile:v", 0, *exact)


if __name__ == "__main__":
    sys.exit(main())
