//! Un modèle posé sur une vidéo : elle continue dessous, image pour image, avec sa voix.

use motion_core::audio::Mix;
use motion_core::render::{Options, render};
use motion_core::{
    Color, Cue, Fill, Hook, ImageProps, Kind, Layer, Mount, MountStyle, Project, Scene, Sfx, ShapeKind, ShapeProps, Sound, Take, TransitionKind, Video, cue, templates,
    vec2,
};
use std::path::Path;
use std::sync::Arc;

fn dot(id: u64, name: &str, a: f64, b: f64) -> Layer {
    let kind = Kind::Shape(ShapeProps::new(ShapeKind::Ellipse, 20.0, 20.0));
    Layer { pos: vec2(20.0, 20.0).into(), fill: Fill::solid(Color::hex(0xFF0000)), ..Layer::new(id, name, kind, a, b) }
}

/// Deux secondes de film, avec leur son.
fn film() -> Project {
    let mut p = Project::empty("film", 160, 96);
    p.next_id = 100;
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos/fragments.mp4");
    p.videos.insert(50, Arc::new(Video::open(&file).unwrap()));
    let kind = Kind::Image(ImageProps { video: Some(Take::default()), ..ImageProps::new(50, vec2(160.0, 96.0)) });
    let mut s = Scene::new(10, "Scène", 2.0, Fill::solid(Color::BLACK));
    s.layers = vec![Layer { pos: vec2(80.0, 48.0).into(), ..Layer::new(1, "film", kind, 0.0, 2.0) }];
    p.scenes.push(s);
    p
}

/// Un modèle de `n` scènes de 0,4 s : une photo d'exemple, et un rond devant.
fn model(n: u64) -> Project {
    let mut p = Project::empty("modèle", 160, 96);
    p.next_id = 100;
    let photo = p.keep_asset(templates::sample());
    for i in 0..n {
        let kind = Kind::Image(ImageProps { mount: Some(Mount::new(MountStyle::Full)), ..ImageProps::new(photo, vec2(160.0, 96.0)) });
        let mut s = Scene::new(10 + i, "Modèle", 0.4, Fill::solid(Color::hex(0x00FF00)));
        let back = Layer { pos: vec2(80.0, 48.0).into(), away: 2.0, ..Layer::new(20 + i, "Photo de fond", kind, 0.0, 0.4) };
        s.layers = vec![back, dot(30 + i, "Rond du modèle", 0.0, 0.4)];
        s.transition.kind = TransitionKind::Fade;
        p.scenes.push(s);
    }
    p
}

fn shot(p: &Project, t: f64) -> Vec<u8> {
    render(p, t, &Options::fit(p, 160)).data().to_vec()
}

/// Écart moyen dans la moitié droite, loin des ronds.
fn gap(a: &[u8], b: &[u8]) -> f32 {
    let far = |i: &usize| i / 4 % 160 >= 60;
    let all: Vec<f32> = (0..a.len()).filter(far).map(|i| (a[i] as f32 - b[i] as f32).abs()).collect();
    all.iter().sum::<f32>() / all.len() as f32
}

fn sound(p: &Project) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; 2 * motion_core::audio::RATE as usize];
    Mix::new(p).read(0, &mut out);
    out
}

#[test]
fn the_film_goes_on_under_the_model() {
    let (before, mut p) = (film(), film());
    let ids = p.lay(model(1), 0.7, true);
    for i in 0..19 {
        let t = 0.05 + 0.1 * i as f64;
        assert!(gap(&shot(&before, t), &shot(&p, t)) < 0.5, "à {t:.2} s, le film a sauté");
    }
    // Le film prend la place du fond et de la photo, sans être coupé.
    let names: Vec<&str> = ids.iter().map(|id| p.layer(*id).unwrap().name.as_str()).collect();
    assert_eq!(names, ["Rond du modèle"]);
    assert_eq!((p.duration(), p.layer(1).unwrap().end), (2.0, 2.0));
}

#[test]
fn a_model_that_outlasts_the_film_goes_on_alone() {
    let mut p = film();
    p.lay(model(1), 1.8, true);
    assert!((p.duration() - 2.2).abs() < 1e-6);
    let px = |t: f64| shot(&p, t)[(48 * 160 + 100) * 4 + 1];
    let photo = shot(&model(1), 0.2);
    assert!(gap(&shot(&film(), 1.9), &shot(&p, 1.9)) < 0.5 && gap(&photo, &shot(&p, 2.1)) < 0.5, "{}", px(2.1));
}

#[test]
fn the_voice_does_not_notice() {
    let (before, mut p) = (film(), film());
    p.lay(model(2), 0.613, true);
    let (a, b) = (sound(&before), sound(&p));
    assert!(a.iter().flatten().any(|v| v.abs() > 0.05));
    let worst = a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-4, "écart de {worst}");
}

#[test]
fn sounds_stay_with_what_they_were_tied_to() {
    let mut p = film();
    p.scenes[0].layers.push(dot(2, "nom", 0.5, 1.8));
    let (a, hit) = cue::ready(Sfx::Pop);
    let audio = p.keep_audio(a.clone());
    let mut add = |on: Hook| {
        let id = p.new_id();
        let mut s = Sound::cue(id, audio, &a, hit, 0.0);
        s.cue = s.cue.map(|c| Cue { on: Some(on), ..c });
        p.sounds.push(s);
        id
    };
    let (came, left, after) = (add(Hook::Enter(2)), add(Hook::Exit(2)), add(Hook::Scene(10)));
    p.scenes.push(Scene::new(11, "Suite", 1.0, Fill::solid(Color::BLACK)));
    p.place_cues();
    let at = |p: &Project, id: u64| p.sounds.iter().find(|s| s.id == id).unwrap().struck().unwrap();
    let was = [came, left, after].map(|id| at(&p, id));
    p.lay(model(1), 0.9, true);
    for (id, was) in [came, left, after].into_iter().zip(was) {
        assert!((at(&p, id) - was).abs() < 0.02, "{was} devient {}", at(&p, id));
    }
}

