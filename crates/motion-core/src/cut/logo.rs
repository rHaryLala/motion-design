//! Un logo tel qu'on le reçoit : son fond clair et uni, et sa version claire pour un décor sombre.

use crate::Within;
use super::backdrop;
use crate::model::Color;
use tiny_skia::Pixmap;

/// Écart toléré dans un fond « uni » : un JPEG y laisse du bruit.
const NOISE: u8 = 22;
/// Largeur du bord adouci, en points.
const EDGE: usize = 2;

fn far(p: &[u8], c: Color) -> u8 {
    p[0].abs_diff(c.r).max(p[1].abs_diff(c.g)).max(p[2].abs_diff(c.b))
}

/// Couleur du fond, si l'image est pleine et que son tour est clair et uni. Un logo coupé au plus juste touche les bords.
fn plain(img: &Pixmap) -> Option<Color> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 8 || h < 8 {
        return None;
    }
    let bg = backdrop(img);
    // Un fond sombre ou coloré fait partie du dessin : le blanc qu'il porte ne se verrait plus sans lui.
    if bg.r.min(bg.g).min(bg.b) < 215 {
        return None;
    }
    let at = |x: usize, y: usize| &img.data()[(y * w + x) * 4..][..4];
    let rim = (0..w).flat_map(|x| [at(x, 0), at(x, h - 1)]).chain((0..h).flat_map(|y| [at(0, y), at(w - 1, y)]));
    let odd = rim.filter(|p| p[3] < 250 || far(p, bg) > NOISE).count();
    let all = 2 * (w + h);
    (odd * 50 <= all || odd * 10 <= all * 4 && flat(img, Some(bg))).then_some(bg)
}

/// Points voisins de `i`, dans une image de `w` × `h`.
fn around(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten()
}

/// Gagne de proche en proche les points où `ok` est vrai, à partir de `next`. Rend ceux qui sont pris.
fn spread(mut next: Vec<usize>, taken: &mut [bool], (w, h): (usize, usize), ok: impl Fn(usize) -> bool) -> Vec<usize> {
    next.retain(|i| ok(*i) && !std::mem::replace(&mut taken[*i], true));
    let mut n = 0;
    while n < next.len() {
        for j in around(next[n], w, h) {
            if ok(j) && !std::mem::replace(&mut taken[j], true) {
                next.push(j);
            }
        }
        n += 1;
    }
    next
}

/// Le tour de l'image.
fn rim(w: usize, h: usize) -> Vec<usize> {
    (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1])).collect()
}

/// La même image sans son fond, ou `None` si elle n'en a pas un qu'on puisse retirer. Le creux d'une lettre s'en va
/// aussi ; un médaillon blanc qui porte un dessin reste blanc.
pub fn free(img: &Pixmap) -> Option<Pixmap> {
    let bg = plain(img)?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let src = img.data();
    let like = |i: usize| far(&src[i * 4..], bg) <= NOISE;
    let mut out = vec![false; w * h];
    spread(rim(w, h), &mut out, (w, h), like);
    // Le dessin qui touche le dehors : les lettres d'un nom, mais pas celles d'un médaillon.
    let mut outer = vec![false; w * h];
    let coast = (0..w * h).filter(|i| !like(*i) && around(*i, w, h).any(|j| out[j])).collect();
    let drawn = spread(coast, &mut outer, (w, h), |i| !like(i));
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in drawn {
        (x0, y0, x1, y1) = (x0.min(i % w), y0.min(i / w), x1.max(i % w + 1), y1.max(i / w + 1));
    }
    let most = x1.saturating_sub(x0) * y1.saturating_sub(y0) * 12 / 100;
    let mut seen = out.clone();
    for i in 0..w * h {
        if seen[i] || !like(i) {
            continue;
        }
        let hole = spread(vec![i], &mut seen, (w, h), like);
        if hole.len() <= most && hole.iter().all(|i| around(*i, w, h).all(|j| like(j) || outer[j])) {
            hole.into_iter().for_each(|i| out[i] = true);
        }
    }
    let gone = out.iter().filter(|o| **o).count();
    // Rien à garder, ou rien à retirer.
    if gone * 200 > w * h * 199 || gone * 50 < w * h {
        return None;
    }
    let mut new = img.clone();
    let data = new.data_mut();
    for (i, o) in out.iter().enumerate() {
        if *o {
            data[i * 4..][..4].fill(0);
            continue;
        }
        let (x, y) = (i % w, i / w);
        let near = |r: usize| (y.saturating_sub(r)..(y + r + 1).min(h)).flat_map(move |v| (x.saturating_sub(r)..(x + r + 1).min(w)).map(move |u| v * w + u));
        if !near(EDGE).any(|j| out[j]) {
            continue;
        }
        // Au bord, chaque point mélange le fond et le dessin : on retrouve la part de chacun.
        let full = near(EDGE + 1).filter(|j| !out[*j]).map(|j| far(&src[j * 4..], bg)).max().unwrap_or(255);
        let a = (far(&src[i * 4..], bg) as f32 / full.max(1) as f32).clamp(0.0, 1.0);
        for (d, b) in data[i * 4..][..3].iter_mut().zip([bg.r, bg.g, bg.b]) {
            *d = (*d as f32 - (1.0 - a) * b as f32).within(0.0, a * 255.0).round() as u8;
        }
        data[i * 4 + 3] = (a * 255.0).round() as u8;
        let top = data[i * 4 + 3];
        data[i * 4..][..3].iter_mut().for_each(|d| *d = (*d).min(top));
    }
    Some(new)
}

/// Part de clarté d'un point, de 0 à 255, sans sa transparence.
fn luma(p: &[u8]) -> f32 {
    (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) * 255.0 / p[3].max(1) as f32
}

/// Version claire d'un logo déjà détouré : ce qui est sombre et touche le dehors passe en blanc, le reste garde sa
/// couleur. `None` si rien n'en a besoin : un écusson noir qui porte des lettres blanches reste comme il est.
pub fn bright(img: &Pixmap) -> Option<Pixmap> {
    const DARK: f32 = 78.0;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let src = img.data();
    let at = |i: usize| &src[i * 4..][..4];
    // Un rouge vif se voit sur du noir, même s'il est peu clair.
    let seen_on_black = |p: &[u8]| (luma(p) + p[0].max(p[1]).max(p[2]) as f32 * 255.0 / p[3].max(1) as f32) / 2.0;
    let dark = |i: usize| at(i)[3] > 8 && seen_on_black(at(i)) < DARK;
    let void = |i: usize| at(i)[3] <= 8;
    let mut new = img.clone();
    let (mut seen, mut done, mut all) = (vec![false; w * h], 0, 0);
    for i in 0..w * h {
        all += !void(i) as usize;
        if seen[i] || !dark(i) {
            continue;
        }
        let part = spread(vec![i], &mut seen, (w, h), dark);
        // À quelques points de là, pour enjamber le bord adouci.
        let (mut free, mut light) = (0, 0);
        for j in &part {
            let (x, y) = ((j % w) as i32, (j / w) as i32);
            for (dx, dy) in [(3, 0), (-3, 0), (0, 3), (0, -3)] {
                let (x, y) = (x + dx, y + dy);
                let k = (y * w as i32 + x) as usize;
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || void(k) {
                    free += 1;
                } else if at(k)[3] > 200 && luma(at(k)) > 165.0 {
                    light += 1;
                }
            }
        }
        if free == 0 || light * 6 > free {
            continue;
        }
        done += part.len();
        for j in part {
            let a = at(j)[3] as f32 / 255.0;
            let v = ((250.0 - luma(at(j)) * 0.35) * a).round() as u8;
            new.data_mut()[j * 4..][..3].fill(v.min(at(j)[3]));
        }
    }
    (done * 25 > all).then_some(new)
}

/// Vrai si l'image, hors de son fond, ne tient qu'en quelques aplats : un logo, pas une photo.
pub fn graphic(img: &Pixmap) -> bool {
    flat(img, plain(img))
}

fn flat(img: &Pixmap, bg: Option<Color>) -> bool {
    let mut bins = vec![0u32; 1000];
    let mut all = 0u32;
    // Quarante mille points suffisent ; un pas impair évite de lire toujours les mêmes colonnes.
    for p in img.data().chunks_exact(4).step_by((img.pixels().len() / 40_000) | 1) {
        if p[3] < 250 || bg.is_some_and(|c| far(p, c) <= NOISE) {
            continue;
        }
        all += 1;
        bins[(p[0] as usize / 26) * 100 + (p[1] as usize / 26) * 10 + p[2] as usize / 26] += 1;
    }
    bins.sort_unstable_by_key(|n| std::cmp::Reverse(*n));
    all > 0 && bins[..6].iter().sum::<u32>() * 10 >= all * 6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logo_cropped_to_its_edges_loses_its_background_too() {
        let whole = name();
        // Coupé au ras du « O » à gauche, en haut et en bas.
        let mut tight = Pixmap::new(300, 120).unwrap();
        for y in 0..120 {
            tight.data_mut()[y * 1200..][..1200].copy_from_slice(&whole.data()[((y + 20) * 600 + 30) * 4..][..1200]);
        }
        let p = free(&tight).unwrap();
        assert_eq!((at(&p, 2, 2)[3], at(&p, 60, 60)[3], at(&p, 10, 60)[3]), (0, 0, 255));
    }

    #[test]
    fn a_red_part_is_never_whitened() {
        let mut p = Pixmap::new(200, 60).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 200, i / 200);
            if (10..50).contains(&y) && x % 100 > 20 {
                d.copy_from_slice(if x < 100 { &[200, 16, 46, 255] } else { &[20, 20, 22, 255] });
            }
        }
        let b = bright(&p).unwrap();
        assert_eq!((at(&b, 60, 30), at(&b, 160, 30)[0] > 230), ([200, 16, 46, 255], true));
    }

    /// Un anneau bleu au centre blanc, sur un fond `bg` avec un peu de bruit.
    fn ring(bg: u8, noise: u8) -> Pixmap {
        let mut p = Pixmap::new(200, 120).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let r = ((i % 200) as f32 - 100.0).hypot((i / 200) as f32 - 60.0);
            let blue = (50.5 - r).clamp(0.0, 1.0) * (r - 29.5).clamp(0.0, 1.0);
            let back = bg - (i * 7919 % (noise as usize + 1)) as u8;
            let mix = |c: f32| (c * blue + back as f32 * (1.0 - blue)).round() as u8;
            d.copy_from_slice(&[mix(35.0), mix(46.0), mix(101.0), 255]);
        }
        p
    }

    fn at(p: &Pixmap, x: usize, y: usize) -> [u8; 4] {
        p.data()[(y * p.width() as usize + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn a_plain_background_goes_and_the_inside_stays() {
        for noise in [0, 12] {
            let p = free(&ring(255, noise)).unwrap();
            assert_eq!(at(&p, 2, 2)[3], 0);
            assert_eq!(at(&p, 199, 60)[3], 0);
            let c = at(&p, 100, 60);
            assert!(c[3] == 255 && c[0] > 235, "l'intérieur blanc est troué : {c:?}");
            assert_eq!(at(&p, 60, 60), [35, 46, 101, 255]);
        }
    }

    #[test]
    fn the_edge_keeps_no_white_halo() {
        let p = free(&ring(255, 0)).unwrap();
        for d in p.data().chunks_exact(4).enumerate().filter(|(i, d)| {
            let r = ((i % 200) as f32 - 100.0).hypot((i / 200) as f32 - 60.0);
            r > 45.0 && d[3] > 30
        }) {
            // Rendue pleine, la couleur du bord est celle du dessin.
            let red = d.1[0] as f32 * 255.0 / d.1[3] as f32;
            assert!(red < 80.0, "{:?}", d.1);
            assert!(d.1[0] <= d.1[3] && d.1[2] <= d.1[3]);
        }
    }

    #[test]
    fn what_is_not_a_plain_light_background_is_left_alone() {
        assert!(free(&ring(20, 0)).is_none(), "fond sombre");
        assert!(free(&Pixmap::new(50, 50).unwrap()).is_none(), "image vide");
        let mut white = Pixmap::new(50, 50).unwrap();
        white.fill(tiny_skia::Color::WHITE);
        assert!(free(&white).is_none(), "tout blanc");
        assert!(free(&Pixmap::new(3, 3).unwrap()).is_none());
        // Un dégradé, comme le ciel d'une photo.
        let mut sky = Pixmap::new(100, 100).unwrap();
        for (i, d) in sky.data_mut().chunks_exact_mut(4).enumerate() {
            d.copy_from_slice(&[255 - (i / 100) as u8, 255 - (i % 100) as u8, 255, 255]);
        }
        assert!(free(&sky).is_none(), "dégradé");
        assert!(free(&free(&ring(255, 0)).unwrap()).is_none(), "déjà détouré");
    }

    /// Un nom : un « O » et un « I », noirs, puis un médaillon rouge et blanc qui porte un point noir.
    fn name() -> Pixmap {
        let mut p = Pixmap::new(600, 160).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % 600) as f32, (i / 600) as f32);
            let from = |cx: f32| (x - cx).hypot(y - 80.0);
            let black = (30.0..60.0).contains(&from(90.0)) || (200.0..230.0).contains(&x) && (20.0..140.0).contains(&y) || from(450.0) < 10.0;
            let red = (45.0..70.0).contains(&from(450.0));
            d.copy_from_slice(if black { &[18, 18, 20, 255] } else if red { &[200, 20, 40, 255] } else { &[255; 4] });
        }
        p
    }

    #[test]
    fn the_hollow_of_a_letter_goes_but_a_white_badge_stays() {
        let p = free(&name()).unwrap();
        assert_eq!(at(&p, 90, 80)[3], 0, "le creux du O est resté");
        assert_eq!(at(&p, 480, 80), [255; 4], "le médaillon est troué");
        assert_eq!(at(&p, 450, 80), [18, 18, 20, 255]);
    }

    #[test]
    fn a_dark_name_turns_white_and_the_rest_keeps_its_colours() {
        let p = bright(&free(&name()).unwrap()).unwrap();
        assert!(at(&p, 215, 80)[0] > 230 && at(&p, 45, 80)[0] > 230, "le nom est resté noir");
        assert_eq!(at(&p, 500, 80)[..3], [200, 20, 40]);
        // Le point est posé sur du blanc : il doit rester noir.
        assert_eq!(at(&p, 450, 80)[0], 18);
        assert_eq!(at(&p, 90, 80)[3], 0);
        // Rien à éclaircir dans un logo déjà clair, ni dans un écusson noir aux lettres blanches.
        assert!(bright(&p).is_none());
        assert!(bright(&crate::templates::logo().image).is_none());
        let mut badge = Pixmap::new(200, 200).unwrap();
        for (i, d) in badge.data_mut().chunks_exact_mut(4).enumerate() {
            let r = ((i % 200) as f32 - 100.0).hypot((i / 200) as f32 - 100.0);
            let white = i % 200 / 12 % 3 == 1 && r < 70.0;
            d.copy_from_slice(if white { &[255; 4] } else if r < 95.0 { &[10, 10, 12, 255] } else { &[0; 4] });
        }
        assert!(bright(&badge).is_none());
    }

    #[test]
    fn a_logo_is_told_from_a_photo() {
        assert!(graphic(&ring(255, 8)));
        assert!(graphic(&crate::templates::logo().image));
        for photo in ["etudiants.jpg", "campus.jpg", "visage1.jpg", "livres.jpg"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/pictures").join(photo);
            let bytes = std::fs::read(path).unwrap();
            assert!(!graphic(&crate::Asset::decode(photo, bytes).unwrap().image), "{photo}");
        }
    }
}
