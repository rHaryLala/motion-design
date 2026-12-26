//! La rétrospective : on traverse un nuage de photos, jusqu'à la grande image et l'année qui passe.

use super::*;
use crate::cloud;

const CARDS: [Picture; 13] = [
    Picture::FaceC,
    Picture::Church,
    Picture::Class,
    Picture::Baobabs,
    Picture::FaceA,
    Picture::Sport,
    Picture::Library,
    Picture::Fields,
    Picture::FaceD,
    Picture::Gate,
    Picture::Graduate,
    Picture::Road,
    Picture::FaceB,
];

pub fn retrospective(b: &mut Build, _: u32) {
    b.scene("La traversée", 10.0, Fill::solid(Color::BLACK), TransitionKind::Cut, Dir::Up);
    let (w, h, end) = (b.w, b.h, b.s.duration);
    b.backdrop(Picture::Campus, 1.0, 1.0).scale.keys =
        vec![key(0.0, vec2(1.0, 1.0), Ease::Out), key(end, vec2(1.28, 1.28), Ease::Linear)];
    b.veil(Fill::solid(Color::BLACK.alpha(80)));

    let l = b.text("2026", "Zilla Slab", 700, w.min(h) * 0.17, Color::WHITE, w / 2.0, h / 2.0);
    l.name = "Année".into();
    l.shadow = soft(140, 3.0, 26.0);
    l.depth = Some(1.0);
    let year = l.id;
    if let Kind::Text(t) = &mut l.kind {
        t.next = Some(Next { dur: 1.5, ..Next::after(&t.text, 7.0) });
    }

    let ratios = CARDS.map(|p| picture(p).image.width() as f32 / picture(p).image.height() as f32);
    let (travel, seats) = cloud::seats(&ratios, w, h);
    b.s.travel = travel;
    // Dans la liste, la plus proche est devant.
    for (i, (p, s)) in CARDS.into_iter().zip(seats).enumerate().rev() {
        let l = b.print(p, Mount::new(MountStyle::Full), s.size.x, s.size.y, s.pos.x, s.pos.y);
        l.name = format!("Carte {}", i + 1);
        l.depth = Some(s.depth);
        if let Kind::Image(k) = &mut l.kind {
            k.radius = cloud::round(s.size);
        }
    }
    b.sound(Sfx::LongWhoosh, 0.4, Hook::Enter(year), 0.7);
    b.sound(Sfx::Drop, 0.35, Hook::Exit(year), -1.8);
}
