#!/usr/bin/env python3
"""Prépare le moteur d'écoute livré dans le logiciel (crates/motion-voice/pieces).

L'original est « Parakeet TDT 0.6b v3 » de NVIDIA, réentraîné par moondream (« Parakeet Ultra ») et exporté par Olicorne :
https://huggingface.co/Olicorne/parakeet-tdt-0.6b-v3-ultra-onnx (CC BY 4.0). Il faut fp32/encoder-model.onnx et ses deux
fichiers de poids, int8/decoder_joint-model.int8.onnx et vocab.txt, dans un même dossier.

    python3 -m venv env && env/bin/pip install onnx numpy
    env/bin/python -I tools/voix.py dossier crates/motion-voice/pieces [--essai dossier]

Ce qui change par rapport à l'original :
- les grandes matrices sont arrondies à un pas de 0,35 fois leur valeur moyenne, colonne par colonne, et tiennent sur 7 bits :
  un processeur ancien les multiplie sans déborder ;
- les convolutions 1 x 1 deviennent des produits de matrices ;
- le décodeur ne garde que les sorties utiles.

Fichiers produits : le premier commence par « MDVOIX01 », le nombre de morceaux, la taille de chacun une fois ouvert, puis les
tailles du graphe de l'encodeur, de celui du décodeur, du vocabulaire, des poids de l'encodeur et de ceux du décodeur. Chaque
morceau est compressé à part. `--essai` écrit aussi les deux réseaux au format ONNX, pour les mesurer.
"""
import os
import struct
import sys
import zlib
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import onnx
from onnx import TensorProto, external_data_helper, helper, numpy_helper

STEP = 0.35
MOST = 63
PIECE = 47 << 20
BIG = 100_000


def shrink(a):
    """Matrice (entrées, sorties) sur 7 bits, et une échelle par sortie."""
    s = np.sqrt((a * a).mean(axis=0)) * STEP
    s = np.maximum(np.maximum(s, np.abs(a).max(axis=0) / MOST), 1e-12).astype(np.float32)
    return np.round(a / s).astype(np.int8), s


def encoder(path):
    m = onnx.load(path)
    g = m.graph
    init = {i.name: i for i in g.initializer}
    nodes, seen, quant = [], set(), {}
    zero = numpy_helper.from_array(np.int8(0), "voix/zero")
    extra = [zero]

    def small(name, a):
        q, s = shrink(a)
        extra.append(numpy_helper.from_array(np.ascontiguousarray(q), name + "/q"))
        extra.append(numpy_helper.from_array(s, name + "/s"))
        seen.add(name)

    def product(x, w, out, tag):
        """x · w, avec x mesuré et arrondi au moment du calcul. Une même entrée n'est arrondie qu'une fois."""
        if x not in quant:
            k = quant[x] = f"voix/{len(quant)}"
            nodes.append(helper.make_node("DynamicQuantizeLinear", [x], [k + "/x", k + "/e", k + "/z"], name=k))
        k = quant[x]
        nodes.append(helper.make_node("MatMulInteger", [k + "/x", w + "/q", k + "/z", zero.name], [tag + "/i"], name=tag + "/i"))
        nodes.append(helper.make_node("Cast", [tag + "/i"], [tag + "/f"], name=tag + "/f", to=TensorProto.FLOAT))
        nodes.append(helper.make_node("Mul", [k + "/e", w + "/s"], [tag + "/s"], name=tag + "/s"))
        nodes.append(helper.make_node("Mul", [tag + "/f", tag + "/s"], [out], name=tag + "/m"))

    for n in g.node:
        w = init.get(n.input[1]) if len(n.input) > 1 else None
        big = w is not None and np.prod(w.dims) > BIG
        if n.op_type == "MatMul" and big:
            if w.name not in seen:
                small(w.name, numpy_helper.to_array(w))
            product(n.input[0], w.name, n.output[0], n.name)
        elif n.op_type == "Conv" and big and list(w.dims)[2:] == [1]:
            assert len(n.input) == 2
            small(w.name, numpy_helper.to_array(w)[:, :, 0].T)
            t = n.name + "/t"
            nodes.append(helper.make_node("Transpose", [n.input[0]], [t], name=t, perm=[0, 2, 1]))
            product(t, w.name, t + "/o", t)
            nodes.append(helper.make_node("Transpose", [t + "/o"], [n.output[0]], name=t + "/r", perm=[0, 2, 1]))
        else:
            nodes.append(n)
    keep = [i for i in g.initializer if i.name not in seen] + extra
    del g.node[:], g.initializer[:], g.value_info[:]
    g.node.extend(nodes)
    g.initializer.extend(keep)
    onnx.checker.check_model(m, full_check=False)
    return m


def decoder(path):
    m = onnx.load(path)
    g = m.graph
    keep = [o for o in g.output if o.name in ("outputs", "output_states_1", "output_states_2")]
    del g.output[:], g.value_info[:]
    g.output.extend(keep)
    need, nodes = {o.name for o in keep}, []
    for n in reversed(g.node):
        if any(o in need for o in n.output):
            nodes.insert(0, n)
            need |= set(n.input)
    inits = [i for i in g.initializer if i.name in need]
    del g.node[:], g.initializer[:]
    g.node.extend(nodes)
    g.initializer.extend(inits)
    onnx.checker.check_model(m)
    return m


def apart(m):
    """Sort les poids du graphe ; chacun commence à un multiple de 64 octets."""
    data = bytearray()
    for i in m.graph.initializer:
        raw = numpy_helper.to_array(i).tobytes()
        if len(raw) < 1024:
            continue
        name, dims, kind = i.name, list(i.dims), i.data_type
        i.Clear()
        i.name, i.data_type = name, kind
        i.dims.extend(dims)
        i.data_location = TensorProto.EXTERNAL
        for k, v in (("location", "poids.data"), ("offset", len(data)), ("length", len(raw))):
            e = i.external_data.add()
            e.key, e.value = k, str(v)
        data += raw
        data += bytes(-len(data) % 64)
    return m.SerializeToString(), bytes(data)


def squeeze(raw):
    """Des nombres sans motif : seul leur nombre d'apparitions compte."""
    c = zlib.compressobj(9, zlib.DEFLATED, 15, 9, zlib.Z_HUFFMAN_ONLY)
    return c.compress(raw) + c.flush()


def main():
    src, out = sys.argv[1], sys.argv[2]
    enc, dec = encoder(os.path.join(src, "encoder-model.onnx")), decoder(os.path.join(src, "decoder_joint-model.int8.onnx"))
    if "--essai" in sys.argv:
        d = sys.argv[sys.argv.index("--essai") + 1]
        os.makedirs(d, exist_ok=True)
        e = onnx.ModelProto()
        e.CopyFrom(enc)
        onnx.save(e, os.path.join(d, "encoder-model.onnx"), save_as_external_data=True, location="poids.data")
        onnx.save(dec, os.path.join(d, "decoder_joint-model.onnx"))
    words = open(os.path.join(src, "vocab.txt"), encoding="utf-8").read().splitlines()
    pairs = sorted((int(k), w) for w, k in (l.rsplit(" ", 1) for l in words))
    assert [k for k, _ in pairs] == list(range(len(pairs)))
    words = "\n".join(w for _, w in pairs).encode()
    (ge, we), (gd, wd) = apart(enc), apart(dec)
    parts = [we, wd, ge, gd, words]
    raw = b"".join(parts)
    # Des morceaux égaux une fois compressés, qu'on ouvre en même temps.
    chunk = 4 << 20
    bits = [raw[i : i + chunk] for i in range(0, len(raw), chunk)]
    with ThreadPoolExecutor(4) as p:
        sizes = list(p.map(lambda b: len(squeeze(b)), bits))
        n = -(-sum(sizes) // PIECE)
        cuts, done = [0], 0
        for i, s in enumerate(sizes):
            done += s
            if len(cuts) < n and done >= sum(sizes) * len(cuts) / n:
                cuts.append(i + 1)
        cuts.append(len(bits))
        blocks = [b"".join(bits[a:b]) for a, b in zip(cuts, cuts[1:])]
        packed = list(p.map(squeeze, blocks))
    head = b"MDVOIX01" + struct.pack("<I", n) + b"".join(struct.pack("<I", len(b)) for b in blocks)
    head += struct.pack("<5I", *map(len, parts))
    for f in os.listdir(out):
        if f.startswith("voix-"):
            os.remove(os.path.join(out, f))
    for i, p in enumerate(packed):
        with open(os.path.join(out, f"voix-{i + 1}.bin"), "wb") as f:
            f.write((head if i == 0 else b"") + p)
    print(f"{n} morceaux, {sum(map(len, packed)) / 1e6:.1f} Mo, {len(raw) / 1e6:.0f} Mo une fois ouverts")


main()
