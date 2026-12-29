//! Scènes Zurcher pensées pour la caméra : une photo ouverte en deux, trois personnes à trois distances,
//! et un vol entre les photos du campus.

use super::school::{BIG, BLACK, BOLD, DEEP, PAPER, boxed, duo, hatch, hollow, letters, mono, slide};
use super::*;
use crate::camera::{Camera, Focus, Pose};

impl Build<'_> {
    /// Un mouvement tout prêt. `focus` : les calques nets, et quand.
    pub(super) fn film(&mut self, make: Make, blur: f32, focus: &[(f64, u64)]) {
        let focus = focus.iter().map(|&(t, on)| Focus { t, on }).collect();
        self.s.camera = Some(Camera { make: Some(make), blur, focus, ..Camera::default() });
    }
}

impl Build<'_> {
    /// Un trajet libre : ses images clés, dans l'ordre.
    pub(super) fn fly(&mut self, path: &[(f64, Pose, Ease)], blur: f32, focus: &[(f64, u64)]) {
        let keys: Vec<Key<Pose>> = path.iter().map(|&(t, v, ease)| Key { t, v, ease }).collect();
        let focus = focus.iter().map(|&(t, on)| Focus { t, on }).collect();
        self.s.camera = Some(Camera { path: Anim { v: keys[0].v, keys }, blur, focus, ..Camera::default() });
    }
}

/// Un cadre vide, au trait.
fn frame_box(b: &mut Build, size: f32, x: f32, y: f32, at: f32) {
    let l = b.shape("Cadre", ShapeKind::Rect, size, size, PAPER, x, y);
    hollow(l, PAPER, size * 0.1);
    l.enter = enter(Preset::Pop, 0.4, at);
}

/// Une photo ouverte en deux : son décor, un titre géant, puis les joueurs.
pub fn tournament(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Le titre", 4.4, Fill::solid(BLACK), TransitionKind::Panel, Dir::Left);
    b.s.transition.dur = 0.4;
    let full = |x: f32| Mount { x, ..Mount::new(MountStyle::Full) };
    let crop = b.by(-0.72, 0.0, -0.95);
    let back = b.print(Picture::Court, full(crop), w, h, w / 2.0, h / 2.0);
    back.name = "Fond des joueurs".into();
    let back = back.id;
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    b.veil(Fill::linear(Color::hex(0x05070F).alpha(110), Color::hex(0x05070F).alpha(190), 90.0));
    b.plane(1.3);
    // Le même mot, plein puis vide, du ciel jusqu'au sol : on le lit entre les joueurs.
    let rows: &[(f32, f32, bool)] = b.by(&[(330.0, 420.0, true), (720.0, 420.0, false), (1110.0, 420.0, false)], &[(345.0, 620.0, true)], &[(265.0, 390.0, true)]);
    // En large, la dernière lettre reste à gauche du dernier joueur.
    let (right, wide) = b.by((0.0, 0.82), (8.0, 0.8), (0.0, 0.82));
    let mut title = 0;
    for (i, &(y, size, solid)) in rows.iter().enumerate() {
        let l = b.text("TOURNOI", BIG, 400, size, Color::WHITE, w / 2.0 + right, y);
        tune(l, Align::Center, 0.0, w * wide);
        if !solid {
            hollow(l, Color::WHITE.alpha(170), 4.0);
        }
        l.enter = letters(Preset::Reveal, 0.7, 0.15 + 0.2 * i as f32);
        if i == 0 {
            title = l.id;
            b.hit(Sfx::Impact, 0.6, 0.0);
        }
        b.plane(0.7 + 0.12 * i as f32);
    }
    // Les joueurs sont posés un peu bas : le titre garde de l'air au-dessus des têtes.
    let (down, k) = b.by((330.0, 1.0), (118.0, 1.08), (170.0, 1.0));
    let l = b.print(Picture::Players, full(crop), w * k, h * k, w / 2.0, h / 2.0 + down);
    l.name = "Joueurs".into();
    if let Kind::Image(i) = &mut l.kind {
        (i.cut.mode, i.look.contrast) = (CutMode::Auto, 0.08);
    }
    let (front, asset) = (l.id, if let Kind::Image(i) = &l.kind { i.asset } else { 0 });
    b.plane(0.0);
    for l in &mut b.s.layers {
        if let Kind::Image(i) = &mut l.kind
            && l.id == back
        {
            i.back_of = Some(BackOf { layer: front, asset });
        }
    }
    let (x, y, bw, bh, size) = b.by((62.0, 1540.0, 760.0, 150.0, 78.0), (1090.0, 850.0, 700.0, 132.0, 70.0), (60.0, 900.0, 640.0, 120.0, 64.0));
    boxed(b, "SAMEDI 00 MOIS", BOLD, 900, size, (PAPER, BLUE), x, y, bw, bh, 1.5);
    b.hit(Sfx::Whip, 0.4, 0.0);
    boxed(b, "LIEU DE L'ÉVÉNEMENT", BOLD, 700, size * 0.46, (BLACK, PAPER), x, y + bh * 0.5 + size * 0.5, bw * 0.72, size, 1.75);
    b.plane(-0.12);
    let (x, y, s) = b.by((1010.0, 1800.0, 170.0), (110.0, 960.0, 190.0), (1010.0, 1010.0, 130.0));
    let l = b.shape("Carré", ShapeKind::Rect, s, s, BLUE, x, y);
    l.enter = enter(Preset::Pop, 0.4, 0.35);
    b.plane(-0.4);
    let (x, y, s) = b.by((985.0, 130.0, 120.0), (1810.0, 120.0, 130.0), (1000.0, 90.0, 90.0));
    frame_box(b, s, x, y, 0.5);
    b.plane(-0.3);
    let force = b.by(0.185, 0.35, 0.31);
    b.film(Make { force, ..Make::new(Move::Orbit) }, 0.45, &[(0.0, title), (1.2, front)]);
    b.cut(Sfx::Whip, 0.5);
}

/// Trois personnes à trois distances : la mise au point va de l'une à l'autre. À remplacer par tes diplômés.
pub fn trio(b: &mut Build, _: u32) {
    let (w, h) = (b.w, b.h);
    b.scene("Diplômés", 5.2, Fill::solid(BLACK), TransitionKind::Panel, Dir::Up);
    b.s.transition.dur = 0.4;
    let (x, y, pw, ph) = b.by((540.0, 1480.0, w, 880.0), (1500.0, 540.0, 840.0, h), (770.0, 540.0, 620.0, h));
    let dir = b.by(Dir::Up, Dir::Left, Dir::Left);
    let l = b.shape("Panneau", ShapeKind::Rect, pw, ph, BLUE, x, y);
    l.enter = slide(Preset::Wipe, 0.45, dir, 0.0);
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    b.plane(1.6);
    let (x, y, hw, hh) = b.by((300.0, 420.0, 640.0, 640.0), (420.0, 560.0, 760.0, 620.0), (240.0, 420.0, 480.0, 460.0));
    hatch(b, Color::hex(0x6A6A70), x, y, hw, hh, 84, 4, 0.1);
    b.plane(1.45);
    let (y, size) = b.by((370.0, 420.0), (310.0, 580.0), (215.0, 390.0));
    let l = b.text("DIPLÔMÉS", BIG, 400, size, PAPER, w / 2.0, y);
    tune(l, Align::Center, 0.0, w * 0.83);
    l.enter = letters(Preset::Reveal, 0.65, 0.1);
    let title = l.id;
    b.hit(Sfx::Impact, 0.6, 0.0);
    b.plane(0.7);
    // Du plus loin au plus proche. Taille, puis milieu.
    let people = [Picture::Student, Picture::Laureate, Picture::Graduated];
    let spots = b.by([(1240.0, 255.0), (1090.0, 850.0), (860.0, 520.0)], [(860.0, 420.0), (800.0, 1500.0), (700.0, 985.0)], [(760.0, 220.0), (680.0, 870.0), (540.0, 540.0)]);
    let mut ids = [0; 3];
    for (i, (p, (ph, x))) in people.into_iter().zip(spots).enumerate() {
        let l = b.cutout(p, ph, x, h - ph / 2.0 + 6.0);
        l.name = format!("Personne {}", i + 1);
        mono(l, 0.18);
        l.shadow = Some(Shadow { color: Color::BLACK.alpha(110), offset: vec2(-10.0, 8.0), blur: 44.0 });
        l.enter = Some(Motion::new(Preset::Whip, 0.65).dir(Dir::Up).amount(0.6).delay(0.2 + 0.12 * i as f32));
        ids[i] = l.id;
        b.plane([0.45, 0.08, -0.28][i]);
    }
    let (x, y, k) = b.by((60.0, 1580.0, 1.0), (110.0, 850.0, 1.0), (54.0, 880.0, 0.8));
    boxed(b, "FÉLICITATIONS", BOLD, 900, 72.0 * k, (PAPER, BLUE), x, y, 720.0 * k, 130.0 * k, 3.1);
    b.hit(Sfx::Whip, 0.4, 0.0);
    boxed(b, "PROMOTION 20XX", BOLD, 700, 38.0 * k, (BLACK, PAPER), x, y + 102.0 * k, 430.0 * k, 74.0 * k, 3.35);
    b.plane(-0.34);
    let force = b.by(0.2, 0.33, 0.32);
    b.film(Make { force, ..Make::new(Move::Orbit) }, 0.75, &[(0.0, title), (0.9, ids[0]), (1.8, ids[1]), (2.7, ids[2])]);
    b.cut(Sfx::Whoosh, 0.45);
}

/// La caméra file entre les photos, de part et d'autre, jusqu'au titre qui l'attend au bout.
pub fn flight(b: &mut Build, _: u32) {
    let (w, h, end) = (b.w, b.h, 6.8);
    b.scene("Le vol", end, Fill::solid(Color::hex(0x08080B)), TransitionKind::Panel, Dir::Up);
    // Distance du titre au départ, et à l'arrivée.
    let (far, near) = (3.95, 1.05);
    let l = b.print(Picture::Campus, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
    l.name = "Photo de fond".into();
    duo(l, Color::hex(0x040405), Color::hex(0x6B7488), 0.15);
    b.plane(4.0);

    // Le titre est composé tel qu'on le voit à l'arrivée ; au départ, il est tout petit au loin.
    let k = near / far;
    let to = |x: f32, y: f32| (w / 2.0 + (x - w / 2.0) * k, h / 2.0 + (y - h / 2.0) * k);
    let (ys, size) = b.by(([610.0, 880.0, 1085.0, 1230.0], 190.0), ([235.0, 480.0, 712.0, 868.0], 232.0), ([225.0, 455.0, 645.0, 775.0], 186.0));
    let (x, y) = to(w / 2.0, ys[0]);
    let l = b.logo(b.by(300.0, 230.0, 210.0) * k, x, y);
    l.enter = Some(Motion::new(Preset::ZoomOut, 0.6).delay(4.4));
    let (x, y) = to(w / 2.0, ys[1]);
    let l = b.text("BIENVENUE", "Inter Tight", 900, size * k, Color::WHITE, x, y);
    tune(l, Align::Center, -35.0, w * 0.92 * k);
    let title = l.id;
    let (x, y) = to(w / 2.0, ys[2]);
    let (bw, bh) = (size * 5.0 * k, size * 0.95 * k);
    b.shape("Bloc de couleur", ShapeKind::Rect, bw, bh, BLUE, x, y);
    let l = b.text("SUR LE CAMPUS", "Inter Tight", 900, size * 0.62 * k, Color::WHITE, x, y);
    tune(l, Align::Center, -25.0, bw * 0.92);
    let (x, y) = to(w / 2.0, ys[3]);
    let l = b.text("UNIVERSITÉ ADVENTISTE ZURCHER", BOLD, 700, b.by(38.0, 40.0, 36.0) * k, Color::WHITE, x, y);
    tune(l, Align::Center, 220.0, w * 0.88 * k);
    l.enter = Some(Motion::new(Preset::Fade, 0.8).by(Unit::Letter, 0.55).delay(4.7));
    b.plane(far - 1.0);
    b.sound(Sfx::Impact, 0.5, Hook::Enter(title), 4.2);

    use Picture::*;
    let photos = [Class, Campus, FaceA, Library, Road, Church, FaceC, Gate, FaceD, Sport];
    // Du plus loin au plus proche ; le couloir est plus haut que large en vertical.
    let (pw, ph, side, lift) = b.by((0.98, 0.78, 0.5, 0.27), (0.6, 0.375, 0.45, 0.055), (0.8, 0.6, 0.47, 0.13));
    let mut ids = [0; 10];
    for (i, p) in photos.into_iter().enumerate().rev() {
        let (s, d) = (if i % 2 == 0 { -1.0 } else { 1.0 }, 0.42 + 0.27 * i as f32);
        let place = |x: f32, y: f32| (w / 2.0 + x * w / d, h / 2.0 + y * w / d);
        let (x, y) = place(s * (side + 0.03 * (i % 3) as f32), ((i * 2 + i / 2) % 4) as f32 * lift - 1.5 * lift);
        // Un visage se montre debout.
        let (pw, ph) = if matches!(p, FaceA | FaceC | FaceD) { (pw * 0.66, ph * 1.36) } else { (pw, ph) };
        let l = b.print(p, Mount::new(MountStyle::Full), pw * w / d, ph * w / d, x, y);
        l.name = format!("Photo {}", i + 1);
        l.tilt_y = (s * 38.0).into();
        match i % 3 {
            1 => mono(l, 0.2),
            2 => duo(l, DEEP, Color::hex(0x7FA0FF), 0.3),
            _ => {}
        }
        ids[i] = l.id;
        b.plane(d - 1.0);
        if i % 3 == 0 {
            // Un éclat de bleu au passage.
            let d = d - 0.12;
            let (x, y) = (w / 2.0 + s * side * 0.56 * w / d, h / 2.0 - s * lift.max(0.17) * w / d);
            let l = b.shape("Barre", ShapeKind::Rect, 0.07 * w / d, 0.24 * w / d, BLUE, x, y);
            l.tilt_y = (s * 38.0).into();
            b.plane(d - 1.0);
        }
    }
    for (i, t) in [(0, 0.05), (3, 1.0), (6, 1.9)] {
        b.sound(Sfx::Whoosh, 0.35, Hook::Enter(ids[i]), t);
    }

    // Allure constante, puis elle freine en arrivant : la vitesse est la même de part et d'autre de chaque image clé.
    let stop = far - near;
    let pose = |x: f32, z: f32, pan: f32, roll: f32| Pose { x, z, pan, roll, ..Pose::default() };
    let v = stop / 3.8;
    let path = [
        (0.0, pose(-0.03, 0.0, -5.0, -2.0), Ease::Linear),
        (1.1, pose(0.06, v * 1.1, 8.0, 3.0), Ease::Linear),
        (2.15, pose(-0.045, v * 2.15, -6.0, -2.5), Ease::Linear),
        (3.2, pose(-0.018, v * 3.2, -2.2, -0.9), Ease::Out),
        (5.0, pose(0.0, stop, 0.0, 0.0), Ease::Linear),
        (end, pose(0.0, stop + 0.03, 0.0, 0.0), Ease::Linear),
    ];
    b.fly(&path, 0.4, &[(0.0, ids[3]), (0.9, ids[6]), (1.8, ids[9]), (2.6, title)]);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::geom::Box2;
    use crate::scene::{content_area, layer_proj};

    const FILMED: [&str; 6] = ["Événement", "Tournoi", "Campus en vol", "Journal du campus", "Histoire", "Diplômés"];

    fn filmed() -> impl Iterator<Item = (&'static str, Aspect, Project)> {
        FILMED.into_iter().flat_map(|n| {
            let t = ALL.iter().find(|t| t.name == n).unwrap();
            Aspect::ALL.map(|(a, _)| (n, a, (t.build)(a)))
        })
    }

    /// Boîte d'un calque telle que la caméra la montre.
    pub fn shown(p: &Project, s: &Scene, l: &Layer, t: f64) -> Box2 {
        let lens = p.lens(s, l, t).unwrap();
        let (q, a) = (layer_proj(p, l, t - l.start), content_area(l, t - l.start));
        let mut b = Box2::EMPTY;
        for (x, y) in a.corners() {
            let (x, y) = lens.over(q.map(x, y), p.center());
            b.add(x, y);
        }
        b
    }

    #[test]
    fn every_scene_is_filmed_with_real_depth() {
        for (n, a, p) in filmed() {
            for s in &p.scenes {
                assert!((s.camera.is_some() && s.travel <= 0.0), "{n} {a:?} : « {} » n'a pas de caméra", s.name);
                let mut far: Vec<f32> = s.layers.iter().filter(|l| !l.still).map(|l| l.away).collect();
                far.sort_by(f32::total_cmp);
                far.dedup();
                assert!(far.len() >= 4 || s.name == "Une information", "{n} {a:?} : « {} » est plate", s.name);
            }
        }
    }

    #[test]
    fn the_camera_keeps_the_words_in_sight() {
        let mut out = Vec::new();
        for (n, a, p) in filmed() {
            let (w, h) = (p.width as f32, p.height as f32);
            for s in &p.scenes {
                for l in &s.layers {
                    // Une écriture à la main, en fond, peut sortir un peu.
                    if !matches!(&l.kind, Kind::Text(t) if t.font != "Caveat") {
                        continue;
                    }
                    let from = if s.name == "Le vol" { 4.8 } else { cue::arrives(l).max(s.duration * 0.4) };
                    let mut worst = 0f32;
                    for i in 0..=8 {
                        let t = from + (s.duration - from) * i as f64 / 8.0;
                        let b = shown(&p, s, l, t);
                        // Au-dessus et au-dessous des lettres, la ligne a de l'air.
                        let air = b.h() * 0.17;
                        worst = worst.max(w * 0.012 - b.x0).max(b.x1 - w * 0.988).max(-b.y0 - air).max(b.y1 - h - air);
                    }
                    if worst > 0.0 {
                        out.push(format!("{n} {a:?} « {} » sort de {worst:.0}", l.name));
                    }
                }
            }
        }
        assert!(out.is_empty(), "\n{}", out.join("\n"));
    }

    #[test]
    fn a_new_photo_can_take_the_place_of_the_players() {
        let (_, _, p) = filmed().find(|f| f.0 == "Tournoi").unwrap();
        let of = |name: &str| p.scenes[0].layers.iter().find(|l| l.name == name).unwrap();
        let (Kind::Image(back), Kind::Image(front)) = (&of("Fond des joueurs").kind, &of("Joueurs").kind) else { panic!() };
        assert_eq!(back.back_of, Some(BackOf { layer: of("Joueurs").id, asset: front.asset }));
        assert!(p.assets[&front.asset].has_holes() && !p.assets[&back.asset].has_holes());
        assert!(back.mount.is_some() && front.mount.is_some() && front.cut.mode == CutMode::Auto);
    }
}
