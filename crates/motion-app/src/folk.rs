//! Les personnages : ceux qu'on garde d'un projet à l'autre, les actions qu'on a inventées, et ce qu'on leur fait faire.

use crate::app::{App, data_dir};
use crate::doc::{Doc, Drag, Element};
use motion_core::toon::{Act, Beat, Looks, Stance, ToonProps};
use motion_core::{Color, DecorStyle, Fill, Kind, Layer, Vec2, vec2};
use std::path::PathBuf;

#[derive(Clone)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub looks: Looks,
    pub main: Color,
}

/// Une action faite à la main. Elle va à tout le monde.
#[derive(Clone)]
pub struct Own {
    pub id: u64,
    pub name: String,
    pub poses: Vec<Stance>,
    pub again: bool,
}

type Written = (Vec<(String, Looks, Color)>, Vec<(String, Vec<Stance>, bool)>);

#[derive(Default)]
pub struct State {
    pub people: Vec<Person>,
    pub acts: Vec<Own>,
    seen: bool,
    next: u64,
}

fn file() -> Option<PathBuf> {
    Some(data_dir()?.join("personnages.json"))
}

impl State {
    /// Lit ce qui a été gardé, la première fois.
    pub fn open(&mut self) {
        if std::mem::replace(&mut self.seen, true) {
            return;
        }
        let Some(s) = file().and_then(|f| std::fs::read_to_string(f).ok()) else { return };
        let Ok((people, acts)) = serde_json::from_str::<Written>(&s) else { return };
        people.into_iter().for_each(|(name, looks, main)| self.add_person(name, looks, main));
        acts.into_iter().filter(|a| !a.1.is_empty()).for_each(|(name, poses, again)| self.add_act(name, poses, again));
    }

    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn add_person(&mut self, name: String, looks: Looks, main: Color) {
        let id = self.id();
        self.people.push(Person { id, name, looks, main });
    }

    fn add_act(&mut self, name: String, poses: Vec<Stance>, again: bool) {
        let id = self.id();
        self.acts.push(Own { id, name, poses, again });
    }

    fn write(&self) -> Result<(), String> {
        let people = self.people.iter().map(|p| (p.name.clone(), p.looks.clone(), p.main)).collect();
        let acts = self.acts.iter().map(|a| (a.name.clone(), a.poses.clone(), a.again)).collect();
        let all: Written = (people, acts);
        let bad = |e: String| format!("Impossible de le garder : {e}");
        let f = file().ok_or("Impossible de le garder : aucun dossier n'est disponible")?;
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| bad(e.to_string()))?;
        let draft = f.with_extension("json.part");
        std::fs::write(&draft, serde_json::to_string(&all).map_err(|e| bad(e.to_string()))?).map_err(|e| bad(e.to_string()))?;
        std::fs::rename(&draft, &f).map_err(|e| bad(e.to_string()))
    }

    pub fn person(&self, id: u64) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    pub fn act(&self, id: u64) -> Option<&Own> {
        self.acts.iter().find(|a| a.id == id)
    }
}

/// Un nom libre : « Hery », puis « Hery 2 ».
fn fresh<'a>(name: &str, taken: impl Iterator<Item = &'a String> + Clone) -> String {
    let name = if name.trim().is_empty() { "Sans nom" } else { name.trim() };
    let free = |s: &String| !taken.clone().any(|t| t == s);
    std::iter::once(name.to_string()).chain((2..).map(|i| format!("{name} {i}"))).find(free).unwrap()
}

pub fn toon(l: &Layer) -> Option<&ToonProps> {
    if let Kind::Toon(p) = &l.kind { Some(p) } else { None }
}

pub fn toon_mut(l: &mut Layer) -> Option<&mut ToonProps> {
    if let Kind::Toon(p) = &mut l.kind { Some(p) } else { None }
}

impl Doc {
    /// Le personnage choisi ; sinon le seul qu'on voie à cet instant.
    pub fn actor(&self, now: f64) -> Option<u64> {
        if let Some(l) = self.layer().filter(|l| toon(l).is_some()) {
            return Some(l.id);
        }
        let mut all = self.scene().layers.iter().filter(|l| toon(l).is_some() && l.visible && !l.locked && l.active_at(now));
        let one = all.next()?;
        all.next().is_none().then_some(one.id)
    }

    /// Une action faite à la main, à partir de maintenant.
    pub fn act_out(&mut self, id: u64, now: f64, poses: Vec<Stance>, again: bool) -> Option<&'static str> {
        let Some(l) = self.scene_mut().layer_mut(id) else { return Some("Ce calque n'existe plus") };
        if l.locked {
            return Some("Ce calque est verrouillé");
        }
        let t = motion_core::Within::within(now - l.start, 0.0, l.len()) as f32;
        let Some(p) = toon_mut(l) else { return Some(NOT_ONE) };
        p.put_act(t, Beat { poses, again, ..Beat::new(0.0, Act::Own, false) });
        None
    }
}

pub const NOT_ONE: &str = "Une action et une expression vont à un personnage";
pub const NONE: &str = "Pose d'abord un personnage, ou choisis celui qui doit le faire";

impl App {
    /// Nom d'une vignette, y compris de ce que la personne a gardé.
    pub fn item_name(&self, d: Drag) -> String {
        match d {
            Drag::Model(_) => crate::own::label(self, d).unwrap_or(d.label()),
            Drag::Folk(id) => self.folk.person(id).map_or(d.label(), |p| p.name.clone()),
            Drag::Own(id) => self.folk.act(id).map_or(d.label(), |a| a.name.clone()),
            _ => self.mine.name(d),
        }
    }

    /// Pose quelqu'un qu'on a gardé.
    pub fn add_person(&mut self, id: u64, at: Option<Vec2>) {
        let Some(p) = self.folk.person(id).cloned() else { return };
        self.insert(Element::Toon(0), at);
        if let Some(l) = self.doc.layer_mut().filter(|l| toon(l).is_some()) {
            l.fill = Fill::solid(p.main);
            l.name = p.name;
            toon_mut(l).unwrap().looks = p.looks;
        }
    }

    pub fn keep_person(&mut self) {
        self.folk.open();
        let Some(l) = self.doc.layer() else { return };
        let Some(p) = toon(l) else { return };
        let name = fresh(&l.name, self.folk.people.iter().map(|p| &p.name));
        let (looks, main) = (p.looks.clone(), l.fill.c1.v);
        self.folk.add_person(name.clone(), looks, main);
        self.kept(format!("« {name} » est dans « Mes personnages », pour tous tes projets"));
    }

    /// Garde l'action faite à la main qui se joue maintenant.
    pub fn keep_act(&mut self) {
        self.folk.open();
        let now = self.time;
        let Some((l, p)) = self.doc.layer().and_then(|l| Some((l, toon(l)?))) else { return };
        let b = &p.acts[p.beat_at((now - l.start) as f32)];
        if b.act != Act::Own {
            return;
        }
        // Elle recommence là où elle sera posée.
        let first = b.poses[0].at;
        let mut poses = b.poses.clone();
        let x = poses[0].pose.x;
        poses.iter_mut().for_each(|s| (s.at, s.pose.x) = (s.at - first + 0.34, s.pose.x - x));
        let again = b.again;
        let name = fresh("Mon action", self.folk.acts.iter().map(|a| &a.name));
        self.folk.add_act(name.clone(), poses, again);
        self.kept(format!("« {name} » est dans « Mes actions » : un clic droit dessus la renomme"));
    }

    fn kept(&mut self, done: String) {
        match self.folk.write() {
            Ok(()) => self.say(done),
            Err(e) => self.fail(e),
        }
    }

    pub fn forget_folk(&mut self, d: Drag) {
        match d {
            Drag::Folk(id) => self.folk.people.retain(|p| p.id != id),
            Drag::Own(id) => self.folk.acts.retain(|a| a.id != id),
            _ => return,
        }
        if let Err(e) = self.folk.write() {
            self.fail(e);
        }
    }

    pub fn rename_folk(&mut self, d: Drag, name: String) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        match d {
            Drag::Folk(id) => self.folk.people.iter_mut().filter(|p| p.id == id).for_each(|p| p.name = name.clone()),
            Drag::Own(id) => self.folk.acts.iter_mut().filter(|a| a.id == id).for_each(|a| a.name = name.clone()),
            _ => return,
        }
        if let Err(e) = self.folk.write() {
            self.fail(e);
        }
    }

    /// Une bulle et un bandeau portent leur texte, lié à eux.
    pub(crate) fn caption_of(&mut self, e: Element, id: u64, t: f64) {
        if !matches!(e, Element::Bubble | Element::Strip) {
            return;
        }
        let Some((pos, size)) = self.doc.scene().layer(id).and_then(|l| if let Kind::Shape(s) = &l.kind { Some((l.pos.v, s.size.v)) } else { None }) else { return };
        let (from, to, row) = self.doc.scene().layer(id).map(|l| (l.start, l.end, l.enter)).unwrap();
        // Le texte d'une bulle est au milieu de sa partie ronde.
        let y = if e == Element::Bubble { pos.y - size.y * 0.095 } else { pos.y };
        let text = self.doc.insert(Element::Title, Some(vec2(pos.x, y)), t);
        self.doc.settle_new(text, t);
        let l = self.doc.layer_mut().unwrap();
        (l.start, l.end) = (from, to);
        l.fill = Fill::solid(Color::hex(0x17131C));
        l.enter = row;
        l.pos = vec2(pos.x, y).into();
        if let Kind::Text(p) = &mut l.kind {
            p.text = if e == Element::Bubble { "Bonjour !" } else { "Le titre de l'histoire" }.into();
            l.name = p.text.clone();
            p.weight = 800;
            p.size = size.y * if e == Element::Bubble { 0.26 } else { 0.46 };
            p.fit = size.x * if e == Element::Bubble { 0.8 } else { 0.92 };
        }
        self.doc.project.link(&[id, text]);
        self.doc.sel = Some(text);
        self.focus_text = true;
    }
}

impl Doc {
    /// Change le lieu dessiné qu'on voit à cet instant : un second, dessous, ne se verrait pas.
    pub fn move_to(&mut self, d: DecorStyle, now: f64) -> Option<u64> {
        let here = |l: &&mut Layer| l.visible && !l.locked && l.start <= now && l.end > now && matches!(&l.kind, Kind::Decor(c) if c.style.is_place());
        let l = self.scene_mut().layers.iter_mut().rfind(here).filter(|_| d.is_place())?;
        let Kind::Decor(c) = &mut l.kind else { return None };
        if l.name == c.style.label() {
            l.name = d.label().into();
        }
        c.style = d;
        Some(l.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monkey::Monkey;
    use motion_core::toon::Mood;

    #[test]
    fn someone_kept_comes_back_with_their_looks_and_an_own_action_goes_to_anyone() {
        let mut m = crate::monkey::Monkey::new(3);
        let a = &mut m.app;
        a.insert(Element::Toon(4), None);
        let id = a.doc.sel.unwrap();
        a.seek(0.0);
        let looks = toon(a.doc.layer().unwrap()).unwrap().looks.clone();
        // Deux poses à la main, puis l'action est gardée.
        for (t, lean) in [(1.0, 20.0), (1.5, -20.0)] {
            toon_mut(a.doc.layer_mut().unwrap()).unwrap().seize(t).lean = lean;
        }
        a.seek(a.doc.layer().unwrap().start + 1.2);
        a.keep_act();
        a.keep_person();
        let (who, own) = (a.folk.people.last().unwrap().clone(), a.folk.acts.last().unwrap().clone());
        assert!(who.looks == looks && own.poses.len() == 2 && own.poses[1].at - own.poses[0].at == 0.5);
        // Relu du disque.
        a.folk = State::default();
        a.folk.open();
        assert!(a.folk.people.iter().any(|p| p.looks == looks) && a.folk.acts.iter().any(|x| x.poses == own.poses));
        let (who, own) = (a.folk.people.last().unwrap().id, a.folk.acts.last().unwrap().id);
        a.add_person(who, None);
        assert_ne!(a.doc.sel, Some(id));
        a.use_item(Drag::Own(own));
        let p = toon(a.doc.layer().unwrap()).unwrap();
        assert!(p.looks == looks && p.acts.iter().any(|b| b.act == Act::Own && b.poses.len() == 2));
        a.use_item(Drag::Mood(Mood::Laugh));
        a.use_item(Drag::Act(Act::Dance));
        a.rename_folk(Drag::Own(own), "Ma danse".into());
        assert_eq!(a.item_name(Drag::Own(own)), "Ma danse");
        a.forget_folk(Drag::Own(own));
        a.forget_folk(Drag::Folk(who));
        assert!(a.folk.act(own).is_none() && a.folk.person(who).is_none());
    }

    #[test]
    fn a_bubble_comes_with_its_text_inside() {
        let mut m = crate::monkey::Monkey::new(4);
        for e in [Element::Bubble, Element::Strip] {
            m.app.insert(e, None);
            let text = m.app.doc.layer().unwrap();
            let shape = m.app.doc.project.linked(text.id).iter().copied().find(|i| *i != text.id).unwrap();
            let shape = m.app.doc.project.layer(shape).unwrap();
            let area = |l: &Layer| motion_core::scene::content_area(l, 1.0).mapped(&motion_core::scene::layer_proj(&m.app.doc.project, l, 1.0));
            let (t, s) = (area(text), area(shape));
            assert!(s.x0 < t.x0 && s.x1 > t.x1 && s.y0 < t.y0 && s.y1 > t.y1, "{e:?} {t:?} {s:?}");
        }
    }

    #[test]
    fn a_second_place_replaces_the_first() {
        let mut m = Monkey::new(5);
        let app = &mut m.app;
        app.insert(Element::Decor(DecorStyle::Campus), None);
        let n = app.doc.scene().layers.len();
        app.insert(Element::Decor(DecorStyle::Church), None);
        assert_eq!(app.doc.scene().layers.len(), n);
        let l = app.doc.layer().unwrap();
        assert!(l.name == "Église" && matches!(&l.kind, Kind::Decor(d) if d.style == DecorStyle::Church));
    }
}
