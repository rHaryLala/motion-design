//! Un modèle posé sur une vidéo : elle continue dessous, image pour image, avec sa voix.

use motion_core::audio::Mix;
use motion_core::render::{Options, render};
use motion_core::{
    Camera, Color, Cue, Fill, Follow, Hook, ImageProps, Key, Kind, Layer, Mount, MountStyle, Pose, Project, Scene, Sfx, ShapeKind, ShapeProps, Sound, Take, TransitionKind,
    Video, cue, templates, vec2,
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
    assert_eq!(p.lay(model(1), 0, 0.7), Some(1));
    assert_eq!(p.scenes.len(), 3);
    let long: Vec<f64> = p.scenes.iter().map(|s| (s.duration * 1000.0).round() / 1000.0).collect();
    assert_eq!(long, [0.7, 0.4, 0.9]);
    assert!(p.scenes[..2].iter().all(|s| s.transition.kind == TransitionKind::Cut));
    for i in 0..19 {
        let t = 0.05 + 0.1 * i as f64;
        assert!(gap(&shot(&before, t), &shot(&p, t)) < 0.5, "à {t:.2} s, le film a sauté");
    }
    // Le film prend la place et la profondeur de la photo ; la photo n'est plus là.
    let s = &p.scenes[1];
    assert_eq!(s.layers.len(), 2);
    assert_eq!((s.layers[0].name.as_str(), s.layers[0].away), ("film", 2.0));
    assert_eq!(s.layers[1].name, "Rond du modèle");
    let ids: Vec<u64> = p.scenes.iter().flat_map(|s| s.layers.iter().map(|l| l.id).chain([s.id])).collect();
    assert!(ids.iter().enumerate().all(|(i, a)| !ids[..i].contains(a)), "{ids:?}");
}

#[test]
fn the_voice_does_not_notice() {
    let (before, mut p) = (film(), film());
    p.lay(model(2), 0, 0.613).unwrap();
    assert_eq!(p.scenes.len(), 4);
    let (a, b) = (sound(&before), sound(&p));
    assert!(a.iter().flatten().any(|v| v.abs() > 0.05));
    let worst = a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-4, "écart de {worst}");
}

#[test]
fn a_late_model_starts_earlier_and_a_long_one_is_refused() {
    let mut p = film();
    assert_eq!(p.lay(model(1), 0, 1.9), Some(1));
    assert_eq!(p.scenes.len(), 2);
    assert!((p.scenes[0].duration - 1.6).abs() < 1e-6 && (p.duration() - 2.0).abs() < 1e-6);
    // Tout au début, il n'y a pas de scène vide avant.
    let mut p = film();
    assert_eq!(p.lay(model(1), 0, 0.1), Some(0));
    assert!((p.scenes[0].duration - 0.4).abs() < 1e-6 && (p.duration() - 2.0).abs() < 1e-6);
    // Un reste trop court pour une scène va avec le modèle.
    let mut p = film();
    assert_eq!(p.lay(model(1), 0, 1.5), Some(1));
    assert!(p.scenes.len() == 2 && (p.scenes[1].duration - 0.5).abs() < 1e-6 && (p.scenes[1].layers[0].end - 0.5).abs() < 1e-6);
    let mut p = film();
    let same = p.clone();
    assert_eq!(p.lay(model(6), 0, 0.0), None);
    assert!(p == same, "un refus ne change rien");
    // Sans vidéo dessous, il n'y a rien sur quoi le poser.
    let mut p = model(1);
    assert_eq!(p.lay(model(1), 0, 0.0), None);
}

#[test]
fn what_was_already_there_stays_in_front_and_unfilmed() {
    let mut p = film();
    let moved = Layer { opacity: motion_core::Anim { v: 1.0, keys: vec![Key { t: 0.0, v: 0.0, ease: Default::default() }, Key { t: 1.0, v: 1.0, ease: Default::default() }] }, ..dot(2, "nom", 0.5, 1.5) };
    p.scenes[0].layers.push(moved);
    // Un rond accroché à un objet du film, lui, reste dans le film.
    p.scenes[0].layers.push(Layer { follow: Some(Follow { on: 1, marks: Vec::new(), grow: false }), ..dot(3, "étiquette", 0.0, 2.0) });
    p.lay(model(1), 0, 0.7).unwrap();
    let names = |i: usize| p.scenes[i].layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names(0), ["film", "nom", "étiquette"]);
    assert_eq!(names(1), ["film", "Rond du modèle", "nom", "étiquette"]);
    assert_eq!(names(2), ["film", "nom", "étiquette"]);
    let l = &p.scenes[1].layers[2];
    assert!(l.still && l.start == 0.0 && (l.end - 0.4).abs() < 1e-6);
    assert!((l.opacity.at(0.0) - p.scenes[0].layers[1].opacity.at(0.2)).abs() < 1e-3, "son fondu continue");
    for s in &p.scenes {
        let tag = s.layers.last().unwrap();
        assert_eq!(tag.follow.as_ref().unwrap().on, s.layers[0].id);
        assert!(!tag.still);
    }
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
    p.lay(model(1), 0, 0.9).unwrap();
    for (id, was) in [came, left, after].into_iter().zip(was) {
        assert!((at(&p, id) - was).abs() < 0.02, "{was} devient {}", at(&p, id));
    }
}

#[test]
fn a_camera_already_there_keeps_its_way() {
    let mut p = film();
    let key = |t: f64, z: f32| Key { t, v: Pose { z, ..Pose::default() }, ease: motion_core::Ease::Linear };
    let path = motion_core::Anim { v: Pose::default(), keys: vec![key(0.0, 0.0), key(2.0, 0.4)] };
    p.scenes[0].camera = Some(Camera { path, ..Camera::default() });
    let before = p.clone();
    p.lay(model(1), 0, 0.7).unwrap();
    for (t, i) in [(0.3, 0), (1.3, 2), (1.9, 2)] {
        let lt = t - p.scene_start(i);
        let (a, b) = (before.scenes[0].camera.as_ref().unwrap().at(t, 2.0), p.scenes[i].camera.as_ref().unwrap().at(lt, p.scenes[i].duration));
        assert!((a.z - b.z).abs() < 1e-3, "{t} : {} puis {}", a.z, b.z);
    }
}
