// Dessine les photos d'exemple des modèles : des illustrations sans visage, à remplacer par les siennes.
//
//     node tools/pictures.js crates/motion-core/assets/pictures [nom...]
//
// Demande Playwright et son Chromium, seulement pour les refaire.
const { chromium } = require('playwright');
const fs = require('fs');
const N = 1400;

// Hasard reproductible.
let seed = 1;
const rnd = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
const between = (a, b) => a + (b - a) * rnd();
const f = v => v.toFixed(1);

const grad = (id, stops, x2 = 0, y2 = 1) =>
  `<linearGradient id="${id}" x1="0" y1="0" x2="${x2}" y2="${y2}">${stops.map(([o, c, a = 1]) => `<stop offset="${o}" stop-color="${c}" stop-opacity="${a}"/>`).join('')}</linearGradient>`;
const glow = (id, c, a = 1) =>
  `<radialGradient id="${id}"><stop offset="0" stop-color="${c}" stop-opacity="${a}"/><stop offset="1" stop-color="${c}" stop-opacity="0"/></radialGradient>`;
const rect = (x, y, w, h, fill, more = '') => `<rect x="${f(x)}" y="${f(y)}" width="${f(w)}" height="${f(h)}" fill="${fill}" ${more}/>`;
const disc = (x, y, r, fill, more = '') => `<circle cx="${f(x)}" cy="${f(y)}" r="${f(r)}" fill="${fill}" ${more}/>`;
const shape = (d, fill, more = '') => `<path d="${d}" fill="${fill}" ${more}/>`;

// Crête de collines, de gauche à droite.
function hills(y, amp, waves, fill) {
  const p = [between(0, 6), between(0, 6)];
  let d = `M0 ${N}`;
  for (let x = 0; x <= N; x += 20) {
    const k = x / N * Math.PI * 2 * waves;
    d += ` L${x} ${f(y + Math.sin(k + p[0]) * amp + Math.sin(k * 2.3 + p[1]) * amp * 0.4)}`;
  }
  return shape(d + ` L${N} ${N} Z`, fill);
}

function cloud(x, y, s, fill) {
  let o = '';
  for (let i = 0; i < 7; i++) o += `<ellipse cx="${f(x + (i - 3) * s * 0.42)}" cy="${f(y - (3 - Math.abs(i - 3)) * s * 0.1)}" rx="${f(s * between(0.35, 0.55))}" ry="${f(s * between(0.13, 0.24))}" fill="${fill}"/>`;
  return o;
}

// Baobab : tronc épais, petites branches en éventail et touffes plates.
function baobab(x, y, h, fill) {
  const w = h * 0.085;
  let o = shape(`M${x - w * 1.25} ${y} C${x - w} ${y - h * 0.3} ${x - w * 1.05} ${y - h * 0.6} ${x - w * 0.55} ${y - h * 0.78} L${x + w * 0.55} ${y - h * 0.78} C${x + w * 1.05} ${y - h * 0.6} ${x + w} ${y - h * 0.3} ${x + w * 1.25} ${y} Z`, fill);
  for (let i = 0; i < 9; i++) {
    const a = -Math.PI * (0.1 + 0.8 * i / 8), l = h * between(0.15, 0.23);
    const ex = x + Math.cos(a) * l * 1.35, ey = y - h * 0.77 + Math.sin(a) * l * 0.85;
    o += `<path d="M${f(x + (i - 4) * w * 0.1)} ${f(y - h * 0.74)} Q${f(x + Math.cos(a) * l * 0.4)} ${f(y - h * 0.8)} ${f(ex)} ${f(ey)}" stroke="${fill}" stroke-width="${f(w * 0.24)}" fill="none" stroke-linecap="round"/>`;
    for (let k = 0; k < 4; k++) o += `<ellipse cx="${f(ex + between(-1, 1) * h * 0.05)}" cy="${f(ey + between(-0.7, 0.4) * h * 0.025)}" rx="${f(h * between(0.035, 0.06))}" ry="${f(h * between(0.013, 0.022))}" fill="${fill}"/>`;
  }
  return o;
}

function palm(x, y, h, trunk, leaf) {
  let o = `<path d="M${x} ${y} Q${x + h * 0.05} ${y - h * 0.5} ${x} ${y - h}" stroke="${trunk}" stroke-width="${f(h * 0.045)}" fill="none"/>`;
  for (let i = 0; i < 11; i++) {
    const a = -Math.PI * 1.12 + Math.PI * 1.24 * i / 10, l = h * between(0.36, 0.46);
    const ex = x + Math.cos(a) * l, ey = y - h + Math.sin(a) * l * 0.6 + h * 0.13, mx = x + Math.cos(a) * l * 0.55, my = y - h + Math.sin(a) * l * 0.75 - h * 0.05;
    o += shape(`M${x} ${y - h} Q${f(mx)} ${f(my)} ${f(ex)} ${f(ey)} Q${f(mx)} ${f(my + h * 0.075)} ${x} ${y - h}`, leaf);
  }
  return o;
}

// Personne de dos, à mi-cuisses. `c` : peau, cheveux, haut, sac.
function back(x, y, s, c, long = false) {
  const [skin, hair, top, bag] = c;
  let o = shape(`M${x - s * 0.2} ${y} L${x - s * 0.24} ${y - s * 0.62} Q${x - s * 0.24} ${y - s * 0.86} ${x - s * 0.08} ${y - s * 0.9} L${x + s * 0.08} ${y - s * 0.9} Q${x + s * 0.24} ${y - s * 0.86} ${x + s * 0.24} ${y - s * 0.62} L${x + s * 0.2} ${y} Z`, top);
  o += shape(`M${x - s * 0.23} ${y - s * 0.74} Q${x - s * 0.36} ${y - s * 0.5} ${x - s * 0.31} ${y - s * 0.16} L${x - s * 0.235} ${y - s * 0.16} L${x - s * 0.2} ${y - s * 0.6} Z M${x + s * 0.23} ${y - s * 0.74} Q${x + s * 0.36} ${y - s * 0.5} ${x + s * 0.31} ${y - s * 0.16} L${x + s * 0.235} ${y - s * 0.16} L${x + s * 0.2} ${y - s * 0.6} Z`, top, 'style="filter:brightness(.88)"');
  o += rect(x - s * 0.05, y - s * 0.98, s * 0.1, s * 0.12, skin);
  o += `<ellipse cx="${x}" cy="${y - s * 1.07}" rx="${s * 0.115}" ry="${s * 0.14}" fill="${hair}"/>`;
  if (long) o += shape(`M${x - s * 0.12} ${y - s * 1.08} Q${x - s * 0.17} ${y - s * 0.86} ${x - s * 0.1} ${y - s * 0.74} L${x + s * 0.1} ${y - s * 0.74} Q${x + s * 0.17} ${y - s * 0.86} ${x + s * 0.12} ${y - s * 1.08} Z`, hair);
  if (bag) o += rect(x - s * 0.15, y - s * 0.76, s * 0.3, s * 0.42, bag, `rx="${s * 0.07}"`) + rect(x - s * 0.1, y - s * 0.56, s * 0.2, s * 0.16, 'rgba(255,255,255,.14)', `rx="${s * 0.03}"`);
  return o;
}

function cap(x, y, s, a) {
  return `<g transform="translate(${f(x)} ${f(y)}) rotate(${f(a)}) scale(${f(s / 100)})">` +
    shape('M-52 6 L-52 38 Q0 66 52 38 L52 6 Z', '#141a38') + shape('M0 -38 L104 4 L0 46 L-104 4 Z', '#202c60') +
    shape('M0 -38 L104 4 L0 14 L-104 4 Z', 'rgba(255,255,255,.09)') +
    '<path d="M0 4 L74 22 L78 74" stroke="#d9b65c" stroke-width="6" fill="none"/>' + rect(71, 70, 14, 30, '#d9b65c', 'rx="3"') + '</g>';
}

const PICTURES = {
  baobabs() {
    seed = 11;
    let o = `<defs>${grad('ciel', [[0, '#3b2a63'], [0.35, '#b2476a'], [0.62, '#f2874b'], [0.8, '#ffd27a']])}${glow('halo', '#fff0b8', 0.95)}${grad('sol', [[0, '#7a3a2c'], [1, '#2a1420']])}${grad('piste', [[0, '#e79a5a'], [1, '#6d3329']])}</defs>`;
    o += rect(0, 0, N, N, 'url(#ciel)') + disc(700, 905, 420, 'url(#halo)') + disc(700, 905, 118, '#fff3cf');
    for (let i = 0; i < 7; i++) o += `<ellipse cx="${f(between(0, N))}" cy="${f(between(180, 620))}" rx="${f(between(160, 420))}" ry="${f(between(6, 16))}" fill="#ffd9a0" opacity="${f(between(0.12, 0.3))}"/>`;
    o += hills(1000, 14, 2, '#8a4338') + rect(0, 1030, N, 400, 'url(#sol)') + shape('M672 1026 L728 1026 L1120 1400 L280 1400 Z', 'url(#piste)');
    for (const [x, y, h] of [[560, 1036, 260], [842, 1036, 250], [455, 1060, 430], [968, 1064, 450], [262, 1130, 760], [1180, 1140, 800]]) o += baobab(x, y, h, h > 600 ? '#23121f' : h > 300 ? '#3d1c2b' : '#5d2c35');
    return o;
  },
  campus() {
    seed = 5;
    let o = `<defs>${grad('ciel', [[0, '#3f86cf'], [0.7, '#bfe0f3'], [1, '#e8f4f4']])}${grad('herbe', [[0, '#7fae4f'], [1, '#3d6d34']])}${grad('mur', [[0, '#fbf3e2'], [1, '#e4d3b4']])}${grad('toit', [[0, '#b8573a'], [1, '#8b3a2a']])}${grad('allee', [[0, '#eadcc2'], [1, '#c9b590']])}</defs>`;
    o += rect(0, 0, N, N, 'url(#ciel)') + cloud(260, 300, 230, 'rgba(255,255,255,.85)') + cloud(1130, 210, 280, 'rgba(255,255,255,.8)') + hills(860, 60, 1.4, '#8fb3a5') + hills(905, 34, 2.2, '#6a9a72');
    o += rect(150, 640, 1100, 330, 'url(#mur)') + shape('M110 646 L190 560 L1210 560 L1290 646 Z', 'url(#toit)');
    for (let r = 0; r < 2; r++) for (let i = 0; i < 12; i++) {
      const x = 185 + i * 88;
      if (x > 520 && x < 850) continue;
      o += rect(x, 684 + r * 142, 54, 88, '#33506e', 'rx="4"') + rect(x, 684 + r * 142, 54, 30, 'rgba(255,255,255,.22)', 'rx="4"') + rect(x - 5, 774 + r * 142, 64, 8, '#cdb88f');
    }
    o += rect(530, 600, 340, 370, '#fff8ea') + shape('M500 606 L700 470 L900 606 Z', 'url(#toit)') + shape('M545 598 L700 494 L855 598 Z', '#f6ead0') + disc(700, 556, 26, '#202c60') + disc(700, 556, 18, '#fff');
    for (let i = 0; i < 5; i++) o += rect(552 + i * 66, 640, 26, 330, i % 2 ? '#f3e6cb' : '#fdf5e4') + rect(546 + i * 66, 632, 38, 12, '#d9c59b') + rect(546 + i * 66, 958, 38, 14, '#d9c59b');
    o += rect(584, 720, 34, 250, '#2d3f58') + rect(650, 720, 34, 250, '#2d3f58') + rect(716, 720, 34, 250, '#2d3f58') + rect(782, 720, 34, 250, '#2d3f58');
    o += rect(500, 970, 400, 14, '#d8c6a0') + rect(480, 984, 440, 14, '#c8b48b') + rect(0, 996, N, 410, 'url(#herbe)') + shape('M610 996 L790 996 L1090 1400 L310 1400 Z', 'url(#allee)');
    for (const [x, y, h] of [[70, 1010, 430], [1330, 1014, 460], [420, 1000, 300], [985, 1000, 310]]) o += palm(x, y, h, '#7c5f41', h > 400 ? '#2f6a3c' : '#437f45');
    for (let i = 0; i < 26; i++) { const s = i % 2 ? 1 : -1, k = i / 26; o += `<ellipse cx="${f(700 + s * (130 + 330 * k))}" cy="${f(1016 + 380 * k)}" rx="${f(16 + 50 * k)}" ry="${f(11 + 32 * k)}" fill="${i % 4 < 2 ? '#3f7d3a' : '#54953f'}"/>`; }
    return o;
  },
  etudiants() {
    seed = 21;
    let o = `<defs>${grad('ciel', [[0, '#7fb6d9'], [0.6, '#fbe3b6'], [1, '#ffd08a']])}${glow('halo', '#fffbe0')}${grad('sol', [[0, '#c9a66b'], [1, '#6f5535']])}</defs>`;
    o += rect(0, 0, N, N, 'url(#ciel)') + disc(700, 560, 560, 'url(#halo)') + hills(770, 60, 1.2, '#b8b48a') + hills(850, 40, 1.9, '#8d9a63');
    o += palm(150, 960, 620, '#8a6b48', '#5d7d43') + palm(1270, 960, 660, '#8a6b48', '#547640');
    o += rect(0, 930, N, 480, 'url(#sol)') + shape('M560 930 L840 930 L1300 1400 L100 1400 Z', 'rgba(255,238,200,.45)');
    o += back(395, 1460, 760, ['#8a5a3c', '#1d1613', '#2c4a86', '#c98a2b']) + back(1010, 1460, 740, ['#7a4c33', '#191310', '#f1ece0', '#7b2d3a'], true) + back(705, 1490, 830, ['#94613f', '#221813', '#b5453a', '#1f2c52']);
    return o;
  },
  livres() {
    seed = 8;
    let o = `<defs>${grad('mur', [[0, '#1f3b3d'], [1, '#2f5a55']])}${grad('table', [[0, '#b0733f'], [1, '#6d4022']])}${glow('halo', '#ffe3a1', 0.75)}${grad('abat', [[0, '#f7d58a'], [1, '#e9a94a']])}</defs>`;
    o += rect(0, 0, N, N, 'url(#mur)');
    for (let r = 0; r < 3; r++) {
      let x = 40;
      while (x < N - 60) { const w = between(26, 58), h = between(150, 215); o += rect(x, 270 + r * 265 - h, w, h, ['#7a3e3a', '#c29a55', '#3f6b7c', '#d8cbb0', '#56713f', '#8d5a7a'][Math.floor(rnd() * 6)], 'opacity=".55"'); x += w + 3; if (rnd() < 0.08) x += 70; }
      o += rect(0, 270 + r * 265, N, 18, '#8a5a33', 'opacity=".8"');
    }
    o += disc(980, 560, 620, 'url(#halo)') + rect(0, 1010, N, 390, 'url(#table)') + rect(0, 1010, N, 10, 'rgba(255,230,180,.4)');
    let y = 1130;
    for (const [w, h, c, dx] of [[640, 74, '#7d2f35', 0], [580, 62, '#e6d6b4', 26], [610, 82, '#22406e', -18], [520, 58, '#c08a3a', 34], [470, 66, '#3f6a4c', -8]]) {
      const x = 470 - w / 2 + dx; y -= h;
      o += rect(x, y, w, h, c, 'rx="7"') + rect(x + w - 34, y + 8, 30, h - 16, '#f6edd8') + rect(x + 44, y, 10, h, 'rgba(255,255,255,.28)') + rect(x + 66, y, 4, h, 'rgba(255,255,255,.28)') + rect(x, y + h - 9, w, 9, 'rgba(0,0,0,.16)');
    }
    o += `<g transform="translate(470 ${y - 6})">${shape('M0 -8 C-90 -70 -230 -64 -300 -30 L-300 14 C-230 -18 -90 -20 0 22 C90 -20 230 -18 300 14 L300 -30 C230 -64 90 -70 0 -8 Z', '#fbf4e2')}<path d="M0 -8 L0 22" stroke="#c9b893" stroke-width="5"/>${shape('M-300 14 C-230 -18 -90 -20 0 22 C90 -20 230 -18 300 14 L300 24 C230 -6 90 -8 0 34 C-90 -8 -230 -6 -300 24 Z', '#7d2f35')}</g>`;
    o += rect(1050, 620, 20, 500, '#d9b05c') + `<ellipse cx="1060" cy="1126" rx="130" ry="26" fill="#c2953f"/>` + shape('M930 420 L1190 420 L1290 660 L830 660 Z', 'url(#abat)') + `<ellipse cx="1060" cy="660" rx="230" ry="24" fill="#fff1c4"/>`;
    return o;
  },
  rizieres() {
    seed = 33;
    let o = `<defs>${grad('ciel', [[0, '#5aa0c8'], [1, '#f3ead0']])}${grad('brume', [[0, '#fff', 0], [1, '#fff', 0.55]])}</defs>`;
    o += rect(0, 0, N, N, 'url(#ciel)') + cloud(980, 230, 300, 'rgba(255,255,255,.8)') + cloud(330, 330, 200, 'rgba(255,255,255,.7)');
    o += hills(560, 80, 1.1, '#8fb0a6') + rect(0, 480, N, 220, 'url(#brume)') + hills(660, 60, 1.6, '#6f9a6a');
    const c = ['#a9c64f', '#86b244', '#c3d35c', '#6fa043', '#b4cc55', '#8ab548', '#cbd968', '#739f40'];
    for (let i = 0; i < 9; i++) {
      const y = 740 + i * i * 7.5 + i * 22, a = 24 + i * 8, p = i * 0.9;
      const line = dy => { let d = ''; for (let x = 0; x <= N; x += 25) d += ` L${x} ${f(y + dy + Math.sin(x / N * 5.2 + p) * a + Math.sin(x / N * 11 + p * 2) * a * 0.3)}`; return d; };
      o += shape(`M0 ${N}${line(0)} L${N} ${N} Z`, '#5b4a2c') + shape(`M0 ${N}${line(9 + i * 1.6)} L${N} ${N} Z`, c[i % 8]);
      if (i % 3 === 1) o += shape(`M0 ${f(y + 40)}${line(22 + i * 3)} L${N} ${f(y + 60)}${''} Z`, 'rgba(220,240,250,.22)');
    }
    for (const [x, y, s] of [[320, 752, 1.15], [500, 742, 0.8], [1060, 770, 1]]) o += `<g transform="translate(${x} ${y}) scale(${s})">${rect(-58, -96, 116, 100, '#b5573a')}${shape('M-78 -92 L0 -178 L78 -92 Z', '#6d3b2a')}${rect(-12, -42, 26, 46, '#4a2418')}${rect(-44, -74, 22, 24, '#fff0cf')}${rect(24, -74, 22, 24, '#fff0cf')}</g>`;
    return o;
  },
  diplomes() {
    seed = 17;
    let o = `<defs>${grad('ciel', [[0, '#1d5fae'], [0.7, '#8cc4ea'], [1, '#dff0f6']])}${glow('halo', '#fffbe6', 0.8)}</defs>`;
    o += rect(0, 0, N, N, 'url(#ciel)') + disc(1080, 330, 520, 'url(#halo)') + cloud(260, 520, 260, 'rgba(255,255,255,.75)') + cloud(1120, 760, 300, 'rgba(255,255,255,.7)');
    const skin = ['#8a5a3c', '#a06d48', '#74482f', '#96633f'];
    [[180, 780], [470, 850], [760, 800], [1050, 860], [1290, 790]].forEach(([x, s], i) => {
      const y = 1560, h = y - s * 0.92, k = skin[i % 4];
      for (const side of [-1, 1]) { const lift = 0.52 + 0.1 * ((i + (side > 0 ? 1 : 0)) % 3); o += `<path d="M${f(x + side * s * 0.17)} ${f(h + s * 0.12)} Q${f(x + side * s * 0.33)} ${f(h - s * 0.12)} ${f(x + side * s * 0.26)} ${f(h - s * lift)}" stroke="#202c60" stroke-width="${f(s * 0.1)}" fill="none" stroke-linecap="round"/>` + disc(x + side * s * 0.255, h - s * (lift + 0.06), s * 0.045, k); }
      o += shape(`M${x - s * 0.3} ${y} L${x - s * 0.23} ${h + s * 0.16} Q${x - s * 0.2} ${h + s * 0.03} ${x} ${h + s * 0.02} Q${x + s * 0.2} ${h + s * 0.03} ${x + s * 0.23} ${h + s * 0.16} L${x + s * 0.3} ${y} Z`, i % 2 ? '#25336f' : '#1b2552');
      o += shape(`M${f(x - s * 0.11)} ${f(h + s * 0.04)} L${x} ${f(h + s * 0.27)} L${f(x + s * 0.11)} ${f(h + s * 0.04)} L${f(x + s * 0.06)} ${f(h + s * 0.03)} L${x} ${f(h + s * 0.17)} L${f(x - s * 0.06)} ${f(h + s * 0.03)} Z`, '#d9b65c');
      o += rect(x - s * 0.04, h - s * 0.06, s * 0.08, s * 0.1, k) + `<ellipse cx="${x}" cy="${f(h - s * 0.13)}" rx="${f(s * 0.095)}" ry="${f(s * 0.12)}" fill="#1c1512"/>`;
    });
    for (const [x, y, s, a] of [[240, 220, 118, -18], [560, 130, 96, 14], [850, 300, 128, -8], [1180, 170, 104, 22], [420, 400, 84, 30], [1080, 480, 80, -26], [690, 480, 70, 10]]) o += cap(x, y, s, a);
    return o;
  },
  portrait() {
    // Buste détouré, sans visage.
    let o = `<defs>${grad('veste', [[0, '#2f3f80'], [1, '#1a2450']])}${grad('peau', [[0, '#a3704a'], [1, '#855536']], 1, 0)}${grad('chemise', [[0, '#fff'], [1, '#dfe3ee']])}</defs>`;
    o += shape('M120 1400 C130 1130 200 1010 420 950 L560 905 L840 905 L980 950 C1200 1010 1270 1130 1280 1400 Z', 'url(#veste)');
    o += shape('M560 905 L700 1180 L840 905 L790 860 L610 860 Z', 'url(#chemise)') + shape('M676 1010 L724 1010 L752 1330 L700 1400 L648 1330 Z', '#88704a') + shape('M660 962 L740 962 L726 1016 L674 1016 Z', '#a0875c');
    o += shape('M590 760 L810 760 L818 900 Q700 1010 582 900 Z', '#7a4c30') + `<ellipse cx="700" cy="590" rx="205" ry="262" fill="url(#peau)"/>` + `<ellipse cx="492" cy="610" rx="34" ry="58" fill="#8c5a3a"/><ellipse cx="908" cy="610" rx="34" ry="58" fill="#7d4f33"/>`;
    o += shape('M486 590 C452 330 560 240 700 236 C850 240 948 330 914 590 C900 520 880 470 850 440 C760 470 640 470 552 436 C520 470 498 520 486 590 Z', '#1b1411');
    o += shape('M420 950 L560 905 L680 1230 L560 1400 L470 1180 L520 1130 Z', '#24316a') + shape('M980 950 L840 905 L720 1230 L840 1400 L930 1180 L880 1130 Z', '#1f2b5d');
    return o + rect(960, 1140, 110, 62, 'rgba(255,255,255,.12)', 'rx="4"') + disc(420, 1130, 22, '#d9b65c');
  },
};

(async () => {
  const [out, ...only] = process.argv.slice(2);
  fs.mkdirSync(out, { recursive: true });
  const b = await chromium.launch();
  const page = await b.newPage({ viewport: { width: N, height: N } });
  for (const [name, draw] of Object.entries(PICTURES)) {
    if (only.length && !only.includes(name)) continue;
    const alpha = name === 'portrait';
    const grain = alpha ? '' : `<filter id="grain"><feTurbulence type="fractalNoise" baseFrequency=".8" numOctaves="2" seed="4"/><feColorMatrix values="0 0 0 0 .5 0 0 0 0 .5 0 0 0 0 .5 0 0 0 .5 0"/></filter><rect width="${N}" height="${N}" filter="url(#grain)" opacity=".10"/>`;
    await page.setContent(`<body style="margin:0;background:transparent"><svg xmlns="http://www.w3.org/2000/svg" width="${N}" height="${N}" viewBox="0 0 ${N} ${N}">${draw()}${grain}</svg></body>`);
    await page.screenshot(alpha ? { path: `${out}/${name}.png`, omitBackground: true } : { path: `${out}/${name}.jpg`, type: 'jpeg', quality: 82 });
  }
  await b.close();
})();
