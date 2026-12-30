// Les gestes du dessin, un pixel par entier : rouge, vert, bleu, opacité, déjà multipliés.
// Chaque calcul est celui du processeur, à l'arrondi près.

@group(0) @binding(0) var<storage, read> p: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<storage, read> src: array<u32>;

fn f(i: u32) -> f32 { return bitcast<f32>(p[i]); }
fn n(i: u32) -> i32 { return bitcast<i32>(p[i]); }
fn f4(i: u32) -> vec4<f32> { return vec4<f32>(f(i), f(i + 1u), f(i + 2u), f(i + 3u)); }
fn open(v: u32) -> vec4<f32> {
    return vec4<f32>(f32(v & 255u), f32((v >> 8u) & 255u), f32((v >> 16u) & 255u), f32(v >> 24u));
}
fn shut(c: vec4<f32>) -> u32 {
    let v = vec4<u32>(clamp(floor(c + 0.5), vec4<f32>(0.0), vec4<f32>(255.0)));
    return v.x | (v.y << 8u) | (v.z << 16u) | (v.w << 24u);
}
// Le format interdit une couleur plus forte que l'opacité.
fn sane(c: vec4<f32>) -> u32 {
    let r = floor(min(c, vec4<f32>(255.0)) + 0.5);
    return shut(vec4<f32>(min(r.xyz, vec3<f32>(r.w)), r.w));
}
fn smooth3(x: f32, a: f32, b: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
fn noise(x: u32, y: u32) -> f32 {
    var h = (x * 0x9E3779B1u) ^ (y * 0x85EBCA6Bu);
    h ^= h >> 15u;
    h *= 0x2C1B3C6Du;
    h ^= h >> 13u;
    return f32(h & 0xFFFFu) / 65535.0 - 0.5;
}

// Toute la surface d'une couleur. 0 : largeur, 1 : hauteur, 2 : couleur.
@compute @workgroup_size(8, 8)
fn fill(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    dst[g.y * p[0] + g.x] = p[2];
}

// Dégradé. 2 : rond ou droit, 3..6 et 7..10 : couleurs, 11 : cosinus, 12 : sinus, 13 : longueur, 14 : rayon.
@compute @workgroup_size(8, 8)
fn grad(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let dx = f32(g.x) + 0.5 - f32(p[0]) / 2.0;
    let dy = f32(g.y) + 0.5 - f32(p[1]) / 2.0;
    var t = (dx * f(11u) + dy * f(12u)) / f(13u) + 0.5;
    if p[2] == 1u { t = length(vec2<f32>(dx, dy)) / f(14u); }
    t = clamp(t, 0.0, 1.0);
    let a = f4(3u);
    let c = a + (f4(7u) - a) * t;
    let v = noise(g.x, g.y);
    let w = floor(c.w + 0.5);
    let k = floor(max(c.xyz + v + 0.5, vec3<f32>(0.0)));
    dst[g.y * p[0] + g.x] = shut(vec4<f32>(min(k, vec3<f32>(w)), w));
}

// Pose une image. 0 : largeur d'arrivée, 1 : largeur de l'image, 2,3 : coin d'arrivée, 4,5 : coin dans l'image,
// 6,7 : taille, 8 : opacité, 9 : mode.
@compute @workgroup_size(8, 8)
fn over(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[6] || g.y >= p[7] { return; }
    let s = open(src[(p[5] + g.y) * p[1] + p[4] + g.x]) / 255.0 * f(8u);
    if s.w <= 0.0 { return; }
    let i = (p[3] + g.y) * p[0] + p[2] + g.x;
    let d = open(dst[i]) / 255.0;
    var c = s + d * (1.0 - s.w);
    if p[9] == 1u { c = s + d - s * d; }
    if p[9] == 2u { c = min(s + d, vec4<f32>(1.0)); }
    if p[9] == 3u { c = s * (1.0 - d.w) + d * (1.0 - s.w) + s * d; }
    if p[9] == 4u {
        let two = select(s.w * d.w - 2.0 * (d.w - d.xyz) * (s.w - s.xyz), 2.0 * s.xyz * d.xyz, 2.0 * d.xyz <= vec3<f32>(d.w));
        c = vec4<f32>(s.xyz * (1.0 - d.w) + d.xyz * (1.0 - s.w) + two, s.w + d.w - s.w * d.w);
    }
    dst[i] = sane(c * 255.0);
}

// Réduit : moyenne de carrés. 0,1 : taille d'arrivée, 2,3 : taille de départ, 4 : côté, 5 : marge.
// 6 : ne garder que l'opacité, teintée par 7..10.
@compute @workgroup_size(8, 8)
fn down(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let k = i32(p[4]);
    let m = i32(p[5]);
    let x0 = max(i32(g.x) * k - m, 0);
    let y0 = max(i32(g.y) * k - m, 0);
    let x1 = min((i32(g.x) + 1) * k - m, i32(p[2]));
    let y1 = min((i32(g.y) + 1) * k - m, i32(p[3]));
    var sum = vec4<f32>(0.0);
    for (var y = y0; y < y1; y++) {
        for (var x = x0; x < x1; x++) {
            sum += open(src[u32(y) * p[2] + u32(x)]);
        }
    }
    sum /= f32(k * k);
    if p[6] == 1u { sum = f4(7u) * sum.w; }
    dst[g.y * p[0] + g.x] = shut(sum);
}

// Moyenne pondérée le long d'un axe. 0,1 : taille, 2 : axe, 3 : portée, 4 : pixels proches du bord, 5 : portée
// de ceux-là, 6… : poids, puis ceux de chaque pixel du bord, où ce qui est sorti ne revient pas.
@compute @workgroup_size(8, 8)
fn kernel(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let r = i32(p[3]);
    let rows = i32(p[4]);
    let up = p[2] == 1u;
    let at = i32(select(g.x, g.y, up));
    let last = i32(select(p[0], p[1], up)) - 1;
    let step = select(1u, p[0], up);
    let start = select(g.y * p[0], g.x, up);
    var sum = vec4<f32>(0.0);
    if at < rows || last - at < rows {
        let far = at >= rows;
        let row = 7u + p[3] + u32(select(at, last - at, far)) * p[5];
        for (var i = 0; i < i32(p[5]); i++) {
            sum += open(src[start + u32(select(i, last - i, far)) * step]) * f(row + u32(i));
        }
    } else {
        for (var i = max(-r, -at); i <= min(r, last - at); i++) {
            sum += open(src[start + u32(at + i) * step]) * f(6u + u32(abs(i)));
        }
    }
    dst[g.y * p[0] + g.x] = shut(sum);
}

// Traînée : moyenne glissante, une ligne entière à la fois. 0,1 : taille, 2 : axe, 3 : demi-longueur.
@compute @workgroup_size(64)
fn trail(@builtin(global_invocation_id) g: vec3<u32>) {
    let up = p[2] == 1u;
    let count = i32(select(p[0], p[1], up));
    if g.x >= select(p[1], p[0], up) { return; }
    let step = select(1u, p[0], up);
    let start = select(g.x * p[0], g.x, up);
    let half = f(3u);
    let h = i32(floor(half));
    let part = half - f32(h);
    let k = 1.0 / (2.0 * half + 1.0);
    var sum = vec4<f32>(0.0);
    for (var i = 0; i <= min(h, count - 1); i++) { sum += open(src[start + u32(i) * step]); }
    for (var i = 0; i < count; i++) {
        var a = vec4<f32>(0.0);
        var b = vec4<f32>(0.0);
        if i - h - 1 >= 0 { a = open(src[start + u32(i - h - 1) * step]); }
        if i + h + 1 < count { b = open(src[start + u32(i + h + 1) * step]); }
        dst[start + u32(i) * step] = shut((sum + part * (a + b)) * k);
        sum += b;
        if i - h >= 0 { sum -= open(src[start + u32(i - h) * step]); }
    }
}

// Agrandit, et remplace ou pose. 0 : largeur d'arrivée, 1,2 : taille de la petite image, 3,4 : coin d'arrivée,
// 5,6 : taille posée, 7,8 : pixel visé par ce coin, dans l'image agrandie, 9,10 : coin de la petite image,
// 11 : agrandissement, 12 : opacité, 13 : 1 pour poser, 14 : en dessous, on ne voit rien.
@compute @workgroup_size(8, 8)
fn grow(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[5] || g.y >= p[6] { return; }
    let size = vec2<f32>(f32(p[1]), f32(p[2]));
    let at = vec2<f32>(f32(n(7u) + i32(g.x)), f32(n(8u) + i32(g.y)));
    let u = clamp((at + 0.5) / f(11u) - vec2<f32>(f32(n(9u)), f32(n(10u))) - 0.5, vec2<f32>(0.0), size - 1.0);
    let i = vec2<u32>(u);
    let j = min(i + 1u, vec2<u32>(p[1] - 1u, p[2] - 1u));
    let t = u - vec2<f32>(i);
    let top = mix(open(src[i.y * p[1] + i.x]), open(src[i.y * p[1] + j.x]), t.x);
    let low = mix(open(src[j.y * p[1] + i.x]), open(src[j.y * p[1] + j.x]), t.x);
    let c = mix(top, low, t.y) * f(12u);
    let d = (p[4] + g.y) * p[0] + p[3] + g.x;
    if p[13] == 0u {
        dst[d] = shut(c);
        return;
    }
    if c.w < f(14u) { return; }
    dst[d] = sane(c + open(dst[d]) * (1.0 - c.w / 255.0));
}

// Découpe. 0,1 : taille ; `src` : un octet par pixel.
@compute @workgroup_size(8, 8)
fn keep(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let m = (src[i / 4u] >> ((i % 4u) * 8u)) & 255u;
    if m == 255u { return; }
    dst[i] = shut(open(dst[i]) * (f32(m) / 255.0));
}

// Couleurs. 0,1 : taille, 2 : 0 vers le blanc, 1 teinte unie, 3… : force, ou couleur.
@compute @workgroup_size(8, 8)
fn dye(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let v = dst[i];
    if v == 0u { return; }
    if p[2] == 0u {
        let c = open(v);
        dst[i] = shut(vec4<f32>(c.xyz + (c.w - c.xyz) * f(3u), c.w));
        return;
    }
    let m = (v >> 24u) * p[6] / 255u;
    dst[i] = (p[3] * m / 255u) | ((p[4] * m / 255u) << 8u) | ((p[5] * m / 255u) << 16u) | (m << 24u);
}

// Reflet qui passe. 0,1 : taille, 2..5 : couleur, 6,7 : début, 8,9 : direction divisée par sa longueur au carré.
@compute @workgroup_size(8, 8)
fn gleam(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let d = open(dst[i]) / 255.0;
    if d.w <= 0.0 { return; }
    let t = clamp(dot(vec2<f32>(f32(g.x) + 0.5, f32(g.y) + 0.5) - vec2<f32>(f(6u), f(7u)), vec2<f32>(f(8u), f(9u))), 0.0, 1.0);
    let c = f4(2u);
    let a = c.w * (1.0 - abs(2.0 * t - 1.0));
    dst[i] = sane(vec4<f32>(c.xyz * a * d.w + d.xyz * (1.0 - a), d.w) * 255.0);
}

// Moyenne de plusieurs dessins. 0 : pixels, 1 : combien ; deux entiers par pixel dans la somme.
@compute @workgroup_size(256)
fn gather(@builtin(global_invocation_id) g: vec3<u32>) {
    let i = g.y * 16384u + g.x;
    if i >= p[0] || g.x >= 16384u { return; }
    let v = src[i];
    dst[i * 2u] += (v & 255u) | (((v >> 8u) & 255u) << 16u);
    dst[i * 2u + 1u] += ((v >> 16u) & 255u) | ((v >> 24u) << 16u);
}
@compute @workgroup_size(256)
fn share(@builtin(global_invocation_id) g: vec3<u32>) {
    let i = g.y * 16384u + g.x;
    if i >= p[0] || g.x >= 16384u { return; }
    let k = p[1];
    let a = src[i * 2u];
    let b = src[i * 2u + 1u];
    let h = k / 2u;
    dst[i] = (((a & 65535u) + h) / k) | ((((a >> 16u) + h) / k) << 8u) | ((((b & 65535u) + h) / k) << 16u) | ((((b >> 16u) + h) / k) << 24u);
}

fn texel(x: i32, y: i32) -> vec4<f32> {
    let w = i32(p[1]);
    return open(src[u32(clamp(y, 0, i32(p[2]) - 1) * w + clamp(x, 0, w - 1))]);
}

// Un point entre quatre pixels, écoutés le long du contour qui passe là. Même calcul que `crisp` sur le processeur.
fn crisp(x0: i32, y0: i32, t: vec2<f32>, force: f32) -> vec4<f32> {
    var c: array<vec4<f32>, 16>;
    var l: array<f32, 16>;
    for (var k = 0; k < 16; k++) {
        c[k] = texel(x0 + k % 4 - 1, y0 + k / 4 - 1);
        l[k] = dot(c[k].xyz, vec3<f32>(0.299, 0.587, 0.114)) / 255.0;
    }
    var g = vec3<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let i = k % 2;
        let j = k / 2;
        let w = select(1.0 - t.x, t.x, i == 1) * select(1.0 - t.y, t.y, j == 1);
        let at = 5 + i + j * 4;
        let gx = l[at + 1] - l[at - 1];
        let gy = l[at + 4] - l[at - 4];
        g += w * vec3<f32>(gx * gx, gy * gy, gx * gy);
    }
    let gap = sqrt((g.x - g.y) * (g.x - g.y) + 4.0 * g.z * g.z);
    let clear = gap / (g.x + g.y + 1e-3);
    var d = vec2<f32>(2.0 * g.z, g.y - g.x + gap);
    if g.x >= g.y { d = vec2<f32>(g.x - g.y + gap, 2.0 * g.z); }
    let long = sqrt(dot(d, d));
    if long > 1e-6 { d /= long; } else { d = vec2<f32>(1.0, 0.0); }
    let across = 1.0 + (1.0 / max(abs(d.x), abs(d.y)) - 1.0) * clear;
    let along = 1.0 - 0.5 * clear;
    let lobe = 0.5 - 0.29 * clear;
    var sum = vec4<f32>(0.0);
    var soft = vec4<f32>(0.0);
    var all = 0.0;
    var much = 0.0;
    for (var k = 0; k < 16; k++) {
        let o = vec2<f32>(f32(k % 4), f32(k / 4)) - 1.0 - t;
        let u = dot(o, d) * across;
        let v = (o.y * d.x - o.x * d.y) * along;
        let q = min(u * u + v * v, 1.0 / lobe);
        let a = 0.4 * q - 1.0;
        let b = lobe * q - 1.0;
        let w = (1.5625 * a * a - 0.5625) * b * b;
        let h = max(1.0 - dot(o, o) / 4.0, 0.0);
        sum += w * c[k];
        soft += h * h * c[k];
        all += w;
        much += h * h;
    }
    let lo = min(min(c[5], c[6]), min(c[9], c[10]));
    let hi = max(max(c[5], c[6]), max(c[9], c[10]));
    let v = sum / all;
    let room = (hi - lo) * 0.08 * force;
    let o = clamp(clamp(v + (v - soft / much) * force * 1.6, lo - room, hi + room), vec4<f32>(0.0), vec4<f32>(255.0));
    return vec4<f32>(min(o.xyz, vec3<f32>(o.w)), o.w);
}

// Une photo, en perspective. 0 : largeur d'arrivée, 1,2 : taille de la photo, 3,4 : coin, 5,6 : taille,
// 7..15 : retour vers le plan de la photo, 16..19 : centre et demi-taille, 20 : rayon, 21 : échelle,
// 22..25 : partie montrée (départ, étendue), 26,27 : coin de la place, 28 : opacité, 29 : drapeaux
// (1 retraitée, 2 tenue, 4 traverse la caméra), 30 : ton, 31 : gain, 32 : trame, 33 : fréquence, 34 : douceur,
// 35..37 : sombre, 38..40 : clair, 41..49 : maintien, 50 : part de l'agrandissement net, 51 : sa force.
@compute @workgroup_size(8, 8)
fn photo(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[5] || g.y >= p[6] { return; }
    let px = p[3] + g.x;
    let py = p[4] + g.y;
    let a = vec2<f32>(f32(px) + 0.5, f32(py) + 0.5);
    let flags = p[29];
    let z = f(13u) * a.x + f(14u) * a.y + f(15u);
    if (flags & 4u) != 0u && (z <= 1e-6 || z > 20.0) { return; }
    let q = vec2<f32>(f(7u) * a.x + f(8u) * a.y + f(9u), f(10u) * a.x + f(11u) * a.y + f(12u)) / z;
    let c0 = vec2<f32>(f(16u), f(17u));
    let half = vec2<f32>(f(18u), f(19u));
    let e = abs(q - c0) - half + f(20u);
    let far = max(e.x, e.y);
    var dist = far;
    if far > 0.0 { dist = length(max(e, vec2<f32>(0.0))); }
    dist -= f(20u);
    let cover = clamp(0.5 - dist * f(21u), 0.0, 1.0);
    if cover <= 0.0 { return; }
    let size = vec2<f32>(f32(p[1]), f32(p[2]));
    var uv = (vec2<f32>(f(22u), f(23u)) + (q - vec2<f32>(f(26u), f(27u))) / (half * 2.0) * vec2<f32>(f(24u), f(25u))) * size;
    if (flags & 2u) != 0u {
        let d = f(47u) * uv.x + f(48u) * uv.y + f(49u);
        uv = vec2<f32>(f(41u) * uv.x + f(42u) * uv.y + f(43u), f(44u) * uv.x + f(45u) * uv.y + f(46u)) / d;
    }
    uv -= 0.5;
    let i = floor(uv);
    let t = uv - i;
    let x = i32(i.x);
    let y = i32(i.y);
    let top = mix(texel(x, y), texel(x + 1, y), t.x);
    let low = mix(texel(x, y + 1), texel(x + 1, y + 1), t.x);
    var c = mix(top, low, t.y);
    if f(50u) > 0.0 { c = mix(c, crisp(x, y, t, f(51u)), f(50u)); }
    if c.w <= 0.2 { return; }
    if (flags & 1u) != 0u {
        let col = min(c.xyz / c.w, vec3<f32>(1.0));
        let gain = f(31u);
        let lum = clamp((dot(col, vec3<f32>(0.299, 0.587, 0.114)) - 0.5) * gain + 0.5, 0.0, 1.0);
        let ht = f(32u);
        var dots = 1.0;
        if ht > 0.0 {
            let level = 0.5 + 0.25 * (cos((q.x + q.y) * f(33u)) + cos((q.x - q.y) * f(33u)));
            dots = smooth3(lum, level - f(34u), level + f(34u));
        }
        let l = lum + (dots - lum) * ht;
        var o = clamp((col - 0.5) * gain + 0.5, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - ht * 0.6 * (1.0 - dots)) * 255.0;
        if p[30] == 1u { o = vec3<f32>(l * 255.0); }
        if p[30] == 2u {
            let dark = vec3<f32>(f(35u), f(36u), f(37u));
            o = dark + (vec3<f32>(f(38u), f(39u), f(40u)) - dark) * l;
        }
        c = vec4<f32>(o * c.w / 255.0, c.w);
    }
    let m = cover * f(28u);
    let k = py * p[0] + px;
    if m >= 1.0 && c.w >= 254.99 {
        dst[k] = shut(vec4<f32>(c.xyz, 255.0));
        return;
    }
    dst[k] = sane(c * m + open(dst[k]) * (1.0 - c.w * m / 255.0));
}

// Copie. 0 : pixels, 1 : où, 2 : 1 pour vider. Seulement des rangées de 1024 groupes.
@compute @workgroup_size(256)
fn join(@builtin(global_invocation_id) g: vec3<u32>) {
    let i = g.y * 262144u + g.x;
    if i >= p[0] { return; }
    dst[p[1] + i] = select(src[i], 0u, p[2] == 1u);
}

// Trois valeurs de seize bits d'une table : ce que devient une couleur.
fn entry(i: u32) -> vec3<f32> {
    let a = src[i * 2u];
    return vec3<f32>(f32(a & 65535u), f32(a >> 16u), f32(src[i * 2u + 1u] & 65535u));
}
fn look(c: vec3<f32>, start: u32) -> vec3<f32> {
    let u = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * 64.0;
    let i = min(vec3<u32>(u), vec3<u32>(63u));
    let t = u - vec3<f32>(i);
    let base = start + i.x + i.y * 65u + i.z * 4225u;
    let step = vec3<u32>(1u, 65u, 4225u);
    var o = vec3<u32>(2u, 1u, 0u);
    if t.x >= t.y {
        if t.y >= t.z { o = vec3<u32>(0u, 1u, 2u); }
        else if t.x >= t.z { o = vec3<u32>(0u, 2u, 1u); }
        else { o = vec3<u32>(2u, 0u, 1u); }
    } else if t.y >= t.z {
        if t.x >= t.z { o = vec3<u32>(1u, 0u, 2u); }
        else { o = vec3<u32>(1u, 2u, 0u); }
    }
    let a = t[o.x];
    let b = t[o.y];
    let z = t[o.z];
    return (entry(base) * (1.0 - a) + entry(base + step[o.x]) * (a - b) + entry(base + step[o.x] + step[o.y]) * (b - z) + entry(base + 4291u) * z) / 65535.0;
}

// Étalonnage. 0,1 : taille, 2 : nombre d'étapes, puis pour chacune : début de sa table, zone (4 : aucune), hors d'elle.
// Le pochoir est à la suite de l'image.
@compute @workgroup_size(8, 8)
fn cook(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let v = open(dst[i]);
    if v.w == 0.0 { return; }
    var c = v.xyz / v.w;
    for (var s = 0u; s < p[2]; s++) {
        var k = 1.0;
        let lane = p[4u + s * 3u];
        if lane < 4u {
            k = f32((dst[p[0] * p[1] + i] >> (lane * 8u)) & 255u) / 255.0;
            if p[5u + s * 3u] == 1u { k = 1.0 - k; }
        }
        if k > 0.0 { c += (look(c, p[3u + s * 3u]) - c) * k; }
    }
    dst[i] = shut(vec4<f32>(c * v.w, v.w));
}

fn light(c: vec4<f32>) -> f32 { return dot(c.xyz, vec3<f32>(0.2126, 0.7152, 0.0722)) / c.w; }

// Netteté. 0,1 : taille, 2 : force ; `src` : la copie floue.
@compute @workgroup_size(8, 8)
fn sharpen(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let d = open(dst[i]);
    let s = open(src[i]);
    if d.w == 0.0 || s.w == 0.0 { return; }
    let by = f(2u) * (light(d) - light(s)) * d.w;
    dst[i] = shut(vec4<f32>(clamp(d.xyz + by, vec3<f32>(0.0), vec3<f32>(d.w)), d.w));
}

// Grain. 0,1 : taille, 2 : force, 3 : côté d'un grain, 4,5 : hasard de cette image.
@compute @workgroup_size(8, 8)
fn speckle(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let d = open(dst[i]);
    if d.w == 0.0 { return; }
    let u = u32(f32(g.x) / f(3u)) + p[4];
    let v = u32(f32(g.y) / f(3u)) + p[5];
    let l = light(d);
    let n = (noise(u, v) + noise(u + 31u, v + 17u)) * f(2u) * (0.35 + 2.6 * l * (1.0 - l)) * d.w / 255.0;
    dst[i] = shut(vec4<f32>(clamp(d.xyz + n, vec3<f32>(0.0), vec3<f32>(d.w)), d.w));
}

// Pochoir. 0,1 : taille, 2 : décalage de la zone, 3 : geste, 4,5 : place de l'image, 6,7 : sa taille.
@compute @workgroup_size(8, 8)
fn mark(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p[0] || g.y >= p[1] { return; }
    let i = g.y * p[0] + g.x;
    let d = (dst[i] >> p[2]) & 255u;
    let x = i32(g.x) - n(4u);
    let y = i32(g.y) - n(5u);
    var s = 0u;
    if x >= 0 && y >= 0 && x < n(6u) && y < n(7u) { s = src[u32(y) * p[6] + u32(x)] >> 24u; }
    var o = 255u;
    if p[3] == 1u { o = 255u - d; }
    if p[3] == 2u { o = 255u - ((255u - d) * (255u - s) + 127u) / 255u; }
    if p[3] == 3u { o = (d * (255u - s) + 127u) / 255u; }
    if p[3] == 4u { o = (d * s + 127u) / 255u; }
    dst[i] = (dst[i] & ~(255u << p[2])) | (o << p[2]);
}
