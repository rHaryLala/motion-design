//! Une photo dans son cadre : jamais étirée, et le cadre ne bouge pas quand elle change.

use motion_core::render::{Options, render};
use motion_core::{Asset, Color, Fill, ImageProps, Kind, Layer, Mount, MountStyle, Project, Scene, vec2};
use std::sync::Arc;
use tiny_skia::Pixmap;

const GREEN: [u8; 3] = [0, 128, 0];

/// Damier rouge et bleu, carreaux de 20 pixels, dans une image `w` × `h`.
fn checks(w: u32, h: u32) -> Asset {
    let mut pm = Pixmap::new(w, h).unwrap();
    for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        d.copy_from_slice(if (x / 20 + y / 20) % 2 == 0 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
    }
    Asset::decode("damier.png", pm.encode_png().unwrap()).unwrap()
}

/// Cadre de 400 × 500 au milieu d'un fond vert de 1000 × 1000.
fn framed(a: Asset, m: Option<Mount>) -> Project {
    let mut p = Project::empty("t", 1000, 1000);
    p.next_id = 10;
    p.assets.insert(9, Arc::new(a));
    let size = vec2(400.0, 500.0);
    let kind = Kind::Image(ImageProps { mount: m, ..ImageProps::new(9, size) });
    let mut l = Layer::new(1, "photo", kind, 0.0, 5.0);
    l.pos = vec2(500.0, 500.0).into();
    let mut s = Scene::new(2, "s", 5.0, Fill::solid(Color::hex(0x008000)));
    s.layers.push(l);
    p.scenes.push(s);
    p
}

fn mount(style: MountStyle) -> Mount {
    Mount { tape: false, ..Mount::new(style) }
}

fn shot(p: &Project) -> Pixmap {
    render(p, 1.0, &Options::fit(p, 1000))
}

fn at(pm: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let c = pm.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue()]
}

fn photo(c: [u8; 3]) -> bool {
    // Entre deux carreaux, le rouge et le bleu se mélangent.
    c[1] < 40 && c[0] as u32 + c[2] as u32 > 200
}

/// Longueurs moyennes des carreaux, en largeur et en hauteur, au milieu de l'image.
fn tiles(pm: &Pixmap) -> (f32, f32) {
    let run = |get: &dyn Fn(u32) -> [u8; 3]| {
        let cuts: Vec<u32> = (381..620).filter(|i| (get(*i)[0] > 128) != (get(i - 1)[0] > 128)).collect();
        (cuts[cuts.len() - 1] - cuts[0]) as f32 / (cuts.len() - 1) as f32
    };
    (run(&|x| at(pm, x, 507)), run(&|y| at(pm, 507, y)))
}

#[test]
fn a_framed_photo_is_never_stretched_and_never_moves_the_frame() {
    for (w, h) in [(600, 200), (200, 600), (400, 500), (300, 300)] {
        for (style, name) in MountStyle::ALL {
            let pm = shot(&framed(checks(w, h), Some(mount(style))));
            let (a, b) = tiles(&pm);
            assert!((a / b - 1.0).abs() < 0.05, "{name} {w}×{h} : carreaux de {a} × {b}");
            // Rien ne dépasse du cadre, et le cadre est plein.
            assert_eq!(at(&pm, 296, 500), GREEN, "{name} {w}×{h}");
            assert_eq!(at(&pm, 500, 753), GREEN, "{name} {w}×{h}");
            // Un pinceau ne va pas jusque dans les coins.
            let corners = [(340, 340), (660, 340), (500, 620)];
            for (x, y) in if style == MountStyle::Brush { [(500, 480); 3] } else { corners } {
                assert!(photo(at(&pm, x, y)), "{name} {w}×{h} en {x},{y} : {:?}", at(&pm, x, y));
            }
        }
    }
}

#[test]
fn paper_shows_around_the_photo() {
    let white = |c: [u8; 3]| c.iter().all(|v| *v > 220);
    let pm = shot(&framed(checks(400, 500), Some(mount(MountStyle::Polaroid))));
    // Un polaroid a plus de papier en bas qu'en haut.
    assert!(white(at(&pm, 500, 258)) && white(at(&pm, 500, 740)) && white(at(&pm, 500, 700)));
    let pm = shot(&framed(checks(400, 500), Some(mount(MountStyle::Border))));
    assert!(white(at(&pm, 305, 500)) && photo(at(&pm, 500, 715)));
    // Une déchirure n'est pas droite : le bord du papier varie le long du côté.
    let pm = shot(&framed(checks(400, 500), Some(mount(MountStyle::Torn))));
    let edge: Vec<u32> = (300..700).map(|y| (290..500).find(|x| at(&pm, *x, y)[0] > 128).unwrap()).collect();
    let (lo, hi) = (edge.iter().min().unwrap(), edge.iter().max().unwrap());
    assert!((4..40).contains(&(hi - lo)), "bord entre {lo} et {hi}");
}

#[test]
fn tape_holds_the_photo_and_follows_it() {
    let m = Mount { tape: true, ..mount(MountStyle::Polaroid) };
    let mut p = framed(checks(400, 500), Some(m));
    // Le scotch dépasse en haut du cadre.
    assert_ne!(at(&shot(&p), 500, 240), GREEN);
    p.scenes[0].layers[0].pos = vec2(300.0, 500.0).into();
    let pm = shot(&p);
    assert_eq!(at(&pm, 500, 240), GREEN);
    assert_ne!(at(&pm, 300, 240), GREEN);
}

#[test]
fn the_shown_part_is_chosen() {
    // Rouge à gauche, bleu à droite.
    let mut pm = Pixmap::new(1200, 300).unwrap();
    for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        d.copy_from_slice(if i % 1200 < 600 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
    }
    let png = pm.encode_png().unwrap();
    let show = |x: f32, zoom: f32| {
        let a = Asset::decode("t.png", png.clone()).unwrap();
        shot(&framed(a, Some(Mount { x, zoom, ..mount(MountStyle::Full) })))
    };
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let (left, middle, right) = (show(-1.0, 1.0), show(0.0, 1.0), show(1.0, 1.0));
    assert_eq!((at(&left, 310, 500), at(&left, 690, 500)), (red, red));
    assert_eq!((at(&middle, 310, 500), at(&middle, 690, 500)), (red, blue));
    assert_eq!((at(&right, 310, 500), at(&right, 690, 500)), (blue, blue));
    // Une valeur folle, lue dans un fichier abîmé, ne sort pas de l'image.
    assert_eq!(at(&show(f32::NAN, 0.0), 310, 500), red);
}

#[test]
fn clicking_in_a_framed_photo_finds_the_right_place() {
    let p = framed(checks(1200, 300), Some(Mount { x: 1.0, ..mount(MountStyle::Full) }));
    let l = &p.scenes[0].layers[0];
    // Le cadre 4:5 montre 240 pixels de large, à droite de l'image.
    let (u, v) = motion_core::scene::picture_at(l, 0.0, (1200.0, 300.0), (-200.0, 0.0)).unwrap();
    assert!((u - 0.8).abs() < 1e-3 && (v - 0.5).abs() < 1e-3, "{u} {v}");
    let free = framed(checks(400, 500), None);
    let (u, v) = motion_core::scene::picture_at(&free.scenes[0].layers[0], 0.0, (400.0, 500.0), (-100.0, 125.0)).unwrap();
    assert!((u - 0.25).abs() < 1e-3 && (v - 0.75).abs() < 1e-3, "{u} {v}");
    let q = framed(checks(400, 500), Some(mount(MountStyle::Polaroid)));
    assert!(motion_core::scene::picture_at(&q.scenes[0].layers[0], 0.0, (400.0, 500.0), (0.0, 245.0)).is_none());
}

#[test]
fn projects_without_frames_do_not_mention_them() {
    let p = framed(checks(400, 500), None);
    let s = p.to_json().unwrap();
    assert!(!s.contains("mount"));
    assert!(Project::from_json(&s).unwrap() == p);
    let q = framed(checks(400, 500), Some(Mount::new(MountStyle::Torn)));
    assert!(Project::from_json(&q.to_json().unwrap()).unwrap() == q);
}

#[test]
fn a_sheet_can_be_cut_to_show_a_whole_picture() {
    for (style, name) in MountStyle::ALL {
        for (w, h) in [(1600.0, 900.0), (1080.0, 1920.0), (500.0, 500.0)] {
            let m = Mount::new(style);
            let (sw, sh) = m.around(w, h);
            let part = m.part(m.window(motion_core::geom::Box2::centered(sw, sh)), w, h);
            let all = part[0].abs() + part[1].abs() + (part[2] - 1.0).abs() + (part[3] - 1.0).abs();
            assert!(all < 1e-3, "{name} {w}×{h} : {part:?}");
        }
    }
}
