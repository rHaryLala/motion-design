//! Un bruitage doit tomber quand le calque est là pour l'œil : on le vérifie sur les images elles-mêmes.

use motion_core::cue::{arrives, leaves};
use motion_core::presets::{Motion, Preset, Unit};
use motion_core::render::{Options, render};
use motion_core::*;

fn title(preset: Preset, unit: Unit, out: bool) -> Project {
    let mut p = Project::empty("t", 480, 270);
    let mut s = Scene::new(1, "s", 4.0, Fill::solid(Color::WHITE));
    let mut l = Layer::new(2, "t", Kind::Text(TextProps::new("TITRE", "Inter", 800, 90.0)), 0.5, 3.5);
    l.pos = vec2(240.0, 135.0).into();
    l.fill = Fill::solid(Color::hex(0x000000));
    let m = Some(Motion { unit, ..Motion::new(preset, 1.0) });
    if out { l.exit = m } else { l.enter = m }
    s.layers.push(l);
    p.scenes.push(s);
    p
}

/// Part du titre qui n'est pas à sa place, à l'instant `t`.
fn away(p: &Project, t: f64) -> f64 {
    let o = Options::fit(p, 480);
    let (now, rest) = (render(p, t, &o), render(p, 2.0, &o));
    let ink: f64 = rest.data().iter().map(|v| 255.0 - *v as f64).sum();
    now.data().iter().zip(rest.data()).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / ink
}

#[test]
fn the_strong_moment_falls_when_half_of_the_title_is_in_place() {
    for preset in Preset::ALL {
        let unit = if preset == Preset::Typewriter { Unit::Letter } else { Unit::Whole };
        for (out, glide) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut p = title(preset, unit, out);
            let l = &mut p.scenes[0].layers[0];
            for m in [&mut l.enter, &mut l.exit].into_iter().flatten() {
                m.glide = glide;
            }
            let l = &p.scenes[0].layers[0];
            let t = if out { leaves(l, 4.0) } else { arrives(l) };
            if preset == Preset::Typewriter {
                // La première lettre, à l'entrée.
                assert!(out || t == 0.5);
                continue;
            }
            if preset == Preset::Flash {
                // Le bruit tombe avec le blanc, qui jaillit d'un coup.
                assert!(if out { 3.5 - t < 0.1 } else { t - 0.5 < 0.1 });
                continue;
            }
            if preset == Preset::Bounce {
                assert!(away(&p, t) < 0.3, "{:.2}", away(&p, t));
                continue;
            }
            // Un dixième de l'animation avant, il voyage encore ; un dixième après, il est en place.
            let (far, near) = if out { (t + 0.1, t - 0.1) } else { (t - 0.1, t + 0.1) };
            let (a, b) = (away(&p, far), away(&p, near));
            assert!(a > 0.45 && b < 0.6, "{} (sortie : {out}, fluide : {glide}) : {a:.2} puis {b:.2}", preset.label());
        }
    }
}
