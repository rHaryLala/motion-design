//! L'étalonnage d'un calque : ce qu'on lui ajoute, copie ou fait suivre.

use crate::doc::Doc;
use motion_core::grade::cameras;
use motion_core::grade::looks::LOOKS;
use motion_core::grade::{self, Finish, Grade, Lut, Recipe, SHAPES, Shape, Step, Zone, cube};
use motion_core::video::Mark;
use motion_core::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Vrai pour ce qui peut s'étalonner.
pub fn gradable(l: &Layer) -> bool {
    matches!(l.kind, Kind::Image(_) | Kind::Adjust(_))
}

impl Doc {
    /// Ce qu'on étalonne à cet instant : ce qui est choisi, sinon ce qui remplit l'image, sinon ce qui est devant.
    pub fn grade_target(&self, now: f64) -> Option<u64> {
        if let Some(l) = self.layer().filter(|l| gradable(l) && l.active_at(now)) {
            return Some(l.id);
        }
        let seen: Vec<&Layer> = self.scene().layers.iter().filter(|l| l.visible && gradable(l) && l.active_at(now)).collect();
        let full = seen.iter().rev().find(|l| matches!(l.kind, Kind::Image(_)) && scene::covers(&self.project, l, now - l.start));
        full.or(seen.last()).map(|l| l.id)
    }

    /// Ce qui est peint pour dire où agit une correction.
    pub fn set_zone_touches(&mut self, id: u64, step: usize, touches: Vec<Touch>) {
        let mut g = self.grade_of(id);
        if let Some(c) = g.steps.get_mut(step).and_then(|s| s.zone.who.as_mut()) {
            c.touches = touches;
            self.set_grade(id, g);
        }
    }

    /// Tout ce qui peut s'étalonner, dans l'ordre de la vidéo.
    pub fn gradables(&self) -> Vec<u64> {
        let mut all: Vec<&Layer> = self.scene().layers.iter().filter(|l| gradable(l)).collect();
        all.sort_by(|a, b| a.start.total_cmp(&b.start));
        all.into_iter().map(|l| l.id).collect()
    }

    pub fn grade_of(&self, id: u64) -> Grade {
        self.scene().layer(id).and_then(Layer::grade).cloned().unwrap_or_default()
    }

    /// Un étalonnage où rien n'est réglé n'est pas gardé.
    pub fn set_grade(&mut self, id: u64, g: Grade) {
        let Some(l) = self.scene_mut().layer_mut(id).filter(|l| !l.locked) else { return };
        match &mut l.kind {
            Kind::Image(i) => i.grade = Some(Box::new(g)).filter(|g| !g.is_empty()),
            Kind::Adjust(a) => **a = g,
            _ => {}
        }
    }

    /// Change avec ce que montre la vignette d'un clip.
    pub fn look_mark(&self, id: u64) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        // Pendant un geste, celle d'avant suffit.
        let p = self.before();
        if let Some(l) = p.scenes[0].layer(id).or(self.scene().layer(id)) {
            (l.start.to_bits(), l.end.to_bits()).hash(&mut h);
            if let Kind::Image(i) = &l.kind {
                i.asset.hash(&mut h);
            }
            serde_json::to_string(&l.grade()).unwrap_or_default().hash(&mut h);
        }
        h.finish()
    }

    /// Le même projet, sans l'étalonnage de ce calque.
    pub fn ungraded(&self, id: u64) -> Project {
        let mut p = self.project.clone();
        if let Some(g) = p.scenes[0].layer_mut(id).filter(|l| l.grade().is_some()).and_then(Layer::grade_mut) {
            g.on = false;
        }
        p
    }

    /// Ce calque seul, sur du vide, pour en mesurer les couleurs. Un calque d'étalonnage se mesure avec tout le reste.
    pub fn alone_for_colours(&self, id: u64) -> Project {
        let mut p = self.project.clone();
        (p.captions, p.grain) = (None, 0.0);
        if self.scene().layer(id).is_some_and(|l| matches!(l.kind, Kind::Image(_))) {
            p.scenes[0].layers.retain(|l| l.id == id);
            p.scenes[0].background = Fill::none();
            p.scenes[0].layers.iter_mut().for_each(|l| (l.follow, l.shadow, l.glow) = (None, None, None));
        }
        p
    }

    /// Fait suivre à une forme l'objet sur lequel elle est posée. Reposée ailleurs, elle le retrouve à partir d'ici.
    pub fn follow_shape(&mut self, id: u64, step: usize, shape: usize, now: f64) -> Result<(), &'static str> {
        const NO: &str = "Seule une forme posée sur une vidéo peut suivre un objet";
        let l = self.scene().layer(id).filter(|l| l.take().is_some()).ok_or(NO)?;
        let t = (now - l.start).clamp(0.0, l.len());
        let near = self.video_of(l).map(|v| 0.5 / v.rate()).ok_or(NO)?;
        let mut g = self.grade_of(id);
        let s = g.steps.get_mut(step).and_then(|s| s.zone.shapes.get_mut(shape)).ok_or(NO)?;
        let (c, _) = scene::shape_center(&self.project, l, t, s);
        if !(0.0..=1.0).contains(&c.0) || !(0.0..=1.0).contains(&c.1) {
            return Err("Pose d'abord le milieu de la forme sur l'objet");
        }
        let (x, y) = follow::original(&self.project, l, t, c);
        let m = Mark { at: follow::moment(&self.project, l, t).t, x, y };
        s.at = vec2(0.0, 0.0);
        match s.marks.iter_mut().find(|k| (k.at - m.at).abs() < near) {
            Some(k) => *k = m,
            None => s.marks.push(m),
        }
        self.set_grade(id, g);
        Ok(())
    }
}

/// Une forme qui ne suit plus rien reste où elle est.
pub fn let_go(p: &Project, l: &Layer, now: f64, s: &mut Shape) {
    let (c, k) = scene::shape_center(p, l, (now - l.start).clamp(0.0, l.len()), s);
    (s.at, s.size) = (vec2(c.0, c.1), vec2(s.size.x * k, s.size.y * k));
    s.marks.clear();
}

/// Ajoute une correction après celle-ci, et donne son rang.
pub fn add(g: &mut Grade, after: usize, s: Step) -> Option<usize> {
    if g.steps.len() >= grade::MOST {
        return None;
    }
    let at = if g.steps.is_empty() { 0 } else { (after + 1).min(g.steps.len()) };
    g.steps.insert(at, s);
    Some(at)
}

/// La correction qui porte le style : un des nôtres, ou un fichier « .cube ».
pub fn style_at(g: &Grade) -> Option<usize> {
    g.steps.iter().position(|s| s.recipe.lut.is_some() || LOOKS.iter().any(|l| l.name == s.name))
}

/// Pose un style. Il remplace celui d'avant, et garde les corrections faites à la main.
pub fn dress(g: &mut Grade, look: usize) -> Option<usize> {
    let mut new = LOOKS[look].grade();
    wear(g, new.steps.remove(0), new.finish)
}

/// Pareil, avec un style venu d'un fichier.
pub fn dress_lut(g: &mut Grade, name: &str, id: u64) -> Option<usize> {
    let mut s = Step::new(name);
    s.recipe.lut = Some(Lut { id, force: 1.0 });
    wear(g, s, Finish::default())
}

fn wear(g: &mut Grade, step: Step, finish: Finish) -> Option<usize> {
    let old = style_at(g);
    let worn = old.and_then(|i| LOOKS.iter().find(|l| l.name == g.steps[i].name)).map(|l| l.grade().finish);
    let at = match old {
        Some(i) => {
            g.steps[i] = step;
            i
        }
        None => add(g, usize::MAX - 1, step)?,
    };
    // Une finition réglée à la main reste.
    if g.finish == Finish::default() || Some(g.finish) == worn {
        g.finish = finish;
    }
    Some(at)
}

/// Ôte le style, avec la finition qu'il avait apportée.
pub fn undress(g: &mut Grade) {
    let Some(i) = style_at(g) else { return };
    let s = g.steps.remove(i);
    if LOOKS.iter().any(|l| l.name == s.name && l.grade().finish == g.finish) {
        g.finish = Finish::default();
    }
}

// ------------------------------------------------------------ mes styles

/// Un fichier « .cube » gardé pour tous les projets.
pub struct Style {
    pub path: PathBuf,
    pub name: String,
    pub cube: Option<Arc<grade::Cube>>,
}

impl Style {
    pub fn new(path: PathBuf, cube: Option<Arc<grade::Cube>>) -> Style {
        Style { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path, cube }
    }
}

pub fn styles_dir() -> PathBuf {
    crate::app::data_dir().unwrap_or_else(std::env::temp_dir).join("styles")
}

pub fn is_cube(p: &Path) -> bool {
    // Un Mac laisse des fichiers « ._nom » dans les archives : ils ne contiennent rien.
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cube")) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("._"))
}

/// Tous les styles de ces fichiers et de ces dossiers, par ordre alphabétique.
pub fn cubes(from: &[PathBuf]) -> Vec<PathBuf> {
    let mut left: Vec<(PathBuf, u32)> = from.iter().map(|p| (p.clone(), 0)).collect();
    let mut out = Vec::new();
    while let Some((p, deep)) = left.pop() {
        if !p.is_dir() {
            out.extend(Some(p).filter(|p| is_cube(p)));
        } else if deep < 6 && !p.is_symlink() {
            left.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| (e.path(), deep + 1)));
        }
    }
    out.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    out
}

/// Range une copie de ce style, après avoir vérifié qu'il se lit. Le même n'y va qu'une fois.
pub fn keep_style(dir: &Path, from: &Path) -> Result<(PathBuf, grade::Cube), String> {
    let c = read_cube(from)?;
    let bad = |e: std::io::Error| format!("Impossible de garder ce style : {e}");
    std::fs::create_dir_all(dir).map_err(bad)?;
    let bytes = std::fs::read(from).map_err(bad)?;
    for n in 1.. {
        let name = if n == 1 { format!("{}.cube", c.name) } else { format!("{} {n}.cube", c.name) };
        let to = dir.join(name);
        match std::fs::read(&to) {
            Ok(old) if old == bytes => return Ok((to, c)),
            Ok(_) => continue,
            Err(_) => {
                std::fs::write(&to, bytes).map_err(bad)?;
                return Ok((to, c));
            }
        }
    }
    unreachable!()
}

/// L'appareil et le profil dont part cet étalonnage.
pub fn camera_of(g: &Grade) -> Option<(usize, usize)> {
    g.steps.iter().find_map(|s| cameras::known(&s.name))
}

/// Part de cet appareil, ou d'aucun. Sa correction passe avant toutes les autres.
pub fn set_camera(g: &mut Grade, from: Option<(usize, usize)>) -> Result<(), &'static str> {
    let old = g.steps.iter().position(|s| cameras::known(&s.name).is_some());
    if from.is_some() && old.is_none() && g.steps.len() >= grade::MOST {
        return Err(crate::ui::color::FULL);
    }
    if let Some(i) = old {
        g.steps.remove(i);
    }
    if let Some((c, p)) = from {
        g.steps.insert(0, cameras::base(c, p));
    }
    Ok(())
}

/// Pose une forme de plus dans la zone de cette correction, et donne son rang.
pub fn shape_new(z: &mut Zone, new: Shape) -> Option<usize> {
    if z.shapes.len() >= SHAPES {
        return None;
    }
    z.shapes.push(new);
    Some(z.shapes.len() - 1)
}

/// Tout l'étalonnage dans un style « .cube ». Les zones et la finition n'y tiennent pas : seules y vont les corrections
/// qui agissent partout.
pub fn as_cube(name: &str, g: &Grade, p: &Project) -> cube::Cube {
    let all: Vec<Recipe> = g.steps.iter().filter(|s| s.on && s.zone.is_whole()).map(|s| s.recipe.clone()).collect();
    let ready = grade::color::Table::new(|c| grade::color::cooked(&all, &p.luts, c));
    cube::Cube::of(name, 33, |c| ready.at(c))
}

/// La correction qui donne à une image les couleurs d'une autre.
pub fn match_to(a: (Project, f64), b: (Project, f64)) -> Option<Step> {
    use motion_core::render::{Options, Quality, render};
    let mood = |(p, t): (Project, f64)| {
        let o = Options { transparent: true, quality: Quality::Draft, ..Options::fit(&p, 480) };
        grade::scope::mood(&render(&p, t, &o))
    };
    Some(grade::scope::matched(&mood(a)?, &mood(b)?))
}


/// Un style de couleurs, depuis son fichier.
pub fn read_cube(p: &Path) -> Result<grade::Cube, String> {
    let name = p.file_stem().map_or_else(|| "Style".into(), |s| s.to_string_lossy().into_owned());
    let read = || {
        if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > 40 << 20 {
            return Err("il est trop gros pour un style".into());
        }
        std::fs::read(p).map_err(|e| e.to_string())
    };
    let b = read().map_err(|e| format!("Impossible d'ouvrir ce style : {e}"))?;
    grade::Cube::read(&name, &String::from_utf8_lossy(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Element, Media};
    use motion_core::grade::{ShapeKind, Tone};
    use motion_core::video::Video;

    fn doc() -> Doc {
        Doc::new(Project::fresh(Aspect::Wide), None)
    }
    fn film(d: &mut Doc) -> u64 {
        let v = Video::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/images-b.mp4")).unwrap();
        d.import(Media::Video(Arc::new(v)), None, None, 0.0)
    }

    #[test]
    fn a_style_replaces_the_one_before_and_keeps_the_rest() {
        let mut g = Grade::default();
        let mut own = Step::new("À moi");
        own.recipe.tone = Tone { exposure: 0.4, ..Tone::default() };
        add(&mut g, 0, own.clone());
        assert_eq!(dress(&mut g, 2), Some(1));
        assert_eq!(dress(&mut g, 5), Some(1));
        assert_eq!((g.steps.len(), &g.steps[0], g.steps[1].name.as_str()), (2, &own, LOOKS[5].name));
        assert_eq!(g.finish, LOOKS[5].grade().finish);
        g.finish.grain = 0.9;
        dress(&mut g, 1);
        assert_eq!(g.finish.grain, 0.9);
        (0..40).for_each(|_| _ = add(&mut g, 0, own.clone()));
        assert_eq!(g.steps.len(), grade::MOST);
    }

    #[test]
    fn a_style_wears_well_on_any_camera() {
        let mut g = Grade::default();
        dress(&mut g, 14);
        set_camera(&mut g, Some((0, 1))).unwrap();
        assert_eq!((camera_of(&g), g.steps.len(), g.steps[1].name.as_str()), (Some((0, 1)), 2, LOOKS[14].name));
        // Changer d'appareil ou de style ne touche pas à l'autre.
        set_camera(&mut g, Some((2, 3))).unwrap();
        assert_eq!(dress(&mut g, 20), Some(1));
        assert_eq!((camera_of(&g), g.steps.len()), (Some((2, 3)), 2));
        set_camera(&mut g, None).unwrap();
        assert_eq!((camera_of(&g), g.steps.len()), (None, 1));
        (0..40).for_each(|_| _ = add(&mut g, 0, Step::new("")));
        assert!(set_camera(&mut g, Some((0, 0))).is_err() && g.steps.len() == grade::MOST);
    }

    #[test]
    fn a_pack_of_styles_is_kept_once() {
        let d = std::env::temp_dir().join(format!("styles-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("pack/plus")).unwrap();
        let text = |k: f32| grade::Cube::of("x", 2, |c| c.map(|v| v * k)).text();
        std::fs::write(d.join("pack/b.cube"), text(0.5)).unwrap();
        std::fs::write(d.join("pack/plus/A.CUBE"), text(0.6)).unwrap();
        std::fs::write(d.join("pack/plus/b.cube"), text(0.7)).unwrap();
        std::fs::write(d.join("pack/._b.cube"), "rien").unwrap();
        std::fs::write(d.join("pack/lisez.txt"), "rien").unwrap();
        let home = d.join("styles");
        for _ in 0..2 {
            let all = cubes(&[d.join("pack")]);
            assert_eq!(all.len(), 3);
            all.iter().for_each(|p| _ = keep_style(&home, p).unwrap());
        }
        assert_eq!(cubes(&[home.clone()]).len(), 3);
        std::fs::write(d.join("faux.cube"), "bonjour").unwrap();
        assert!(keep_style(&home, &d.join("faux.cube")).is_err());
        std::fs::remove_dir_all(d).unwrap();
        // Il se porte comme un des nôtres.
        let mut g = Grade::default();
        dress(&mut g, 6);
        assert_eq!(dress_lut(&mut g, "Pack", 7), Some(0));
        assert!(g.steps.len() == 1 && g.finish == Finish::default());
        undress(&mut g);
        assert!(g.is_empty());
    }

    #[test]
    fn an_empty_grade_leaves_no_trace() {
        let mut d = doc();
        let id = film(&mut d);
        let was = d.project.clone();
        d.set_grade(id, Grade::default());
        assert_eq!(d.project, was);
        let mut g = Grade::default();
        dress(&mut g, 0);
        d.set_grade(id, g.clone());
        assert_eq!(d.grade_of(id), g);
        d.scene_mut().layer_mut(id).unwrap().locked = true;
        d.set_grade(id, Grade::default());
        assert_eq!(d.grade_of(id), g, "un calque verrouillé ne change pas");
    }

    #[test]
    fn what_fills_the_picture_is_graded_first() {
        let mut d = doc();
        let id = film(&mut d);
        d.insert(Element::Title, None, 0.0);
        assert_eq!(d.grade_target(0.1), Some(id));
        assert_eq!(d.gradables(), vec![id]);
    }

    #[test]
    fn a_shape_follows_from_where_it_is() {
        let mut d = doc();
        let id = film(&mut d);
        let mut g = Grade::default();
        let mut s = Step::new("");
        shape_new(&mut s.zone, Shape { at: vec2(0.4, 0.6), ..Shape::new(ShapeKind::Oval) });
        add(&mut g, 0, s);
        d.set_grade(id, g);
        d.follow_shape(id, 0, 0, 0.0).unwrap();
        let s = d.grade_of(id).steps[0].zone.shapes[0].clone();
        assert_eq!((s.at, s.marks.len()), (vec2(0.0, 0.0), 1));
        assert!((s.marks[0].x - 0.4).abs() < 1e-3 && (s.marks[0].y - 0.6).abs() < 1e-3);
        // Le même instant corrige ce point, un autre en ajoute un.
        d.follow_shape(id, 0, 0, 0.0).unwrap();
        d.follow_shape(id, 0, 0, 0.4).unwrap();
        let mut s = d.grade_of(id).steps[0].zone.shapes[0].clone();
        assert_eq!(s.marks.len(), 2);
        let l = d.scene().layer(id).unwrap();
        let_go(&d.project, l, 0.0, &mut s);
        assert!(s.marks.is_empty() && (s.at.x - 0.4).abs() < 0.05);
    }

    #[test]
    fn a_style_file_says_what_the_grade_does() {
        let mut g = Grade::default();
        dress(&mut g, 3);
        let p = Project::fresh(Aspect::Wide);
        let c = as_cube("Le mien", &g, &p);
        let again = cube::Cube::read("x", &c.text()).unwrap();
        let recipe = [g.steps[0].recipe.clone()];
        for q in [[0.2, 0.4, 0.6], [0.9, 0.7, 0.5], [0.1, 0.1, 0.1]] {
            let (a, b) = (again.at(q), grade::color::cooked(&recipe, &p.luts, q));
            (0..3).for_each(|n| assert!((a[n] - b[n]).abs() < 0.02, "{a:?} {b:?}"));
        }
    }
}
