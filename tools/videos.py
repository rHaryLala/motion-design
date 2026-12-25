#!/usr/bin/env python3
"""Fabrique les petites vidéos d'essai de motion-core (demande ffmpeg).

Chaque image porte son numéro : huit bandes, claires pour 1 et sombres pour 0, le bit de poids fort à
gauche. Le coin haut gauche est rouge, pour reconnaître le sens. Un claquement retentit à une seconde.
"""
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
        # Refusées, en nommant leur format.
        make("vp9.webm", *flat, "-frames:v", 2, "-c:v", "libvpx-vp9", "-crf", 50, "-b:v", 0, *exact)
        make("prores.mov", *flat, "-frames:v", 1, "-c:v", "prores_ks", "-profile:v", 0, *exact)


if __name__ == "__main__":
    sys.exit(main())
