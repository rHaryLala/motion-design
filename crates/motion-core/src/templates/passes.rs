//! Modèles construits autour d'une transition : l'année qui brûle, et le campus en pop-up.

use super::school::{BIG, BOLD, DEEP, duo};
use super::*;

const GOLD: Color = Color::hex(0xF7C52E);

/// Taille et hauteur du grand mot, pareilles dans les deux scènes : un chiffre se change en un autre.
fn year(b: &mut Build, s: &str, c: Color) -> u64 {
    let size = b.by(560.0, 660.0, 520.0);
    let (x, y) = (b.w / 2.0, b.h * b.by(0.43, 0.42, 0.42));
    let fit = b.w * 0.94;
    let l = b.text(s, BIG, 400, size, c, x, y);
    tune(l, Align::Center, 0.0, fit);
    l.shadow = soft(120, 14.0, 60.0);
    l.id
}

fn leave(b: &mut Build, kind: TransitionKind) {
    b.s.transition = Transition::of(kind);
}

/// L'année qui finit, en bleu et blanc comme un souvenir.
pub fn old_year(b: &mut Build, _: u32) {
    b.scene("L'année qui finit", 3.0, Fill::solid(DEEP), TransitionKind::Fire, Dir::Up);
    leave(b, TransitionKind::Fire);
    b.s.transition.dur = 1.5;
    let l = b.backdrop(Picture::Class, 1.02, 1.12);
    duo(l, DEEP, Color::hex(0x8FA6EA), 0.15);
    b.veil(Fill::linear(DEEP.alpha(70), DEEP.alpha(225), 90.0));
    year(b, "2026", Color::WHITE);
    b.s.layers.last_mut().unwrap().enter = Some(Motion::new(Preset::ZoomOut, 0.55).delay(0.05));
    b.hit(Sfx::Impact, 0.8, 0.0);
    let (x, y, size) = (b.w / 2.0, b.h * b.by(0.62, 0.755, 0.715), b.by(58.0, 60.0, 50.0));
    let l = b.text("Merci pour cette belle année", BOLD, 600, size, Color::WHITE, x, y);
    l.enter = Some(Motion::new(Preset::Slide, 0.7).by(Unit::Word, 0.6).delay(0.45));
    b.cut(Sfx::Fire, 1.0);
    b.cut(Sfx::Riser, 0.45);
}

/// L'année qui commence : elle est déjà là quand le feu s'écarte.
pub fn new_year(b: &mut Build, _: u32) {
    b.scene("L'année qui commence", 4.2, Fill::solid(BLUE), TransitionKind::Fade, Dir::Up);
    b.backdrop(Picture::Campus, 1.14, 1.02);
    b.veil(Fill::linear(BLUE.alpha(20), DEEP.alpha(215), 90.0));
    year(b, "2027", GOLD);
    let l = b.s.layers.last_mut().unwrap();
    l.scale.keys = vec![key(0.0, vec2(1.0, 1.0), Ease::Out), key(0.32, vec2(1.09, 1.09), Ease::Smooth), key(0.9, vec2(1.0, 1.0), Ease::Smooth)];
    let (x, y, size) = (b.w / 2.0, b.h * b.by(0.62, 0.755, 0.715), b.by(74.0, 78.0, 62.0));
    let l = b.text("Bonne et heureuse année !", BOLD, 800, size, Color::WHITE, x, y);
    l.shadow = soft(130, 4.0, 18.0);
    l.enter = Some(Motion::new(Preset::Slide, 0.75).by(Unit::Word, 0.6).delay(0.3));
    b.hit(Sfx::Whoosh, 0.5, 0.0);
    let (size, y) = (b.by(220.0, 160.0, 160.0), b.h * b.by(0.78, 0.89, 0.875));
    let l = b.logo(size, x, y);
    l.enter = Some(Motion::new(Preset::Pop, 0.5).delay(1.2));
    b.hit(Sfx::Pop, 0.5, 0.0);
}

/// Une personne surgit sur la photo d'avant, puis son décor et son mot arrivent.
pub fn popup(b: &mut Build, i: u32) {
    let (word, back, who, tall) = [
        ("BIENVENUE", b.by(Picture::Church, Picture::Gate, Picture::Gate), None, 0.0),
        ("APPRENDS", Picture::Library, Some(Picture::Student), 0.86),
        ("JOUE", Picture::Court, Some(Picture::Player), 0.88),
        ("RÉUSSIS", Picture::Campus, Some(Picture::Laureate), 0.86),
    ][i as usize % 4];
    let last = i == 3;
    b.scene(word, if last { 3.4 } else { 2.0 }, Fill::solid(DEEP), TransitionKind::Popup, Dir::Up);
    leave(b, TransitionKind::Popup);
    let l = b.backdrop(back, 1.04, 1.12);
    if who.is_some() {
        duo(l, DEEP, Color::hex(0xA9BCF5), 0.1);
    }
    b.veil(Fill::linear(BLUE.alpha(60), DEEP.alpha(170), 90.0));
    let (w, h) = (b.w, b.h);
    // Large, le mot se lit à côté de la personne ; haut ou carré, au-dessus d'elle.
    let (x, y, size) = match who {
        Some(_) => (w * b.by(0.5, 0.33, 0.5), h * b.by(0.2, 0.5, 0.18), b.by(330.0, 440.0, 280.0)),
        None => (w / 2.0, h * b.by(0.3, 0.42, 0.46), b.by(330.0, 380.0, 290.0)),
    };
    let fit = w * if who.is_some() { b.by(0.92, 0.54, 0.92) } else { 0.92 };
    let l = b.text(word, BIG, 400, size, if who.is_some() { GOLD } else { Color::WHITE }, x, y);
    tune(l, Align::Center, 4.0, fit);
    l.shadow = soft(110, 8.0, 40.0);
    if let Some(p) = who {
        l.enter = Some(Motion::new(Preset::Slide, 0.4).delay(0.02));
        let h2 = h * b.by(tall * 0.78, tall, tall * 0.86);
        // Les pieds, ou le bas du buste, sortent de l'image.
        b.cutout(p, h2, w * b.by(0.5, 0.76, 0.5), h * 1.02 - h2 / 2.0).name = "Personne".into();
    } else {
        l.enter = Some(Motion::new(Preset::ZoomOut, 0.5));
        b.hit(Sfx::Impact, 0.7, 0.0);
        let size = b.by(54.0, 56.0, 48.0);
        let l = b.text("sur notre campus", BOLD, 600, size, Color::WHITE, x, h * b.by(0.4, 0.61, 0.6));
        l.enter = Some(Motion::new(Preset::Slide, 0.6).by(Unit::Word, 0.6).delay(0.3));
    }
    if last {
        let size = b.by(200.0, 170.0, 150.0);
        let (x, y) = (b.by(w * 0.84, w * 0.09, w * 0.87), b.by(h * 0.92, h * 0.85, h * 0.89));
        b.logo(size, x, y).enter = Some(Motion::new(Preset::Pop, 0.5).delay(0.8));
        b.hit(Sfx::Ding, 0.5, 0.0);
    } else {
        b.cut(Sfx::Pop, 0.9);
    }
}
