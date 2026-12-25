#!/usr/bin/env python3
"""Prépare les réseaux de détourage livrés dans le logiciel (crates/motion-core/models).

Les originaux viennent de Hugging Face, sans modification de leurs auteurs :
  onnx-community/BiRefNet_lite-ONNX  onnx/model.onnx   (MIT)         photos
  Xenova/modnet                      onnx/model.onnx   (Apache 2.0)  personnes en vidéo

    python3 -m venv env && env/bin/pip install onnx onnxruntime numpy
    env/bin/python tools/modeles.py birefnet_lite.onnx modnet.onnx crates/motion-core/models

BiRefNet demande 7,8 Go tel quel. Trois réécritures, au résultat identique, le ramènent à 1,1 Go :
- une convolution déformable k x k se calcule une position du noyau à la fois, chacune attendant la précédente ;
- une convolution 1 x 1 sur un empilement devient la somme des convolutions de chaque morceau ;
- elle passe avant l'agrandissement linéaire au lieu d'après.

Fichier produit : « MDRESEAU », puis compressés : le graphe ONNX (longueur, contenu) et ses poids
(nombre, puis pour chacun : genre, taille, sorties, axe, données). Genre 0 : octets bruts. Genre 1 : une échelle par
sortie et des poids sur 8 bits.
"""
import os
import struct
import sys
import tempfile
import zlib

import numpy as np
import onnx
import onnxruntime as ort
from onnx import helper, numpy_helper


class Net:
    def __init__(self, model):
        self.m, self.g = model, model.graph
        self.look()

    def look(self):
        g = self.g
        self.init = {i.name: i for i in g.initializer}
        self.by = {o: n for n in g.node for o in n.output}
        self.uses = {}
        for i in (i for n in g.node for i in n.input):
            self.uses[i] = self.uses.get(i, 0) + 1

    def value(self, name):
        return numpy_helper.to_array(self.init[name])

    def rebuild(self, nodes, extra):
        """Remplace les étapes, puis jette tout ce qui ne sert plus."""
        while True:
            need = {i for n in nodes for i in n.input} | {o.name for o in self.g.output}
            keep = [n for n in nodes if any(o in need for o in n.output)]
            if len(keep) == len(nodes):
                break
            nodes = keep
        inits = [i for i in self.g.initializer if i.name in need]
        inits += [numpy_helper.from_array(np.ascontiguousarray(a), k) for k, a in extra.items() if k in need]
        del self.g.node[:], self.g.initializer[:], self.g.value_info[:]
        self.g.node.extend(nodes)
        self.g.initializer.extend(inits)
        onnx.checker.check_model(self.m)
        self.look()


def simplify(path):
    """Calcule d'avance tout ce qui ne dépend pas de l'image."""
    with tempfile.TemporaryDirectory() as d:
        o = ort.SessionOptions()
        o.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
        o.optimized_model_filepath = os.path.join(d, "simple.onnx")
        ort.InferenceSession(path, o, providers=["CPUExecutionProvider"])
        return onnx.load(o.optimized_model_filepath)


def one_at_a_time(net):
    """Convolutions déformables : une position du noyau à la fois."""
    g, extra, new, drop = net.g, {}, {}, set()

    def const(name, a):
        extra.setdefault(name, np.asarray(a))
        return name

    for b in sorted({n.name.split("atrous_conv")[0] for n in g.node if "atrous_conv/" in n.name}):
        ns = [n for n in g.node if any(o.startswith(b + "atrous_conv/") for o in n.output)]
        inner = {o for n in ns for o in n.output}
        shift = next(n for n in ns if n.output[0].endswith("offset_conv/Conv_output_0"))
        weigh = next(n for n in ns if n.output[0].endswith("modulator_conv/Conv_output_0"))
        final = next(n for n in g.node if n.op_type == "Conv" and n.input[0] in inner)
        x, w = shift.input[0], net.value(final.input[1])
        k = w.shape[2]
        n, p = k * k, (k - 1) // 2
        assert list(next(a.ints for a in shift.attribute if a.name == "pads")) == [p] * 4
        sig = next(n for n in ns if n.op_type == "Sigmoid")
        twice = next(n for n in ns if n.op_type == "Mul" and sig.output[0] in n.input)
        shapes = [net.value(i) for q in ns if q.op_type == "Reshape" for i in q.input[1:] if i in net.init]
        h, wd = next((int(s[4]), int(s[5])) for s in shapes if len(s) == 6 and s[2] == s[3] == k)
        keep = {shift.name, weigh.name, sig.name, twice.name}
        drop |= {n.output[0] for n in ns if n.name not in keep} | {final.output[0]}
        t, out = b + "fin/", new.setdefault(final.output[0], [])

        def add(op, i, o, **a):
            out.append(helper.make_node(op, i, o, name=o[0], **a))

        gy, gx = np.mgrid[0:h, 0:wd].astype(np.float32)
        ky, kx = np.mgrid[-p : p + 1, -p : p + 1].astype(np.float32)
        add("Reshape", [shift.output[0], const(f"fin/forme{n}_{h}", np.array([n, 2, h, wd], np.int64))], [t + "o"])
        add("Gather", [t + "o", const("fin/xy", np.array([1, 0], np.int64))], [t + "xy"], axis=1)
        add("Add", [t + "xy", const(f"fin/place{h}", np.stack([gx, gy])[None])], [t + "a"])
        add("Add", [t + "a", const(f"fin/noyau{n}", np.stack([kx.ravel(), ky.ravel()], 1)[:, :, None, None])], [t + "b"])
        unit = np.array([2 / (wd - 1), 2 / (h - 1)], np.float32)[None, :, None, None]
        add("Mul", [t + "b", const(f"fin/unite{h}", unit)], [t + "c"])
        add("Sub", [t + "c", const("fin/un", np.float32(1))], [t + "d"])
        add("Transpose", [t + "d"], [t + "lieux"], perm=[0, 2, 3, 1])
        spots, masks = [t + "lieux"], [twice.output[0]]
        if n > 1:
            parts = const(f"fin/parts{n}", np.ones(n, np.int64))
            spots, masks = [t + f"lieu{i}" for i in range(n)], [t + f"poids{i}" for i in range(n)]
            add("Split", [t + "lieux", parts], spots, axis=0)
            add("Split", [twice.output[0], parts], masks, axis=1)
        acc = None
        for i in range(n):
            if acc:
                # Dépendance sans effet : sans elle, le moteur garderait toutes les positions en mémoire.
                zero, one = const("fin/zero4", np.zeros(4, np.int64)), const("fin/un4", np.ones(4, np.int64))
                add("Slice", [acc, zero, one], [t + f"bout{i}"])
                add("Mul", [t + f"bout{i}", const("fin/nul", np.float32(0))], [t + f"rien{i}"])
                add("Add", [spots[i], t + f"rien{i}"], [t + f"suite{i}"])
                spots[i] = t + f"suite{i}"
            add("GridSample", [x, spots[i]], [t + f"vu{i}"], mode="bilinear", padding_mode="zeros", align_corners=1)
            add("Mul", [t + f"vu{i}", masks[i]], [t + f"pese{i}"])
            last, o = i == n - 1, t + f"carte{i}"
            if last and acc is None:
                o = final.output[0]
            weights = const(t + f"w{i}", w[:, :, i // k, i % k][:, :, None, None])
            add("Conv", [t + f"pese{i}", weights] + ([final.input[2]] if i == 0 else []), [o], kernel_shape=[1, 1])
            if acc:
                total = final.output[0] if last else t + f"somme{i}"
                add("Add", [acc, o], [total])
                o = total
            acc = o
    nodes = []
    for n in g.node:
        nodes += new.get(n.output[0], [] if any(o in drop for o in n.output) else [n])
    net.rebuild(nodes, extra)


def no_stacking(net):
    """Convolution 1 x 1 sur un empilement : la somme des convolutions de chaque morceau."""
    info = onnx.shape_inference.infer_shapes(net.m, data_prop=True).graph.value_info
    shape = {v.name: [d.dim_value for d in v.type.tensor_type.shape.dim] for v in info}
    nodes, extra, gone = [], {}, set()
    for n in net.g.node:
        c = net.by.get(n.input[0]) if n.op_type == "Conv" else None
        alone = c is not None and c.op_type == "Concat" and net.uses[c.output[0]] == 1
        if not alone or list(net.value(n.input[1]).shape[2:]) != [1, 1]:
            nodes.append(n)
            continue
        w, b, at, parts = net.value(n.input[1]), n.output[0], 0, []
        gone.add(c.output[0])
        for k, i in enumerate(c.input):
            r = net.by.get(i)
            grown = r is not None and r.op_type == "Resize" and net.uses[i] == 1
            grown = grown and any(a.name == "mode" and a.s == b"linear" for a in r.attribute)
            src = r.input[0] if grown else i
            ch, o = shape[src][1], f"{b}/part{k}"
            extra[f"{b}/w{k}"] = w[:, at : at + ch]
            at += ch
            bias = [n.input[2]] if k == 0 else []
            nodes.append(helper.make_node("Conv", [src, f"{b}/w{k}"] + bias, [o], name=o, kernel_shape=[1, 1]))
            if grown:
                gone.add(i)
                extra[f"{b}/taille{k}"] = np.array([1, w.shape[0], *shape[i][2:]], np.int64)
                z = helper.make_node("Resize", [o, "", "", f"{b}/taille{k}"], [o + "g"], name=o + "g")
                z.attribute.extend(r.attribute)
                nodes.append(z)
                o += "g"
            parts.append(o)
        assert at == w.shape[1]
        acc = parts[0]
        for k, q in enumerate(parts[1:]):
            o = b if k == len(parts) - 2 else f"{b}/total{k}"
            nodes.append(helper.make_node("Add", [acc, q], [o], name=o))
            acc = o
    net.rebuild([n for n in nodes if not any(o in gone for o in n.output)], extra)


def pack(m, path):
    """Sépare les poids du graphe, sur 8 bits quand cela ne se voit pas."""
    weights, at = [], 0
    learned = {i for n in m.graph.node if n.op_type in ("Conv", "MatMul", "Gemm") for i in n.input[:2]}
    for t in m.graph.initializer:
        a = numpy_helper.to_array(t)
        if a.nbytes < 1024:
            continue
        if a.dtype == np.float32 and a.ndim >= 2 and t.name in learned:
            axis = 0 if a.ndim == 4 else a.ndim - 1
            top = np.abs(a).max(axis=tuple(k for k in range(a.ndim) if k != axis), keepdims=True)
            scale = np.where(top > 0, top / 127, 1).astype("<f4")
            q = np.clip(np.round(a / scale), -127, 127).astype(np.int8)
            weights.append(struct.pack("<BIIB", 1, a.size, scale.size, axis > 0) + scale.tobytes() + q.tobytes())
        else:
            raw = a.astype(a.dtype.newbyteorder("<")).tobytes()
            weights.append(struct.pack("<BIIB", 0, len(raw), 1, 0) + raw)
        keep = (t.name, t.data_type, list(t.dims))
        t.Clear()
        t.name, t.data_type = keep[:2]
        t.dims.extend(keep[2])
        t.data_location = onnx.TensorProto.EXTERNAL
        for k, v in (("location", "poids.data"), ("offset", at), ("length", a.nbytes)):
            e = t.external_data.add()
            e.key, e.value = k, str(v)
        at += (a.nbytes + 15) // 16 * 16
    del m.graph.value_info[:]
    graph = m.SerializeToString()
    body = struct.pack("<I", len(graph)) + graph + struct.pack("<II", len(weights), at) + b"".join(weights)
    with open(path, "wb") as f:
        f.write(b"MDRESEAU" + zlib.compress(body, 9))
    print(f"{path} : {os.path.getsize(path) / 2**20:.1f} Mo, {len(m.graph.node)} étapes")


if __name__ == "__main__":
    photo, person, out = sys.argv[1:]
    os.makedirs(out, exist_ok=True)
    net = Net(simplify(photo))
    one_at_a_time(net)
    no_stacking(net)
    pack(net.m, os.path.join(out, "photo.bin"))
    pack(onnx.load(person), os.path.join(out, "personne.bin"))
