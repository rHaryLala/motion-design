//! Le document ouvert et toutes les actions qu'on peut lui appliquer, sans rien d'affiché :
//! ce qui se passe quand on dépose un effet, qu'on range un calque, qu'on annule…
//!
//! Le film est une seule suite de pistes : le projet n'a qu'une « scène », qui les contient toutes.

use motion_core::Within;
use crate::nest::Outer;
use crate::many::{Bundle, With};
use crate::swap::{Fit, Trial};
use motion_core::audio::MIN_SOUND;
use motion_core::captions::{Caption, Edge, Look, Shown};
use motion_core::presets::{LoopMotion, LoopPreset, Motion, Preset, Unit};
use motion_core::*;
use std::path::PathBuf;
use std::sync::Arc;

/// Effets de la bibliothèque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    Shadow,
    Glow,
    Shine,
    Outline,
    Cutout,
    Relief,
    Gradient,
    Blur,
    MotionBlur,
    Marker,
    Cut,
    /// Une vidéo qui tremble devient calme.
    Steady,
    /// Le grain d'une vidéo s'en va, ses détails restent.
    Neat,
    /// Une petite image garde des contours nets en grand.
    Fine,
    /// Le sujet reste au milieu.
    Center,
    /// Efface ce qu'on peint.
    Wipe,
    Depth,
    /// Un titre glissé derrière le sujet ou le décor.
    Behind,
    /// Le sujet, ou le décor, devient blanc d'un coup.
    Flash,
    Polaroid,
    Torn,
    Brush,
    Echo,
    Print,
    Mono,
    Slow,
    Fast,
    Ramp(RampKind),
}

impl Effect {
    pub const ALL: [(Effect, &'static str); 31] = [
        (Effect::Shadow, "Ombre"),
        (Effect::Glow, "Lueur"),
        (Effect::Shine, "Reflet"),
        (Effect::Outline, "Contour"),
        (Effect::Cutout, "Papier découpé"),
        (Effect::Relief, "Relief 3D"),
        (Effect::Gradient, "Dégradé"),
        (Effect::MotionBlur, "Flou de vitesse"),
        (Effect::Blur, "Flou"),
        (Effect::Marker, "Surligneur"),
        (Effect::Echo, "Mots découpés"),
        (Effect::Neat, "Enlever le grain"),
        (Effect::Fine, "Agrandir en qualité"),
        (Effect::Steady, "Stabiliser"),
        (Effect::Center, "Garder au centre"),
        (Effect::Wipe, "Effacer au pinceau"),
        (Effect::Cut, "Supprimer le fond"),
        (Effect::Depth, "Photo en profondeur"),
        (Effect::Behind, "Titre dans le décor"),
        (Effect::Flash, "Éclair du sujet"),
        (Effect::Polaroid, "Polaroid"),
        (Effect::Torn, "Photo déchirée"),
        (Effect::Brush, "Coup de pinceau"),
        (Effect::Print, "Photo imprimée"),
        (Effect::Mono, "Noir et blanc"),
        (Effect::Slow, "Ralenti"),
        (Effect::Fast, "Accéléré"),
        (Effect::Ramp(RampKind::Action), "Ralenti sur l'action"),
        (Effect::Ramp(RampKind::SlowStart), "Départ lent"),
        (Effect::Ramp(RampKind::SlowEnd), "Arrivée lente"),
        (Effect::Ramp(RampKind::Pulses), "À-coups"),
    ];

    /// Vitesse donnée à une vidéo.
    pub fn speed(self) -> Option<f64> {
        match self {
            Effect::Slow => Some(0.5),
            Effect::Fast => Some(2.0),
            _ => None,
        }
    }

    /// Vrai si l'effet change l'allure d'une vidéo.
    pub fn paces(self) -> bool {
        matches!(self, Effect::Slow | Effect::Fast | Effect::Ramp(_))
    }

    /// Certains effets ne concernent que les photos ou les vidéos, d'autres tout sauf les photos.
    pub fn suits(self, k: &Kind) -> bool {
        let photo = matches!(k, Kind::Image(_));
        match self {
            Effect::Outline if matches!(k, Kind::Label(_) | Kind::Banner(_)) => false,
            Effect::Cut | Effect::Fine | Effect::Center | Effect::Wipe | Effect::Flash | Effect::Print | Effect::Mono | Effect::Polaroid | Effect::Torn | Effect::Brush => photo,
            Effect::Marker | Effect::Echo => matches!(k, Kind::Text(_)),
            Effect::Gradient | Effect::Outline | Effect::Relief if matches!(k, Kind::Block(_)) => false,
            Effect::Gradient | Effect::Outline => !photo,
            Effect::Relief => matches!(k, Kind::Text(_) | Kind::Shape(_)) || matches!(k, Kind::Image(i) if i.video.is_none()),
            Effect::Steady | Effect::Neat | Effect::Slow | Effect::Fast | Effect::Ramp(_) => matches!(k, Kind::Image(i) if i.video.is_some()),
            Effect::Depth => matches!(k, Kind::Image(i) if i.video.is_none()),
            Effect::Behind => photo || matches!(k, Kind::Text(_) | Kind::Shape(_)),
            _ => true,
        }
    }
}

/// Éléments qu'on peut poser dans la vidéo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Element {
    /// Une couleur unie, ou un dégradé, derrière tout le reste.
    Ground,
    /// Il change les couleurs de tout ce qu'il recouvre.
    Adjust,
    Title,
    Text,
    /// Des lignes qui se mettent en page toutes seules.
    List,
    Ticker,
    /// Un titre relié par un trait à un point posé sur un objet.
    Label,
    /// Le nom et la fonction d'une personne, en bas d'une vidéo.
    Banner(BannerStyle),
    Shape(ShapeKind),
    Decor(DecorStyle),
    Globe,
    Object(usize),
    /// Le logo de l'université, dans ses couleurs.
    Logo,
    /// Un des personnages tout prêts.
    Toon(usize),
    /// Une bulle de bande dessinée, avec son texte.
    Bubble,
    /// Une bande jaune et son titre, comme en haut d'un dessin animé.
    Strip,
}

impl Element {
    pub fn label(self) -> &'static str {
        match self {
            Element::Ground => "Fond",
            Element::Adjust => "Calque d'étalonnage",
            Element::Title => "Titre",
            Element::Text => "Texte",
            Element::List => "Liste",
            Element::Ticker => "Bandeau défilant",
            Element::Label => "Étiquette",
            Element::Banner(b) => BannerStyle::ALL.iter().find(|x| x.0 == b).unwrap().1,
            Element::Shape(s) => s.label(),
            Element::Decor(d) => d.label(),
            Element::Globe => "Globe",
            Element::Object(i) => templates::OBJECTS[i],
            Element::Logo => "Logo Zurcher",
            Element::Toon(i) => toon::people()[i].0,
            Element::Bubble => "Bulle",
            Element::Strip => "Bandeau jaune",
        }
    }
}

/// Tout ce qui se glisse à la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drag {
    Enter(Preset),
    Exit(Preset),
    Loop(LoopPreset),
    Effect(Effect),
    Element(Element),
    Template(usize),
    /// Un de « Mes modèles ».
    Model(u64),
    /// Un mouvement de caméra. Rien : la caméra libre.
    Camera(Option<Move>),
    /// Une transition, sur une coupe.
    Pass(TransitionKind),
    /// Un bruitage du logiciel, ou un de « Mes sons ».
    Sfx(Sfx),
    Mine(u64),
    /// Ce qu'un personnage fait, ou ressent.
    Act(toon::Act),
    Mood(toon::Mood),
    /// Une action faite à la main, et quelqu'un, gardés d'un projet à l'autre.
    Own(u64),
    Folk(u64),
}

impl Drag {
    pub fn label(&self) -> String {
        match self {
            Drag::Enter(p) => format!("Entrée : {}", p.label()),
            Drag::Exit(p) => format!("Sortie : {}", p.label()),
            Drag::Loop(p) => format!("Boucle : {}", p.label()),
            Drag::Effect(e) => Effect::ALL.iter().find(|x| x.0 == *e).unwrap().1.into(),
            Drag::Element(e) => e.label().into(),
            Drag::Template(i) => templates::ALL[*i].name.into(),
            Drag::Model(_) => "Mon modèle".into(),
            Drag::Camera(m) => format!("Caméra : {}", m.map_or("Libre", Move::label)),
            Drag::Pass(k) => k.label().into(),
            Drag::Sfx(s) => s.label().into(),
            Drag::Mine(_) => "Mon son".into(),
            Drag::Act(a) => a.label().into(),
            Drag::Mood(m) => m.label().into(),
            Drag::Own(_) => "Mon action".into(),
            Drag::Folk(_) => "Mon personnage".into(),
        }
    }

    pub fn is_sound(&self) -> bool {
        matches!(self, Drag::Sfx(_) | Drag::Mine(_))
    }

    /// Vrai si l'objet glissé s'applique à un calque existant.
    pub fn targets_layer(&self) -> bool {
        matches!(self, Drag::Enter(_) | Drag::Exit(_) | Drag::Loop(_) | Drag::Effect(_)) || self.is_play()
    }

    /// Vrai pour ce qu'on fait jouer à un personnage.
    pub fn is_play(&self) -> bool {
        matches!(self, Drag::Act(_) | Drag::Mood(_) | Drag::Own(_))
    }
}

const HISTORY: usize = 200;

/// Temps qu'un nom reste à l'image, en secondes.
const BANNER: f64 = 5.0;

/// Ombre d'un texte posé à même une vidéo : sur une image claire, un trait blanc en a besoin.
fn soft_shadow(u: f32) -> Shadow {
    Shadow { color: Color::BLACK.alpha(150), offset: vec2(0.0, u * 0.003), blur: u * 0.013 }
}

pub struct Doc {
    pub project: Project,
    pub path: Option<PathBuf>,
    /// Instant affiché.
    pub now: f64,
    /// Calque, son ou sous-titre choisi.
    pub sel: Option<u64>,
    /// Les autres clips choisis avec lui : voir `many`.
    pub(crate) with: With,
    /// Quand la voix d'un sous-titre est coupée ou passe deux fois : le morceau choisi.
    pub piece: usize,
    /// Les sous-titres sont à redécouper, une fois le geste fini.
    recut: bool,
    /// État après la dernière action terminée.
    committed: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    saved: Project,
    clipboard: Option<Clip>,
    /// Photos dont le sujet prendra la place d'un autre, une fois reconnu.
    pub fits: Vec<Fit>,
    /// Les blocs ouverts, l'un dans l'autre, et le film qu'on a quitté : voir `nest`.
    pub(crate) outer: Vec<Outer>,
    /// Dans un bloc : son contenu tel que le film enregistré le connaît, s'il l'est.
    pub(crate) kept: Option<Project>,
    /// Couleur en cours d'essai.
    pub trial: Option<Trial>,
}

/// Image ou vidéo venue d'un fichier.
#[derive(Clone)]
pub enum Media {
    Image(Arc<Asset>),
    Video(Arc<Video>),
}

impl Media {
    /// Nom du calque qui montre ce fichier.
    pub fn name(&self) -> String {
        match self {
            Media::Image(a) => a.name.clone(),
            Media::Video(v) => v.path.file_stem().map_or(v.name.clone(), |n| n.to_string_lossy().into_owned()),
        }
    }

    fn same(&self, o: &Media) -> bool {
        match (self, o) {
            (Media::Image(a), Media::Image(b)) => Arc::ptr_eq(a, b),
            (Media::Video(a), Media::Video(b)) => a == b,
            _ => false,
        }
    }

    pub fn size(&self) -> (f32, f32) {
        match self {
            Media::Image(a) => (a.image.width() as f32, a.image.height() as f32),
            Media::Video(v) => (v.width as f32, v.height as f32),
        }
    }
}

/// Ce que suivait un calque copié, et où était l'objet.
#[derive(Clone)]
struct Tie {
    media: Media,
    at: follow::Anchor,
}

/// Ce qui a été copié, avec les fichiers dont il a besoin.
#[derive(Clone)]
enum Clip {
    Layer(Layer, Option<Media>, Vec<(Sound, Arc<Audio>)>, Option<Tie>),
    Sound(Sound, Arc<Audio>),
    Caption(String, Option<Look>),
    Many(Box<Bundle>),
}

impl Doc {
    pub fn new(mut project: Project, path: Option<PathBuf>) -> Doc {
        project.unroll();
        Doc {
            committed: project.clone(),
            saved: project.clone(),
            project,
            path,
            now: 0.0,
            sel: None,
            with: With::default(),
            piece: 0,
            recut: false,
            undo: Vec::new(),
            redo: Vec::new(),
            clipboard: None,
            fits: Vec::new(),
            outer: Vec::new(),
            kept: None,
            trial: None,
        }
    }

    // ------------------------------------------------------------ accès

    pub fn scene(&self) -> &Scene {
        &self.project.scenes[0]
    }

    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.project.scenes[0]
    }

    pub fn layer(&self) -> Option<&Layer> {
        self.scene().layer(self.sel?)
    }

    pub fn layer_mut(&mut self) -> Option<&mut Layer> {
        let id = self.sel?;
        self.scene_mut().layer_mut(id)
    }

    /// Remet la durée du film et la sélection dans l'ordre après une modification.
    pub fn tidy(&mut self) {
        if self.project.scenes.is_empty() {
            self.project.scenes = Project::fresh(self.aspect()).scenes;
        }
        self.keep_joined();
        self.project.fit_blocks();
        self.project.fit_length();
        self.project.join_cameras();
        self.project.place_cues();
        if self.layer().is_none() && self.sound().is_none() && self.caption().is_none() {
            self.sel = None;
        }
        self.settle_chosen();
    }

    /// Choisit un calque ou un son, avec ceux auxquels il est lié.
    pub fn choose(&mut self, id: Option<u64>) {
        self.sel = id;
        self.choose_many(id.map_or(Vec::new(), |id| self.family(&[id])));
    }

    /// Le projet, et tel qu'il était avant le geste en cours.
    pub(crate) fn gesture(&mut self) -> (&mut Project, &Project) {
        (&mut self.project, &self.committed)
    }

    // ------------------------------------------------------------ historique

    /// Enregistre l'état courant comme une étape annulable. À appeler une fois le geste fini.
    pub fn commit(&mut self) -> bool {
        self.project.fit_length();
        self.project.place_cues();
        // Un numéro pris pour rien n'est pas un changement.
        let next = std::mem::replace(&mut self.project.next_id, self.committed.next_id);
        if self.project == self.committed {
            return false;
        }
        self.project.next_id = next;
        self.undo.push(std::mem::replace(&mut self.committed, self.project.clone()));
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Vrai si quelque chose a changé depuis la dernière étape.
    pub fn moved(&self) -> bool {
        self.project != self.committed
    }

    /// Range l'état courant dans la dernière étape.
    pub fn absorb(&mut self) {
        self.committed = self.project.clone();
    }

    /// Remet le montage comme avant le geste en cours : chaque image du geste se calcule depuis là.
    pub(crate) fn rewind(&mut self) {
        self.project.scenes.clone_from(&self.committed.scenes);
    }

    /// Le projet avant le geste en cours.
    pub(crate) fn before(&self) -> &Project {
        &self.committed
    }

    /// Pareil, avec les sons et les sous-titres. Les copies qu'un geste refait à chaque image gardent leurs numéros.
    pub(crate) fn rewind_all(&mut self) {
        self.rewind();
        let (p, old) = (&mut self.project, &self.committed);
        (p.sounds, p.captions, p.links, p.series) = (old.sounds.clone(), old.captions.clone(), old.links.clone(), old.series.clone());
        let files = p.assets.keys().chain(p.videos.keys()).chain(p.audios.keys());
        p.next_id = files.map(|id| id + 1).fold(old.next_id, u64::max);
    }

    /// Revient à la dernière étape.
    pub fn restore(&mut self) {
        self.project = self.committed.clone();
        self.tidy();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.project != self.committed
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        self.settle_captions();
        self.commit();
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, p));
            self.committed = self.project.clone();
            self.tidy();
        }
    }

    pub fn redo(&mut self) {
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, p));
            self.committed = self.project.clone();
            self.tidy();
        }
    }

    pub fn dirty(&self) -> bool {
        if self.inside() { self.kept.as_ref() != Some(&self.project) } else { self.project != self.saved }
    }

    #[cfg(test)]
    pub fn mark_saved(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.kept = self.inside().then(|| self.project.clone());
        self.settle_saved();
    }

    /// Le fichier contient `whole` ; on a peut-être continué à travailler pendant qu'il s'écrivait.
    pub fn mark_written(&mut self, path: PathBuf, whole: Project) {
        self.kept = (self.inside() && *self.full() == whole).then(|| self.project.clone());
        (self.path, self.saved) = (Some(path), whole);
    }

    /// Le film tel qu'il est maintenant est celui du fichier.
    pub(crate) fn settle_saved(&mut self) {
        self.saved = self.full().into_owned();
    }

    /// Change d'historique, et rend l'ancien.
    pub(crate) fn swap_history(&mut self, new: (Vec<Project>, Vec<Project>)) -> (Vec<Project>, Vec<Project>) {
        (std::mem::replace(&mut self.undo, new.0), std::mem::replace(&mut self.redo, new.1))
    }

    /// Le document vient d'être récupéré : il n'existe encore dans aucun fichier.
    pub fn mark_unsaved(&mut self) {
        self.saved = Project::empty("", 1, 1);
    }

    // ------------------------------------------------------------ dépôts

    /// Applique une animation ou un effet à un calque. `None` si cela a marché, sinon l'explication.
    /// `now` : instant affiché.
    pub fn apply(&mut self, id: u64, item: Drag, now: f64) -> Option<&'static str> {
        let accent = self.accent();
        let Some(l) = self.scene_mut().layer_mut(id) else { return Some("Ce calque n'existe plus") };
        if l.locked {
            return Some("Ce calque est verrouillé");
        }
        if matches!(l.kind, Kind::Pass(_)) {
            return Some("Une transition n'a ni effet ni animation : vise la photo ou le titre");
        }
        // Le texte s'anime mot par mot ou lettre par lettre ; le reste d'un bloc.
        let text = matches!(l.kind, Kind::Text(_));
        let unit = |p: Preset| match p {
            _ if !text => (Unit::Whole, 0.0),
            Preset::Typewriter => (Unit::Letter, 1.0),
            Preset::Reveal | Preset::Flip | Preset::Bounce | Preset::Pop => (Unit::Letter, 0.6),
            Preset::Blur | Preset::Slide => (Unit::Word, 0.6),
            _ => (Unit::Whole, 0.0),
        };
        let len = l.len() as f32;
        match item {
            Drag::Enter(p) => {
                let (u, s) = unit(p);
                let old = l.enter;
                let mut m = Motion::new(p, if text { 1.0 } else { 0.8 }).by(u, s).smooth();
                // On garde le rythme déjà réglé quand on essaie plusieurs animations.
                if let Some(o) = old {
                    (m.dur, m.delay, m.dir) = (o.dur, o.delay, o.dir);
                }
                m.dur = m.dur.min(len);
                l.enter = Some(m);
            }
            Drag::Exit(p) => {
                let (u, s) = unit(p);
                let mut m = Motion::new(p, 0.7).by(u, s).smooth();
                if let Some(o) = l.exit {
                    (m.dur, m.dir) = (o.dur, o.dir);
                }
                m.dur = m.dur.min(len);
                l.exit = Some(m);
            }
            Drag::Loop(p) => l.repeat = Some(LoopMotion::new(p)),
            Drag::Act(_) | Drag::Mood(_) => {
                let t = (now - l.start).within(0.0, l.len()) as f32;
                let Kind::Toon(p) = &mut l.kind else { return Some(crate::folk::NOT_ONE) };
                match item {
                    Drag::Act(a) => {
                        let left = p.acts[p.beat_at(t)].left;
                        p.put_act(t, toon::Beat::new(0.0, a, left));
                    }
                    Drag::Mood(m) => p.put_mood(t, m),
                    _ => {}
                }
            }
            Drag::Effect(e) if !e.suits(&l.kind) => {
                return Some(match e {
                    Effect::Cut | Effect::Fine | Effect::Center | Effect::Wipe | Effect::Flash | Effect::Polaroid | Effect::Torn | Effect::Brush => "Cet effet s'applique à une photo ou à une vidéo",
                    Effect::Marker | Effect::Echo => "Cet effet s'applique à un texte",
                    Effect::Behind => "Cet effet s'applique à un titre, à une photo ou à une vidéo",
                    Effect::Print | Effect::Mono | Effect::Depth => "Cet effet s'applique à une photo",
                    e if matches!(e, Effect::Steady | Effect::Neat) || e.paces() => "Cet effet s'applique à une vidéo",
                    _ => "Cet effet ne s'applique pas à ce calque",
                });
            }
            Drag::Effect(Effect::Ramp(kind)) => self.add_ramp(id, kind, now),
            Drag::Effect(Effect::Cut) => self.set_cut(id, CutMode::Auto, now),
            Drag::Effect(Effect::Flash) => {
                // Il éclate là où est la tête de lecture.
                let at = (now - l.start).within(0.0, (len as f64 - 0.3).max(0.0)) as f32;
                let Kind::Image(i) = &mut l.kind else { return None };
                i.flash.get_or_insert(Flash { at, ..Flash::default() });
            }
            Drag::Effect(Effect::Center) => return self.set_center(id, true).err(),
            Drag::Effect(e @ (Effect::Polaroid | Effect::Torn)) => {
                let (style, turn) = if e == Effect::Polaroid { (MountStyle::Polaroid, -4.0) } else { (MountStyle::Torn, 2.5) };
                self.set_mount(id, Some(style));
                let l = self.scene_mut().layer_mut(id).unwrap();
                // Posée un peu de travers, avec son ombre : une vraie photo sur une table.
                if l.rot.v == 0.0 && !l.rot.animated() {
                    l.rot.v = turn;
                }
                l.shadow.get_or_insert(Shadow { color: Color::BLACK.alpha(110), offset: vec2(0.0, 14.0), blur: 30.0 });
            }
            Drag::Effect(Effect::Brush) => {
                self.set_mount(id, Some(MountStyle::Brush));
                let l = self.scene_mut().layer_mut(id).unwrap();
                // Le pinceau la peint sous nos yeux.
                l.enter = Some(Motion::new(Preset::Draw, 1.2f32.min(len * 0.6)));
            }
            Drag::Effect(e) => match e.speed() {
                Some(x) => self.set_speed(id, x),
                None => effect(l, e, accent),
            },
            _ => return Some("Impossible de déposer ça sur un calque"),
        }
        None
    }

    /// Choisit ce qu'on retire d'une photo ou d'une vidéo. La couleur d'un fond uni est trouvée toute seule.
    pub fn set_cut(&mut self, id: u64, mode: CutMode, now: f64) {
        let Some(l) = self.scene().layer(id) else { return };
        let Kind::Image(i) = &l.kind else { return };
        let fresh = mode == CutMode::Key && i.cut.key == Cut::default().key;
        let key = fresh.then(|| self.source(l, now)).flatten().map(|a| cut::backdrop(&a.image));
        let Some(Kind::Image(i)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) else { return };
        i.cut.mode = mode;
        i.cut.key = key.unwrap_or(i.cut.key);
    }

    /// Met une photo ou une vidéo dans un cadre qui la montre en entier, change ce cadre, ou le retire.
    pub fn set_mount(&mut self, id: u64, style: Option<MountStyle>) {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let Some((iw, ih)) = self.scene().layer(id).and_then(|l| self.media_of(l)).map(|m| m.size()) else { return };
        let Some(Kind::Image(i)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) else { return };
        let Some(style) = style else {
            if i.mount.take().is_some() {
                i.size.map(|s| *s = fitted(*s, iw, ih));
            }
            return;
        };
        let fresh = Mount::new(style);
        if let Some(m) = &mut i.mount {
            (m.style, m.tape) = (style, fresh.tape);
            return;
        }
        // Un simple recadrage part de la photo telle qu'elle est.
        if style != MountStyle::Full {
            let (sw, sh) = fresh.around(iw, ih);
            i.size.map(|s| {
                let k = (s.x.max(s.y) / sw.max(sh)).min(w * 0.82 / sw).min(h * 0.82 / sh);
                *s = vec2(sw * k, sh * k);
            });
        }
        i.mount = Some(fresh);
    }

    /// Le même projet, où ce calque garde son fond.
    pub fn with_background(&self, id: u64) -> Project {
        let mut p = self.project.clone();
        if let Some(Kind::Image(i)) = p.scenes[0].layer_mut(id).map(|l| &mut l.kind) {
            i.cut.mode = CutMode::Keep;
        }
        p
    }

    /// Le même projet, où ce calque est caché.
    pub fn without(&self, id: u64) -> Project {
        let mut p = self.project.clone();
        if let Some(l) = p.scenes[0].layer_mut(id) {
            l.visible = false;
        }
        p
    }

    /// Ce que montre un calque à cet instant, avant toute découpe.
    pub(crate) fn source(&self, l: &Layer, now: f64) -> Option<Arc<Asset>> {
        let Kind::Image(i) = &l.kind else { return None };
        match &i.video {
            None => self.project.assets.get(&i.asset).cloned(),
            Some(take) => {
                let v = self.project.videos.get(&i.asset)?;
                let x = (now - l.start).within(0.0, l.len());
                v.sketch(take.shot(x, v.duration), 1.0).or_else(|| v.poster().cloned())
            }
        }
    }

    /// Couleur d'origine d'un calque. `u`, `v` : place dans son image, de 0 à 1.
    pub fn source_color(&self, l: &Layer, now: f64, u: f32, v: f32) -> Option<Color> {
        let a = self.source(l, now)?;
        let (w, h) = (a.image.width() as i32, a.image.height() as i32);
        let (x, y) = ((u * w as f32) as i32, (v * h as f32) as i32);
        // Une petite moyenne : un seul point porterait le grain de l'image.
        let r = (w.max(h) / 300).clamp(1, 4);
        let (mut sum, mut n) = ([0u32; 3], 0);
        for q in y - r..=y + r {
            for p in x - r..=x + r {
                let at = (p.within(0, w - 1) as u32, q.within(0, h - 1) as u32);
                let c = a.image.pixel(at.0, at.1)?.demultiply();
                if c.alpha() > 128 {
                    [c.red(), c.green(), c.blue()].iter().zip(&mut sum).for_each(|(c, s)| *s += *c as u32);
                    n += 1;
                }
            }
        }
        let mean = |i: usize| ((sum[i] + n / 2) / n) as u8;
        (n > 0).then(|| Color { r: mean(0), g: mean(1), b: mean(2), a: 255 })
    }

    /// Photo d'un calque, s'il en montre une.
    pub fn picture(&self, id: u64) -> Option<(&Arc<Asset>, &Cut)> {
        match &self.scene().layer(id)?.kind {
            Kind::Image(i) if i.video.is_none() => Some((self.project.assets.get(&i.asset)?, &i.cut)),
            _ => None,
        }
    }

    /// Vidéo d'un calque, réglage de sa découpe, et passage montré, en secondes dans le fichier.
    pub fn footage(&self, id: u64) -> Option<(&Arc<Video>, &Cut, (f64, f64))> {
        let l = self.scene().layer(id)?;
        let Kind::Image(i) = &l.kind else { return None };
        let (take, v) = (i.video.as_ref()?, self.project.videos.get(&i.asset)?);
        Some((v, &i.cut, take.passage(l.end - l.start, v.duration)))
    }

    /// Instant du fichier que montre un calque vidéo à l'instant `t` de la vidéo.
    pub fn footage_at(&self, id: u64, t: f64) -> Option<f64> {
        let l = self.scene().layer(id)?;
        let take = l.take()?;
        Some(take.source((t - l.start).within(0.0, l.end - l.start), self.footage(id)?.0.duration))
    }

    pub fn set_touches(&mut self, id: u64, touches: Vec<Touch>) {
        if let Some(Kind::Image(i)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            i.cut.touches = touches;
        }
    }

    /// Ce qu'on efface d'une photo ou d'une vidéo.
    pub fn wipe_of(&self, id: u64) -> Option<&Wipe> {
        match &self.scene().layer(id)?.kind {
            Kind::Image(i) => i.wipe.as_ref(),
            _ => None,
        }
    }

    /// Change ce qu'on efface. Sans aucun trait, l'effet s'en va.
    pub fn set_wipe(&mut self, id: u64, w: Wipe) {
        if let Some(Kind::Image(i)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
            i.wipe = Some(w).filter(|w| !w.touches.is_empty());
        }
    }

    /// Pose un élément sur l'image. `at` : position, ou le centre ; `t` : instant de départ.
    pub fn insert(&mut self, e: Element, at: Option<Vec2>, t: f64) -> u64 {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let u = w.min(h);
        // Sans fond, c'est du noir ou une vidéo qu'il y a derrière : le blanc s'y lit.
        let ink = self.project.ground_at(if t > 0.0 { t } else { self.now }).map_or(Color::hex(0xFBF4E4), |l| contrast(&l.fill));
        let id = self.project.new_id();
        if e == Element::List {
            return self.insert_list(id, at, t, ink);
        }
        let mut at = at;
        let text = |s: &str, weight, size| Kind::Text(TextProps::new(s, "Inter Tight", weight, size));
        let mut full = false;
        let (kind, fill) = match e {
            Element::Adjust => (Kind::Adjust(Default::default()), Fill::none()),
            Element::Ground => (Kind::Ground, Fill::solid(self.vivid().map_or(Color::hex(0xF1E3C6), |_| Color::hex(0x17130F)))),
            // Posée plus haut.
            Element::List => unreachable!(),
            Element::Title => (text("Ton titre", 700, u * 0.13), Fill::solid(ink)),
            Element::Text => (text("Ton texte", 400, u * 0.06), Fill::solid(ink)),
            Element::Ticker => {
                let s = "Première information   •   Deuxième information   •   Troisième information   •";
                let mut p = TextProps::new(s, "Barlow Condensed", 700, u * 0.055);
                (p.ticker, p.ticker_width) = (u * 0.18, w);
                (Kind::Text(p), Fill::solid(ink))
            }
            Element::Label => {
                let at = at.unwrap_or(vec2(w / 2.0, h / 2.0));
                (Kind::Label(LabelProps::fresh(at, (w, h))), Fill::solid(Color::hex(0xF6C52A)))
            }
            Element::Banner(style) => {
                let mut b = BannerProps::fresh(style, w, h);
                if style == BannerStyle::Emblem {
                    b.logo = Some(self.project.keep_asset(templates::logo()));
                }
                (Kind::Banner(b), Fill::solid(self.vivid().unwrap_or(templates::BLUE)))
            }
            Element::Toon(i) => {
                let (_, looks, main) = toon::people().swap_remove(i);
                // Posé d'un clic, il est debout sur le sol d'un décor.
                at = at.or(Some(vec2(w / 2.0, h * if h > w { 0.78 } else { 0.86 } - 410.0 * u / 1240.0)));
                (Kind::Toon(Box::new(toon::ToonProps::new(looks, id as u32))), Fill::solid(main))
            }
            Element::Bubble => {
                let size = vec2(u * 0.46, u * 0.3);
                // Elle sort de la bouche du personnage qu'on voit.
                let who = self.actor(t).and_then(|id| self.scene().layer(id));
                let head = who.and_then(|l| Some((l.pos.v, l.scale.v, crate::folk::toon(l)?.joints((t - l.start).max(0.0) as f32))));
                let head = head.map(|(p, k, all)| all.iter().find(|j| j.0 == toon::Part::Head).map(|j| vec2(p.x + j.1[0] * k.x, p.y + j.1[1] * k.y)).unwrap_or(p));
                let side = if head.is_some_and(|p| p.x < w * 0.5) { 1.0 } else { -1.0 };
                let near = head.map(|p| vec2(p.x + side * size.x * 0.62, p.y - size.y * 0.72));
                let room = |p: Vec2| vec2(p.x.within(size.x * 0.54, w - size.x * 0.54), p.y.within(size.y * 0.58, h - size.y * 0.58));
                at = at.or(near.map(room));
                let mut s = ShapeProps::new(ShapeKind::Bubble, size.x, size.y);
                s.slant = -side * 0.75;
                (Kind::Shape(s), Fill::solid(Color::WHITE))
            }
            Element::Strip => {
                at = at.or(Some(vec2(w / 2.0, h * if h > w { 0.13 } else { 0.1 })));
                let mut s = ShapeProps::new(ShapeKind::Rect, w * if h > w { 0.86 } else { 0.62 }, u * 0.115);
                s.radius = u * 0.018;
                (Kind::Shape(s), Fill::solid(Color::hex(0xFFD21F)))
            }
            Element::Shape(k) => {
                let (sw, sh) = match k {
                    ShapeKind::Line => (u * 0.5, u * 0.008),
                    ShapeKind::Rect => (u * 0.45, u * 0.3),
                    ShapeKind::Arrow => (u * 0.45, u * 0.22),
                    ShapeKind::Cross | ShapeKind::Corner => (u * 0.2, u * 0.2),
                    ShapeKind::Paper => (u * 0.6, u * 0.18),
                    ShapeKind::Bubble => (u * 0.46, u * 0.3),
                    ShapeKind::Tape => (u * 0.26, u * 0.07),
                    ShapeKind::Barcode => (u * 0.26, u * 0.08),
                    ShapeKind::Corners | ShapeKind::Handles => (u * 0.5, u * 0.5),
                    _ => (u * 0.4, u * 0.4),
                };
                let c = match k {
                    ShapeKind::Tape => motion_core::paper::TAPE,
                    k if k.is_detail() => ink,
                    _ => Color::hex(0xFF3A0A),
                };
                let mut s = ShapeProps::new(k, sw, sh);
                if k.is_detail() {
                    // Trait de 4 pixels en Full HD ; chaque code-barres a ses propres traits.
                    (s.inner, s.sides) = ((u / 1080.0 * 0.2).clamp(0.05, 1.0), id as u32);
                }
                (Kind::Shape(s), Fill::solid(c))
            }
            Element::Decor(style) => {
                full = true;
                let count = match style {
                    DecorStyle::Particles => 60,
                    DecorStyle::Confetti => 90,
                    DecorStyle::Grid => 20,
                    DecorStyle::Blobs => 5,
                    DecorStyle::Tiles => 4,
                    DecorStyle::Hatch => 150,
                    DecorStyle::Dots => 34,
                    DecorStyle::Diamonds => 5,
                    _ => 14,
                };
                let d = DecorProps {
                    style,
                    size: vec2(w, h),
                    count,
                    scale: 1.0,
                    // Un mur ne bouge pas.
                    speed: if style.is_matter() { 0.0 } else { 1.0 },
                    angle: if style == DecorStyle::Streaks { -20.0 } else { 0.0 },
                    seed: id as u32,
                };
                let fill = match style {
                    s if s.is_place() => Fill::solid(self.vivid().unwrap_or(templates::BLUE)),
                    DecorStyle::Wall => Fill::linear(Color::hex(0xA0927C), Color::hex(0x0D0B09), 0.0),
                    DecorStyle::Plaster => Fill::solid(Color::hex(0xF6F4EF)),
                    DecorStyle::Hatch | DecorStyle::Dots => Fill::solid(ink.alpha(150)),
                    DecorStyle::Diamonds => Fill::solid(ink.alpha(60)),
                    _ => Fill::linear(ink.alpha(130), Color::hex(0xFF3A0A).alpha(130), 0.0),
                };
                (Kind::Decor(d), fill)
            }
            Element::Globe => {
                let g = GlobeProps {
                    style: GlobeStyle::Dots,
                    radius: u * 0.3,
                    speed: 20.0,
                    longitude: 0.0,
                    latitude: 14.0,
                    ocean: Color::hex(0x0E2A63),
                    grid: Color::WHITE.alpha(50),
                    dot: 1.0,
                };
                (Kind::Globe(g), Fill::solid(Color::hex(0x9CC0FF)))
            }
            Element::Object(i) => {
                let a = templates::object(i);
                (self.photo(a, u * 0.6, templates::print_look()), Fill::solid(Color::WHITE))
            }
            Element::Logo => {
                let asset = self.project.keep_asset(templates::logo());
                let size = vec2(u * 0.42, u * 0.42);
                let p = ImageProps::new(asset, size);
                (Kind::Image(p), Fill::solid(Color::WHITE))
            }
        };
        // Un nom reste cinq secondes à l'image, puis repart. Le reste aussi, avant qu'on l'étire.
        let (start, stop) = (t.max(0.0), t.max(0.0) + if matches!(e, Element::Banner(_)) { BANNER } else { crate::track::STAY });
        // Un texte porte son contenu comme nom, et le suivra quand on l'écrira.
        let name = match &kind {
            Kind::Text(p) if p.ticker == 0.0 => p.text.clone(),
            Kind::Banner(b) => b.name.clone(),
            _ => e.label().to_string(),
        };
        let mut l = Layer::new(id, &name, kind, start, stop);
        l.fill = fill;
        l.pos = at.filter(|_| !full).unwrap_or(vec2(w / 2.0, h / 2.0)).into();
        if let Kind::Text(p) = &mut l.kind
            && p.ticker == 0.0
        {
            p.fit = w * 0.92;
        }
        if e == Element::Label {
            // Sur une vidéo claire, un trait blanc a besoin d'une ombre.
            l.shadow = Some(soft_shadow(u));
        }
        if let Kind::Banner(b) = &mut l.kind {
            l.shadow = b.style.is_bare().then(|| soft_shadow(u));
            // Lâché du côté droit, il s'aligne à droite : un nom plus long s'étend vers le milieu.
            b.right = at.is_some_and(|p| p.x > w * 0.66);
            let a = b.area();
            // Sur une vidéo en hauteur, le bas de l'image est pris par les boutons des réseaux.
            let (mx, my) = (w * 0.05, if h > w { h * 0.2 } else { h * 0.08 });
            let p = at.map_or(vec2(mx, h - my - a.y1), |p| {
                let keep = |v: f32, lo: f32, hi: f32| v.within(lo.min(hi), hi);
                let m = u * 0.04;
                vec2(keep(p.x - (a.x0 + a.x1) / 2.0, m - a.x0, w - m - a.x1), keep(p.y, m - a.y0, h - m - a.y1))
            });
            l.pos = vec2(p.x.round(), p.y.round()).into();
        }
        if matches!(e, Element::Shape(k) if k.is_detail()) {
            // C'est tout leur intérêt : ils se dessinent.
            l.enter = Some(Motion::new(Preset::Draw, 0.8f32.min(l.len() as f32 * 0.5)));
        }
        if e == Element::Shape(ShapeKind::Cross) {
            l.stroke = Some(Stroke { color: Color::hex(0xFF3A0A), width: u * 0.004 });
            l.fill = Fill::none();
        }
        // Un texte lâché trop près d'un bord est ramené dans l'image : coupé, il ne se lirait pas.
        if matches!(l.kind, Kind::Text(_)) {
            let a = motion_core::scene::content_area(&l, 0.0);
            let keep = |v: f32, lo: f32, hi: f32, max: f32| if hi - lo <= max { v.within(-lo, max - hi) } else { v };
            l.pos.v = vec2(keep(l.pos.v.x, a.x0, a.x1, w), keep(l.pos.v.y, a.y0, a.y1, h));
        }
        if matches!(e, Element::Bubble | Element::Strip) {
            l.stroke = Some(Stroke { color: Color::hex(0x17131C), width: u * 0.0065 });
            l.enter = Some(Motion::new(Preset::Pop, 0.45));
        }
        if matches!(l.kind, Kind::Toon(_)) {
            l.scale = vec2(u / 1240.0, u / 1240.0).into();
        }
        l.still = matches!(e, Element::Ground | Element::Adjust);
        // Un décor se range derrière tout le reste, pour ne rien cacher.
        if full || e == Element::Ground {
            self.scene_mut().layers.insert(0, l);
        } else {
            self.scene_mut().layers.push(l);
        }
        self.sel = Some(id);
        id
    }

    /// Pose une liste au milieu de l'image, ou là où on la lâche, sans la laisser sortir.
    fn insert_list(&mut self, id: u64, at: Option<Vec2>, t: f64, ink: Color) -> u64 {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let u = w.min(h);
        let (zw, zh) = if w > h * 1.2 { (w * 0.5, h * 0.6) } else { (w * 0.8, if h > w { h * 0.4 } else { h * 0.6 }) };
        let c = at.unwrap_or(vec2(w / 2.0, h / 2.0));
        let (mx, my) = (w * 0.06, h * 0.07);
        let (x, y) = ((c.x - zw / 2.0).within(mx, w - mx - zw), (c.y - zh / 2.0).within(my, h - my - zh));
        let list = List {
            items: ["Premier point", "Deuxième point", "Troisième point"].map(|s| ListItem::new("", s)).into(),
            zone: [x, y, x + zw, y + zh],
            scale: u / 1080.0 * 1.35,
            middle: true,
            ink,
            accent: self.vivid().unwrap_or(Color::hex(0xE4BE66)),
            shade: self.project.on_film(t),
            ..List::default()
        };
        let long = crate::track::STAY.max(list.need().ceil());
        let mut next = self.project.next_id;
        let l = Layer::of_list(id, Element::List.label(), list, 0.0, (t.max(0.0), t.max(0.0) + long), (w, h), &mut || {
            next += 1;
            next - 1
        });
        self.project.next_id = next;
        let list = l.list().cloned();
        self.scene_mut().layers.push(l);
        // Son cadre serre ce qu'elle montre.
        list.into_iter().for_each(|l| self.project.set_list(id, l));
        self.sel = Some(id);
        id
    }

    /// Donne un autre style à un bandeau de nom. Celui qui montre un logo prend celui de l'université.
    pub fn restyle(&mut self, id: u64, style: BannerStyle) {
        let u = self.project.width.min(self.project.height) as f32;
        let bare = self.scene().layer(id).is_some_and(|l| matches!(&l.kind, Kind::Banner(b) if b.logo.is_none()));
        let logo = (style == BannerStyle::Emblem && bare).then(|| self.project.keep_asset(templates::logo()));
        let Some(l) = self.scene_mut().layer_mut(id) else { return };
        let Kind::Banner(b) = &mut l.kind else { return };
        b.logo = logo.or(b.logo);
        // L'ombre qu'on a changée ou ôtée soi-même ne bouge pas.
        if l.shadow == b.style.is_bare().then(|| soft_shadow(u)) {
            l.shadow = style.is_bare().then(|| soft_shadow(u));
        }
        b.restyle(style);
    }

    /// Aligne un bandeau de nom de l'autre côté : il se retourne sur place.
    pub fn flip(&mut self, id: u64) {
        let Some(l) = self.scene_mut().layer_mut(id) else { return };
        let Kind::Banner(b) = &mut l.kind else { return };
        let was = b.area();
        b.right = !b.right;
        let now = b.area();
        let turn = l.rot.v.to_radians();
        let d = (was.x0 - now.x0) * l.scale.v.x;
        l.pos.map(|p| *p = vec2(p.x + d * turn.cos(), p.y + d * turn.sin()));
    }

    /// Couleur la plus vive du projet.
    pub fn accent(&self) -> Color {
        self.vivid().unwrap_or(Color::hex(0xFF7A1A))
    }

    fn vivid(&self) -> Option<Color> {
        let vivid = |c: &Color| c.r.max(c.g).max(c.b) as i32 - c.r.min(c.g).min(c.b) as i32;
        let all = self.project.palette();
        all.into_iter().filter(|c| c.a == 255 && vivid(c) > 120).max_by_key(vivid)
    }

    fn photo(&mut self, a: Arc<Asset>, size: f32, look: PhotoLook) -> Kind {
        let (w, h) = (a.image.width() as f32, a.image.height() as f32);
        let k = size / w.max(h);
        let asset = self.project.new_id();
        self.project.assets.insert(asset, a);
        Kind::Image(ImageProps { look, ..ImageProps::new(asset, vec2(w * k, h * k)) })
    }

    /// Ajoute une image ou une vidéo, ou la met à la place de celle du calque `on`.
    /// `t` : départ du nouveau calque, ou instant affiché quand on en remplace un.
    pub fn import(&mut self, m: Media, on: Option<u64>, at: Option<Vec2>, t: f64) -> u64 {
        let (iw, ih) = m.size();
        // Une image lâchée sur un bandeau de nom devient son logo.
        if let (Some(id), Media::Image(a)) = (on, &m)
            && let Some(Kind::Banner(_)) = self.scene().layer(id).map(|l| &l.kind)
        {
            let logo = self.project.keep_asset(a.freed().map_or(a.clone(), Arc::new));
            if let Some(Kind::Banner(b)) = self.scene_mut().layer_mut(id).map(|l| &mut l.kind) {
                b.logo = Some(logo);
            }
            self.restyle(id, BannerStyle::Emblem);
            self.sel = Some(id);
            return id;
        }
        if let Some(id) = on
            && let Some(Kind::Image(_)) = self.scene().layer(id).map(|l| &l.kind)
        {
            let l = self.scene().layer(id).unwrap();
            let Kind::Image(p) = &l.kind else { unreachable!() };
            let (asset, mode, start) = (p.asset, p.cut.mode, l.start);
            match m {
                Media::Image(a) => self.swap_image(id, asset, a, t),
                Media::Video(v) => {
                    let known = self.project.keep_video(v.clone());
                    self.show(id, known, &Media::Video(v), t);
                    self.set_cut(id, mode, start);
                }
            }
            self.sel = Some(id);
            return id;
        }
        let name = m.name();
        let a = match m {
            Media::Image(a) => a,
            Media::Video(v) => return self.add_video(v, &name),
        };
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let size = (w * 0.8 / iw).min(h * 0.8 / ih) * iw.max(ih);
        let kind = self.photo(a, size, PhotoLook::default());
        let id = self.project.new_id();
        let mut l = Layer::new(id, &name, kind, t, t + crate::track::STAY);
        l.pos = at.unwrap_or(vec2(w / 2.0, h / 2.0)).into();
        self.scene_mut().layers.push(l);
        self.sel = Some(id);
        id
    }

    /// Montre le fichier `m`, rangé sous `known`, sur un calque, à la place du précédent.
    pub(crate) fn show(&mut self, id: u64, known: u64, m: &Media, t: f64) {
        let was = self.media_of(self.scene().layer(id).unwrap());
        self.fits.retain(|f| !f.of(id));
        // Ce qui suivait un objet de l'ancienne image reste où il est.
        if !was.as_ref().is_some_and(|w| w.same(m)) {
            self.project.unhook_from(0, &[id], t);
        }
        let l = self.scene_mut().layer_mut(id).unwrap();
        // Le calque porte le nom de son fichier tant qu'on ne l'a pas renommé.
        if was.is_some_and(|w| w.name() == l.name) {
            l.name = m.name();
        }
        let len = l.len();
        let Kind::Image(p) = &mut l.kind else { return };
        (p.asset, p.back_of) = (known, None);
        // Les coups de pinceau suivaient l'ancienne image, et son fond avait sa couleur à lui.
        (p.cut.touches, p.cut.key, p.wipe) = (Vec::new(), Cut::default().key, None);
        // Le nouveau sujet se cherche tout seul.
        p.center.iter_mut().for_each(|c| c.marks.clear());
        // Une autre vidéo se montre depuis son début, avec les mêmes réglages de son et de vitesse.
        let total = if let Media::Video(v) = m { Some(v.duration) } else { None };
        let old = p.video.take();
        p.video = total.map(|total| {
            let old = old.unwrap_or_default();
            let to = if old.looped { total } else { total.min(len * old.speed) };
            let ramp = old.ramp.map(|r| Ramp { force: r.force, ..Ramp::new(r.kind, 0.0, to, None) });
            Take { from: 0.0, skip: 0.0, ramp, ..old }
        });
        let (iw, ih) = m.size();
        match &mut p.mount {
            // Le cadre reste tel quel, et la nouvelle photo le remplit.
            Some(m) => (m.x, m.y, m.zoom) = (0.0, 0.0, 1.0),
            None => p.size.map(|s| *s = fitted(*s, iw, ih)),
        }
    }

    /// Pose une vidéo. Au format du projet, elle remplit l'image derrière les titres ;
    /// sinon elle tient en entier, devant.
    fn add_video(&mut self, v: Arc<Video>, name: &str) -> u64 {
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        let (iw, ih) = (v.width as f32, v.height as f32);
        let (kx, ky) = (w / iw, h / ih);
        let full = (0.8..=1.25).contains(&(kx / ky));
        let k = if full { kx.max(ky) } else { kx.min(ky) };
        let length = v.duration;
        let asset = self.project.keep_video(v);
        let size = vec2(iw * k, ih * k);
        let look = PhotoLook::default();
        let kind = Kind::Image(ImageProps { look, video: Some(Take::default()), ..ImageProps::new(asset, size) });
        let id = self.project.new_id();
        let mut l = Layer::new(id, name, kind, 0.0, length);
        l.pos = vec2(w / 2.0, h / 2.0).into();
        let layers = &self.scene().layers;
        let backs = layers.iter().take_while(|l| scene::covers(&self.project, l, l.rest_time() - l.start)).count();
        let at = if full { backs } else { layers.len() };
        self.scene_mut().layers.insert(at, l);
        self.sel = Some(id);
        id
    }

    /// Fichier montré par un calque.
    pub fn media_of(&self, l: &Layer) -> Option<Media> {
        match &l.kind {
            Kind::Image(i) if i.video.is_some() => self.project.videos.get(&i.asset).cloned().map(Media::Video),
            Kind::Image(i) => self.project.assets.get(&i.asset).cloned().map(Media::Image),
            _ => None,
        }
    }

    /// Vidéo montrée par le calque choisi.
    pub fn video(&self) -> Option<&Arc<Video>> {
        self.video_of(self.layer()?)
    }

    pub fn video_of(&self, l: &Layer) -> Option<&Arc<Video>> {
        match &l.kind {
            Kind::Image(i) if i.video.is_some() => self.project.videos.get(&i.asset),
            _ => None,
        }
    }

    /// Change la vitesse d'une vidéo : sa barre s'allonge ou se raccourcit.
    pub fn set_speed(&mut self, id: u64, speed: f64) {
        let total = self.scene().layer(id).and_then(|l| self.video_of(l)).map(|v| v.duration);
        if let Some(total) = total {
            self.scene_mut().set_speed(id, speed, total);
        }
    }

    /// Fait varier la vitesse d'une vidéo, ou la rend constante.
    pub fn set_ramp(&mut self, id: u64, ramp: Option<Ramp>) {
        let total = self.scene().layer(id).and_then(|l| self.video_of(l)).map(|v| v.duration);
        if let Some(total) = total {
            self.scene_mut().set_ramp(id, ramp, total);
        }
    }

    /// Pose un mouvement sur le passage montré. L'image affichée à l'instant `now` devient l'action.
    fn add_ramp(&mut self, id: u64, kind: RampKind, now: f64) {
        let Some(l) = self.scene().layer(id) else { return };
        let Some((t, total)) = l.take().zip(self.video_of(l).map(|v| v.duration)) else { return };
        let (from, to) = t.passage(l.len(), total);
        let seen = l.active_at(now).then(|| t.source(now - l.start, total));
        let mut r = Ramp::new(kind, from, to, seen);
        r.force = t.ramp.map_or(r.force, |old| old.force);
        self.set_ramp(id, Some(r));
    }

    /// Le projet, et toutes ses étapes à annuler ou à rétablir ; dans un bloc, celles du film aussi.
    pub(crate) fn steps(&mut self) -> impl Iterator<Item = &mut Project> {
        let left = self.outer.iter_mut().flat_map(Outer::steps);
        self.undo.iter_mut().chain(&mut self.redo).chain([&mut self.project, &mut self.committed]).chain(&mut self.kept).chain(left)
    }

    /// Remet à sa place une vidéo retrouvée, y compris dans les étapes d'annulation.
    pub fn relink(&mut self, lost: &Arc<Video>, found: Arc<Video>) {
        for p in self.steps() {
            p.videos.values_mut().filter(|v| **v == *lost).for_each(|v| *v = found.clone());
        }
    }

    // ------------------------------------------------------------ calques

    /// Supprime ce qui est choisi. Ce qui suivait un calque supprimé reste où il est à l'instant affiché, `now`.
    /// Tout ce que la timeline montre choisi s'en va, y compris les calques liés d'un modèle.
    pub fn delete(&mut self, now: f64) {
        if self.many() {
            return self.delete_many(now);
        }
        if self.caption().is_some() {
            self.project.drop_caption(self.sel.unwrap_or_default(), self.piece);
            self.sel = None;
        }
        if let Some(id) = self.sel.take() {
            self.forget_focus(&[id]);
            self.keep_rows();
            self.project.unhook_from(0, &[id], now);
            self.scene_mut().layers.retain(|l| l.id != id);
            self.project.sounds.retain(|s| s.id != id);
            self.project.tidy_links();
        }
    }

    /// Ces calques s'en vont : aucune caméra ne fera plus la mise au point dessus.
    pub(crate) fn forget_focus(&mut self, ids: &[u64]) {
        for l in &mut self.scene_mut().layers {
            if let Kind::Camera(Rig { camera: Some(c), .. }) = &mut l.kind {
                c.focus.retain(|f| !ids.contains(&f.on));
            }
        }
    }

    pub fn duplicate(&mut self) {
        if self.many() {
            self.double(true);
            return;
        }
        if let Some(mut s) = self.sound().cloned() {
            // La copie prend la suite, s'il reste de la place dans la vidéo. Elle n'est attachée à rien.
            let end = self.sound_end(&s);
            s.cue.iter_mut().for_each(|c| c.on = None);
            if end < self.project.duration() - MIN_SOUND {
                s.start = end;
            }
            s.id = self.project.new_id();
            self.sel = Some(s.id);
            self.project.sounds.push(s);
            return;
        }
        let Some(mut l) = self.layer().cloned() else { return };
        let i = self.scene().index_of(l.id).unwrap();
        let pairs = l.renumber(&mut || self.project.new_id());
        follow::remap(&mut l, &pairs[1..]);
        self.project.copy_cues(&pairs);
        l.locked = false;
        step_aside(&mut l);
        self.sel = Some(l.id);
        self.scene_mut().layers.insert(i + 1, l);
        self.project.copy_links(&pairs[1..]);
    }

    /// Coupe en deux ce qui est choisi, ou tout ce qu'on voit et qu'on entend si rien ne l'est.
    /// Faux si un sous-titre ne peut pas l'être là.
    pub fn split(&mut self, t: f64) -> bool {
        if self.sel.is_none() {
            self.cut_through(t);
            return true;
        }
        let text = self.caption().is_some();
        self.cut_all(&self.chosen(), t) || !text
    }

    /// Coupe un calque ou un son, à cet instant de la vidéo. Renvoie la seconde moitié.
    pub(crate) fn split_other(&mut self, id: u64, t: f64) -> Option<u64> {
        let new = self.project.new_id();
        if let Some(i) = self.project.sounds.iter().position(|s| s.id == id) {
            let total = self.sound_length(&self.project.sounds[i]);
            let b = self.project.sounds[i].split(t, new, total)?;
            self.project.sounds.insert(i + 1, b);
            return Some(new);
        }
        let late = self.late_cues(id, t);
        let s = self.scene_mut();
        let i = s.index_of(id)?;
        let mut b = s.layers[i].split(t, new)?;
        if b.block().is_some() {
            self.part_ways(&mut b, &late);
        }
        let new = b.id;
        self.scene_mut().layers.insert(i + 1, b);
        // C'est maintenant la seconde moitié qui s'en va.
        for c in self.project.sounds.iter_mut().filter_map(|s| s.cue.as_mut()) {
            if c.on == Some(Hook::Exit(id)) {
                c.on = Some(Hook::Exit(new));
            }
        }
        Some(new)
    }

    /// Début et fin de ce qui est choisi, dans la vidéo.
    pub fn extent(&self) -> Option<(f64, f64)> {
        self.span(&self.chosen())
    }

    /// Rogne un côté de ce qui est choisi à l'instant `t` de la vidéo. Un clip qui est tout entier de l'autre côté
    /// ne bouge pas.
    pub fn trim(&mut self, edge: Edge, t: f64) {
        let ids = self.chosen();
        let alone = ids.len() < 2;
        let reach = |d: &Doc, id: &u64| d.span_of(*id).is_some_and(|(a, b)| if edge == Edge::Start { t < b } else { t > a });
        let ids: Vec<u64> = ids.into_iter().filter(|id| alone || reach(self, id)).collect();
        self.each(&ids, |d| d.trim_one(edge, t));
    }

    pub(crate) fn trim_one(&mut self, edge: Edge, t: f64) {
        let film = self.project.duration();
        if let Some(l) = self.layer_mut() {
            if l.locked {
                return;
            }
            if crate::track::roams(l) {
                let id = l.id;
                self.trim_clip(id, edge, t);
                return;
            }
            // Les deux côtés d'une transition vont ensemble.
            let half = if edge == Edge::Start { l.seam() - t } else { t - l.seam() };
            let long = if matches!(&l.kind, Kind::Pass(p) if p.late) { half } else { half * 2.0 };
            crate::join::spread(l, long.max(0.0), film);
        } else if let Some(s) = self.sound().cloned() {
            let Some(a) = self.project.audios.get(&s.audio).cloned() else { return };
            let total = a.duration();
            let mut new = s.clone();
            match edge {
                Edge::Start => new.trim_start(t, total),
                Edge::End => new.len = (t - s.start).within(MIN_SOUND, s.max_len(total).min((film - s.start).max(MIN_SOUND))),
            }
            new.trimmed();
            new.recut(&a);
            *self.sound_mut(s.id).unwrap() = new;
            self.project.place_cues();
        } else if let Some(s) = self.shown().filter(|_| !self.captions_locked()) {
            self.project.trim_caption(s.id, s.piece, edge, t);
            self.pick_near(if edge == Edge::Start { t + 0.05 } else { s.start });
        }
    }

    /// Déplace ce qui est choisi : ce côté arrive à l'instant `t` de la vidéo.
    pub fn bring(&mut self, edge: Edge, t: f64) {
        let Some((a, b)) = self.extent() else { return };
        let start = if edge == Edge::Start { t } else { t - (b - a) };
        if self.many() {
            self.shift(start - a, 0);
            return;
        }
        let video = self.project.duration();
        if let Some(l) = self.layer().filter(|l| crate::track::roams(l)) {
            let (id, locked) = (l.id, l.locked);
            let row = crate::track::places(&self.project).iter().find(|p| p.id == id).map(|p| p.row);
            if !locked {
                self.put_clip(id, start, row);
            }
        } else if let Some(l) = self.layer_mut() {
            if !l.locked {
                let len = l.len();
                l.start = start.within(0.0, (video - len).max(0.0));
                l.end = l.start + len;
            }
        } else if let Some(s) = self.sound().cloned() {
            match s.struck() {
                Some(hit) => self.strike(s.id, (hit + start - a).within(0.0, video)),
                None => self.sound_mut(s.id).unwrap().start = start.within(0.0, (video - MIN_SOUND).max(0.0)),
            }
        } else if let Some(s) = self.shown().filter(|_| !self.captions_locked()) {
            self.project.move_caption(s.id, s.piece, start);
            self.pick_near(start + 0.05);
        }
    }

    pub(crate) fn captions_locked(&self) -> bool {
        self.project.captions.as_ref().is_some_and(|t| t.locked)
    }

    /// Tous les endroits où quelque chose commence ou finit : calques, sous-titres.
    pub fn cuts(&self) -> Vec<f64> {
        let p = &self.project;
        let mut out: Vec<f64> = vec![0.0, p.duration()];
        out.extend(crate::track::places(p).iter().filter(|o| o.end > o.start).flat_map(|o| [o.start, o.end]));
        out.extend(p.subtitles().iter().flat_map(|s| [s.start, s.end]));
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        out
    }

    fn keys(&self) -> Vec<f64> {
        if let Some(c) = self.camera() {
            let (from, long) = self.reel();
            return c.keys(long).into_iter().map(|k| from + k.t).collect();
        }
        if let Some(s) = self.sound() {
            return s.volume.keys.iter().map(|k| s.start + k.t).filter(|t| *t <= s.end()).collect();
        }
        let Some(l) = self.layer() else { return Vec::new() };
        let from = l.start;
        let mut out: Vec<f64> = Prop::ALL.iter().flat_map(|p| l.key_times(*p)).map(|t| from + t).collect();
        out.sort_by(f64::total_cmp);
        out
    }

    pub fn has_keys(&self) -> bool {
        !self.keys().is_empty()
    }

    /// Image clé d'après, ou d'avant, l'instant `t` de la vidéo.
    pub fn next_key(&self, t: f64, after: bool, frame: f64) -> Option<f64> {
        let all = self.keys();
        let half = frame * 0.6;
        if after { all.into_iter().find(|k| *k > t + half) } else { all.into_iter().rfind(|k| *k < t - half) }
    }

    /// Adoucit l'arrivée et le départ des images clés à cet instant. Faux s'il n'y en a pas.
    pub fn soften(&mut self, t: f64, frame: f64) -> bool {
        if self.camera().is_some() {
            let Some(i) = self.pose_key(t, frame) else { return false };
            self.ease_pose(i, Ease::Smooth);
            return true;
        }
        if let Some(s) = self.sel.and_then(|id| self.sound_mut(id)) {
            let at = t - s.start;
            let Some(i) = s.volume.keys.iter().position(|k| (k.t - at).abs() < frame * 0.6) else { return false };
            s.volume.keys[i.saturating_sub(1)..=i].iter_mut().for_each(|k| k.ease = Ease::Smooth);
            return true;
        }
        let Some(l) = self.layer_mut().filter(|l| !l.locked) else { return false };
        let at = t - l.start;
        let mut found = false;
        for p in Prop::ALL {
            let all = l.key_times(p);
            let Some(i) = all.iter().position(|k| (k - at).abs() < frame * 0.6) else { continue };
            // Le chemin qui mène ici appartient à l'image clé d'avant.
            all[i.saturating_sub(1)..=i].iter().for_each(|k| l.set_key_ease(p, *k, Ease::Smooth));
            found = true;
        }
        found
    }

    /// Avance ou recule les calques choisis, d'un rang ou tout au bout. Entre eux, l'ordre ne change pas.
    pub fn stack(&mut self, up: bool, far: bool) {
        // Ce sont les pistes qui comptent, entre calques qui se croisent. Ceux qu'on tient et qui se croisent passent
        // ensemble par-dessus, ou par-dessous, ce qu'ils rencontrent.
        let with = (self.sel, self.with.clone());
        let mut mine: Vec<_> = crate::track::places(&self.project).into_iter().filter(|o| self.has(o.id)).collect();
        mine.sort_by_key(|o| if up { o.row as i64 } else { -(o.row as i64) });
        let ids: Vec<u64> = mine.iter().map(|o| o.id).collect();
        for (i, me) in mine.iter().enumerate() {
            let all = crate::track::places(&self.project);
            let row = |id: u64| all.iter().find(|o| o.id == id).map_or(0, |o| o.row);
            let meets = |o: &crate::track::Place| mine.iter().any(|m| m.meets(me.start, me.end) && o.meets(m.start, m.end));
            let met = all.iter().filter(|o| !ids.contains(&o.id) && (o.row > row(me.id)) == up && meets(o)).map(|o| o.row);
            // Le plus proche, ou le plus loin. Ceux qu'on tient et qui sont déjà passés ne se doublent pas.
            let to = if up == far { met.max() } else { met.min() };
            let done = mine[..i].iter().filter(|o| o.meets(me.start, me.end)).map(|o| row(o.id));
            let mate = if up { done.max().filter(|r| *r > row(me.id)) } else { done.min().filter(|r| *r < row(me.id)) };
            let Some(to) = to.into_iter().chain(mate).reduce(|a, b| if up { a.max(b) } else { a.min(b) }) else { continue };
            self.put_clips(&[(me.id, me.start, if up { Some(to) } else { to.checked_sub(1) })]);
        }
        (self.sel, self.with) = with;
    }

    /// Renvoie le nom de ce qui a été copié. `now` : instant affiché.
    pub fn copy(&mut self, now: f64) -> Option<String> {
        let block = self.layer().filter(|l| l.block().is_some()).map(|l| l.name.clone());
        if self.many() || block.is_some() {
            let b = self.bundle()?;
            let name = block.filter(|_| !self.many()).unwrap_or(format!("{} clips", self.chosen().len()));
            self.clipboard = Some(Clip::Many(Box::new(b)));
            return Some(name);
        }
        if let Some(s) = self.sound()
            && let Some(a) = self.project.audios.get(&s.audio)
        {
            let name = s.name.clone();
            self.clipboard = Some(Clip::Sound(s.clone(), a.clone()));
            return Some(name);
        }
        if let Some((c, s)) = self.caption().zip(self.shown()) {
            self.clipboard = Some(Clip::Caption(s.text.clone(), c.look.clone()));
            return Some(s.text);
        }
        let l = self.layer().cloned()?;
        let name = l.name.clone();
        let media = self.media_of(&l);
        let on = [Some(Hook::Enter(l.id)), Some(Hook::Exit(l.id))];
        let with = self.project.sounds.iter().filter(|s| s.cue.is_some_and(|c| on.contains(&c.on)));
        let sounds = with.filter_map(|s| Some((s.clone(), self.project.audios.get(&s.audio)?.clone()))).collect();
        let on = l.follow.as_ref().and_then(|f| self.media_of(self.scene().layer(f.on)?));
        let place = follow::anchor(&self.project, &l, (now - l.start).within(0.0, l.len()));
        let tie = on.zip(place).map(|(media, at)| Tie { media, at });
        self.clipboard = Some(Clip::Layer(l, media, sounds, tie));
        Some(name)
    }

    /// Range dans ce projet le fichier que montre un calque copié. Dans un autre projet, son numéro désignait autre
    /// chose.
    pub(crate) fn adopt(&mut self, l: &mut Layer, media: Option<Media>) {
        self.adopt_all(l, &media.map(|m| (l.id, m)).into_iter().collect::<Vec<_>>());
    }

    /// Pareil pour un bloc et tout ce qu'il contient, chacun désigné par son numéro.
    pub(crate) fn adopt_all(&mut self, l: &mut Layer, media: &[(u64, Media)]) {
        l.each_deep(&mut |l| {
            let own = media.iter().find(|m| m.0 == l.id).map(|m| m.1.clone());
            self.adopt_one(l, own);
        });
    }

    fn adopt_one(&mut self, l: &mut Layer, media: Option<Media>) {
        let new = match media {
            Some(Media::Video(v)) => Some(self.project.keep_video(v)),
            Some(Media::Image(a)) => Some(match self.project.assets.iter().find(|(_, x)| Arc::ptr_eq(x, &a)) {
                Some((id, _)) => *id,
                None => {
                    let id = self.project.new_id();
                    self.project.assets.insert(id, a);
                    id
                }
            }),
            None => None,
        };
        if let (Kind::Image(i), Some(new)) = (&mut l.kind, new) {
            i.asset = new;
        }
    }

    pub fn paste(&mut self, t: f64) {
        let (mut l, media, sounds, tie) = match self.clipboard.clone() {
            Some(Clip::Layer(l, media, sounds, tie)) => (l, media, sounds, tie),
            Some(Clip::Sound(mut s, a)) => {
                s.id = self.project.new_id();
                s.audio = self.keep_audio(a);
                s.start = t;
                if let Some(c) = &mut s.cue {
                    // Collé, un bruitage est libre, et frappe à la tête de lecture.
                    (c.on, c.nudge) = (None, 0.0);
                    s.strike(s.start);
                }
                self.sel = Some(s.id);
                self.project.sounds.push(s);
                return;
            }
            // Les sous-titres sont ceux du film, pas d'un bloc.
            Some(Clip::Caption(..)) if self.inside() => return,
            Some(Clip::Caption(text, look)) => {
                if let Some(id) = self.project.add_caption(t) {
                    self.project.write_caption(id, 0, &text);
                    if let Some(c) = self.project.captions.as_mut().and_then(|t| t.get_mut(id)) {
                        c.look = look;
                    }
                    (self.sel, self.piece) = (Some(id), 0);
                }
                return;
            }
            Some(Clip::Many(b)) => return self.unpack(*b, t),
            None => return,
        };
        self.adopt(&mut l, media);
        // Ailleurs que dans son projet, un calque accroché n'a plus rien à suivre, pas plus que là où l'objet ne se voit pas : il reste où il était.
        let near = l.follow.as_ref().and_then(|f| self.span_of(f.on)).is_some_and(|(a, b)| a < t + l.len() && b > t);
        if let (Some(f), Some(t)) = (&l.follow, tie) {
            let here = self.scene().layer(f.on).and_then(|on| self.media_of(on));
            if !here.is_some_and(|m| m.same(&t.media)) || !near {
                l.unhook(t.at);
            }
        }
        l.id = self.project.new_id();
        for (mut s, a) in sounds {
            (s.id, s.audio) = (self.project.new_id(), self.keep_audio(a));
            if let Some(c) = &mut s.cue {
                c.on = Some(if matches!(c.on, Some(Hook::Exit(_))) { Hook::Exit(l.id) } else { Hook::Enter(l.id) });
            }
            self.project.sounds.push(s);
        }
        let id = l.id;
        self.sel = Some(id);
        self.scene_mut().layers.push(l);
        self.settle_pasted(id, t);
    }

    // ------------------------------------------------------------ sous-titres

    pub fn caption(&self) -> Option<&Caption> {
        self.project.captions.as_ref()?.get(self.sel?)
    }

    /// Le sous-titre choisi, tel qu'il passe dans la vidéo.
    pub fn shown(&self) -> Option<Shown> {
        let c = self.caption()?.id;
        self.project.subtitles().into_iter().find(|s| s.id == c && s.piece == self.piece)
    }

    pub fn pick(&mut self, s: &Shown) {
        (self.sel, self.piece) = (Some(s.id), s.piece);
    }

    /// Après une retouche, le morceau tenu a pu changer de rang : on le retrouve à sa place.
    pub fn pick_near(&mut self, t: f64) {
        let far = |s: &Shown| (s.start - t).abs().min((s.end - t).abs());
        let all = self.project.subtitles();
        let own = || all.iter().filter(|s| Some(s.id) == self.sel);
        if let Some(s) = own().chain(all.iter().filter(|_| own().next().is_none())).min_by(|a, b| far(a).total_cmp(&far(b))) {
            self.pick(&s.clone());
        }
    }

    /// L'apparence qu'on règle : celle du sous-titre choisi s'il a la sienne, sinon celle de tous.
    pub fn look(&self) -> Option<&Look> {
        self.project.look_of(self.caption()?.id)
    }

    pub fn set_look(&mut self, look: Look) {
        let id = self.sel;
        let Some(t) = &mut self.project.captions else { return };
        match id.and_then(|id| t.get_mut(id)).and_then(|c| c.look.as_mut()) {
            Some(own) => *own = look,
            None => self.recut |= self.project.set_look(look),
        }
    }

    /// Donne au sous-titre choisi sa propre apparence, ou lui rend celle de tous.
    pub fn own_look(&mut self, own: bool) {
        let id = self.sel;
        let Some(t) = &mut self.project.captions else { return };
        let all = t.look.clone();
        if let Some(c) = id.and_then(|id| t.get_mut(id)) {
            c.look = own.then_some(all);
        }
    }

    /// Redécoupe selon le style. Le sous-titre choisi reste celui qu'on voit au même moment.
    pub fn recut_captions(&mut self) {
        let at = self.shown().map(|s| s.start);
        self.project.recut();
        self.recut = false;
        if let Some(t) = at {
            self.pick_near(t);
        }
    }

    /// À la fin d'un geste : le découpage suit la nouvelle taille des lettres.
    pub fn settle_captions(&mut self) {
        if std::mem::take(&mut self.recut) {
            self.recut_captions();
        }
    }

    // ------------------------------------------------------------ sons

    pub fn sound(&self) -> Option<&Sound> {
        let id = self.sel?;
        self.project.sounds.iter().find(|s| s.id == id)
    }

    pub fn sound_mut(&mut self, id: u64) -> Option<&mut Sound> {
        self.project.sounds.iter_mut().find(|s| s.id == id)
    }

    /// Durée du fichier d'origine.
    pub fn sound_length(&self, s: &Sound) -> f64 {
        self.project.audios.get(&s.audio).map_or(0.0, |a| a.duration())
    }

    /// Instant où le son se tait vraiment : au plus tard à la fin de la vidéo.
    pub fn sound_end(&self, s: &Sound) -> f64 {
        s.end().min(self.project.duration()).max(s.start)
    }

    pub(crate) fn keep_audio(&mut self, a: Arc<Audio>) -> u64 {
        // Un projet rouvert a relu ses fichiers : le même son se reconnaît à son contenu.
        let same = |x: &Arc<Audio>| Arc::ptr_eq(x, &a) || x.name == a.name && x.bytes == a.bytes;
        if let Some((id, _)) = self.project.audios.iter().find(|(_, x)| same(x)) {
            return *id;
        }
        let id = self.project.new_id();
        self.project.audios.insert(id, a);
        id
    }

    /// Ajoute un son à la vidéo, ou remplace celui du son `on` en gardant ses réglages.
    pub fn add_sound(&mut self, a: Arc<Audio>, on: Option<u64>, at: f64) -> u64 {
        let (total, name) = (a.duration(), a.name.clone());
        let cue = on.and_then(|id| self.sound_mut(id)).filter(|s| s.cue.is_some()).map(|s| s.id);
        if let Some(id) = cue {
            let hit = a.strong(0.0, total);
            self.swap_cue(id, a, hit);
            return id;
        }
        let audio = self.keep_audio(a.clone());
        if let Some(id) = on
            && let Some(s) = self.sound_mut(id)
        {
            (s.audio, s.name, s.offset, s.beat) = (audio, name, 0.0, None);
            if !s.looped {
                s.len = total.max(MIN_SOUND);
            }
            self.sel = on;
            return id;
        }
        let id = self.project.new_id();
        // Un son posé tout au bout ne s'entendrait pas. Sans image, c'est lui qui donne sa longueur à la vidéo.
        let at = if self.bare() { at } else { at.min(self.project.duration() - MIN_SOUND).max(0.0) };
        self.project.sounds.push(Sound::new(id, audio, &a, at));
        self.sel = Some(id);
        id
    }

    /// Pose un son à l'instant où on l'a lâché, même une musique.
    pub fn lay_sound(&mut self, id: u64, t: f64) {
        let end = if self.bare() { f64::MAX } else { self.project.duration() };
        if let Some(s) = self.sound_mut(id).filter(|s| s.cue.is_none()) {
            s.start = t.min(end - MIN_SOUND).max(0.0);
        }
    }

    /// Donne à un clip vidéo un son à part, `a`, entendu à partir de son instant `offset`. Gardé, le clip se tait ;
    /// sinon il s'en va, et le son se pose à l'instant `at` de la vidéo.
    pub fn detach(&mut self, id: u64, a: Arc<Audio>, offset: f64, keep: bool, at: Option<f64>) -> Option<u64> {
        let long = self.project.duration();
        let l = self.project.layer(id)?;
        let (cut, end, mut volume) = (l.start.max(0.0), l.end.min(long), l.take()?.volume.clone());
        volume.shift_keys(l.start - cut);
        let audio = self.keep_audio(a.clone());
        let mut s = Sound::new(self.project.new_id(), audio, &a, cut);
        (s.start, s.offset, s.volume) = (cut, offset, volume);
        s.len = (end - cut).min(s.max_len(a.duration())).max(MIN_SOUND);
        // La voix d'une vidéo ne s'éteint pas toute seule.
        s.fade_out = 0.0;
        self.project.give_voice(id, &s);
        s.start = at.unwrap_or(s.start).min(self.project.duration() - MIN_SOUND).max(0.0);
        let key = s.id;
        self.project.sounds.push(s);
        if keep {
            let l = self.scene_mut().layer_mut(id);
            l.and_then(|l| l.take_mut()).into_iter().for_each(|t| t.muted = true);
        } else {
            self.choose_only(id);
            self.delete(0.0);
        }
        self.sel = Some(key);
        Some(key)
    }

    /// Pose un bruitage, dont le moment fort est `hit`. Attaché, il suit ce qu'il accompagne ; libre, il frappe à
    /// l'instant `at` de la vidéo.
    pub fn add_cue(&mut self, a: Arc<Audio>, hit: f64, on: Option<Hook>, at: f64) -> u64 {
        let audio = self.keep_audio(a.clone());
        let id = self.project.new_id();
        let at = at.within(0.0, (self.project.duration() - MIN_SOUND).max(0.0));
        let mut s = Sound::cue(id, audio, &a, hit, at);
        s.cue.iter_mut().for_each(|c| c.on = on);
        self.project.sounds.push(s);
        self.project.place_cues();
        self.sel = Some(id);
        id
    }

    /// Met un autre bruitage à la place, avec les mêmes réglages et au même moment.
    pub fn swap_cue(&mut self, id: u64, a: Arc<Audio>, hit: f64) {
        let audio = self.keep_audio(a.clone());
        let Some(s) = self.sound_mut(id) else { return };
        let (Some(c), Some(at)) = (s.cue, s.struck()) else { return };
        let to = a.duration().max(MIN_SOUND);
        (s.audio, s.name) = (audio, a.name.clone());
        s.cue = Some(Cue { hit, from: 0.0, to, ..c });
        s.strike(at);
        self.project.place_cues();
        self.sel = Some(id);
    }

    /// Attache un bruitage, ou le laisse libre là où il est.
    pub fn hook(&mut self, id: u64, on: Option<Hook>) {
        if let Some(c) = self.sound_mut(id).and_then(|s| s.cue.as_mut()) {
            (c.on, c.nudge) = (on, 0.0);
        }
        self.project.place_cues();
    }

    /// Fait tomber le moment fort d'un bruitage à l'instant `t` de la vidéo. Attaché, il le reste, avec un décalage.
    pub fn strike(&mut self, id: u64, t: f64) {
        let t = t.within(0.0, self.project.duration());
        let base = self.sound_mut(id).and_then(|s| s.cue?.on).and_then(|h| self.project.moment(h));
        let Some(s) = self.sound_mut(id) else { return };
        match (base, &mut s.cue) {
            (Some(base), Some(c)) => c.nudge = (t - base).within(-cue::NUDGE, cue::NUDGE),
            _ => s.strike(t),
        }
        self.project.place_cues();
    }

    /// Range les bruitages sur le moins de lignes possible, sans qu'ils s'y chevauchent.
    pub fn cue_lanes(&self) -> Vec<Vec<u64>> {
        let mut lanes: Vec<(Vec<u64>, Vec<(f64, f64)>)> = Vec::new();
        for s in self.project.sounds.iter().filter(|s| s.cue.is_some()) {
            let (a, b) = (s.start, self.sound_end(s));
            let free = lanes.iter().position(|(_, l)| l.iter().all(|(x, y)| b <= x + 1e-6 || a >= y - 1e-6));
            let i = free.unwrap_or_else(|| {
                lanes.push(Default::default());
                lanes.len() - 1
            });
            lanes[i].0.push(s.id);
            lanes[i].1.push((a, b));
        }
        lanes.into_iter().map(|l| l.0).collect()
    }

    /// Les autres sons. Les morceaux d'un même fichier qui se suivent partagent une ligne : une voix coupée en reste une.
    pub fn sound_lanes(&self) -> Vec<Vec<u64>> {
        struct Lane {
            audio: u64,
            ids: Vec<u64>,
            spans: Vec<(f64, f64)>,
            last: f64,
        }
        let video = self.project.duration();
        let mut lanes: Vec<Lane> = Vec::new();
        for s in self.project.sounds.iter().filter(|s| s.cue.is_none()) {
            let (a, b) = (s.start, s.end().min(video).max(s.start));
            let free = |l: &&mut Lane| {
                l.audio == s.audio && (a >= l.last - 1e-6 || l.spans.iter().all(|(x, y)| b <= x + 1e-6 || a >= y - 1e-6))
            };
            if let Some(l) = lanes.iter_mut().find(free) {
                l.ids.push(s.id);
                l.spans.push((a, b));
                l.last = l.last.max(b);
            } else {
                lanes.push(Lane { audio: s.audio, ids: vec![s.id], spans: vec![(a, b)], last: b });
            }
        }
        lanes.into_iter().map(|l| l.ids).collect()
    }

    /// En boucle, un son dure jusqu'à la fin de la vidéo, même si elle s'allonge.
    pub fn loop_sound(&mut self, id: u64, on: bool) {
        let Some(total) = self.project.sounds.iter().find(|s| s.id == id).map(|s| self.sound_length(s)) else { return };
        let s = self.sound_mut(id).unwrap();
        s.looped = on;
        if on {
            s.len = FOREVER;
        } else {
            s.offset = s.offset.min((total - MIN_SOUND).max(0.0));
            s.len = s.len.min(s.max_len(total));
        }
    }

    // ------------------------------------------------------------ modèles

    fn template(&self, i: usize) -> Project {
        let mut p = templates::ALL[i].make(self.aspect());
        p.turn(self.project.width, self.project.height);
        p
    }

    /// Pose un modèle à l'instant `t`, au-dessus de tout ce qui s'y trouve. Ceux qui sont faits pour laissent voir la
    /// vidéo qui passe dessous. Rend l'instant où il finit.
    pub fn lay_template(&mut self, i: usize, t: f64) -> f64 {
        let film = templates::ALL[i].group == templates::ON_FILM && self.project.on_film(t);
        let ids = self.project.lay(self.template(i), t, film);
        self.sel = None;
        let end = self.span(&ids).map_or(t, |s| s.1);
        self.choose_many(ids);
        end
    }

    pub fn aspect(&self) -> Aspect {
        let r = self.project.width as f32 / self.project.height as f32;
        if r > 1.2 {
            Aspect::Wide
        } else if r < 0.85 {
            Aspect::Tall
        } else {
            Aspect::Square
        }
    }
}

/// Écarte un peu une copie de son modèle, pour qu'on la voie.
pub(crate) fn step_aside(l: &mut Layer) {
    match &mut l.kind {
        // Le point reste sur l'objet : c'est le titre qui s'écarte.
        Kind::Label(k) if l.follow.is_some() => {
            k.arm.y += 60.0;
            k.pin = k.pin.map(|q| vec2(q.x, q.y + 60.0));
        }
        Kind::Pass(_) => {}
        _ => l.pos.map(|p| *p = vec2(p.x + 40.0, p.y + 40.0)),
    }
}

/// Durée d'un son en boucle : plus longue que n'importe quelle vidéo.
const FOREVER: f64 = 36_000.0;

/// Clarté perçue, de 0 à 255.
pub fn luma(c: Color) -> f32 {
    0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32
}

/// Noir ou blanc cassé, selon ce qui se lit le mieux sur ce fond.
fn contrast(f: &Fill) -> Color {
    if f.mode == FillMode::None || luma(f.c1.v) < 140.0 { Color::hex(0xFBF4E4) } else { Color::hex(0x17130F) }
}

/// Même encombrement que `s`, aux proportions d'une image de `w` × `h`.
fn fitted(s: Vec2, w: f32, h: f32) -> Vec2 {
    let k = (s.x / w).min(s.y / h).max(s.x.max(s.y) / w.max(h) * 0.8);
    vec2(w * k, h * k)
}

/// Netteté donnée d'office à une image agrandie.
pub const FINE: f32 = 0.5;

fn effect(l: &mut Layer, e: Effect, accent: Color) {
    let photo = matches!(l.kind, Kind::Image(_));
    let dark = Color::BLACK;
    match e {
        // Ceux-là demandent plus que le calque : voir `set_speed`, `set_cut` et `set_mount`.
        // Le décor se rebouche en tâche de fond, et ce qu'on efface se peint : l'application s'en occupe.
        Effect::Depth | Effect::Behind | Effect::Wipe | Effect::Flash => {}
        Effect::Center | Effect::Slow | Effect::Fast | Effect::Ramp(_) | Effect::Cut | Effect::Polaroid | Effect::Torn | Effect::Brush => {}
        Effect::Steady => {
            if let Kind::Image(i) = &mut l.kind {
                i.steady.get_or_insert_default();
            }
        }
        Effect::Neat => {
            if let Kind::Image(i) = &mut l.kind {
                i.neat.get_or_insert_default();
            }
        }
        Effect::Fine => {
            if let Kind::Image(i) = &mut l.kind
                && i.look.fine <= 0.0
            {
                i.look.fine = FINE;
            }
        }
        Effect::Marker => {
            // Jaune sous un texte sombre ; sous un texte clair, une couleur où il se lit.
            let mut m = Marker::default();
            if l.fill.mode != FillMode::None && luma(l.fill.c1.v) > 140.0 {
                m.color = if luma(accent) < 120.0 { accent } else { Color::hex(0x5B3DF5) };
            }
            l.marker = Some(m);
        }
        Effect::Echo => {
            if let Kind::Text(t) = &mut l.kind {
                (t.echo, t.ticker) = (Some(Echo { count: 2, cut: 0.68 }), 0.0);
            }
        }
        Effect::Shadow => {
            l.shadow = Some(Shadow { color: dark.alpha(130), offset: vec2(12.0, 18.0), blur: 26.0 });
        }
        Effect::Glow => {
            // Une couleur sombre ne peut pas briller : on prend alors la teinte vive du projet.
            let own = l.fill.c1.v.alpha(255);
            let c = if photo || luma(own) < 90.0 { accent } else { own };
            l.glow = Some(Glow { color: c, radius: 60.0, strength: 0.8 });
        }
        Effect::Shine => l.shine = Some(Shine::default()),
        Effect::Outline => {
            let c = if l.fill.mode == FillMode::None { Color::WHITE } else { contrast(&l.fill) };
            l.stroke = Some(Stroke { color: c, width: 6.0 });
        }
        Effect::Cutout => l.cutout = Some(Stroke { color: Color::hex(0xFBF4E4), width: 12.0 }),
        Effect::Relief => {
            let color = if photo { Color::hex(0x5A5A62) } else { l.fill.c1.v.shade(0.45) };
            let area = motion_core::scene::content_area(l, 0.0);
            let depth = if photo { area.w().max(area.h()) * 0.04 } else { 60.0 };
            l.extrude = Some(Extrude { depth, color });
            if let Kind::Image(i) = &mut l.kind {
                i.relief = Some(Relief::default());
            }
            if l.tilt_y.v == 0.0 && l.tilt_x.v == 0.0 && !l.tilt_y.animated() && !l.tilt_x.animated() {
                // Vu de face, le relief serait invisible.
                (l.tilt_x.v, l.tilt_y.v) = (-10.0, 18.0);
            }
        }
        Effect::Gradient => {
            let c = l.fill.c1.v;
            l.fill = Fill::linear(c, Color::hex(0xFF3A0A), 90.0);
            if c == Color::hex(0xFF3A0A) {
                l.fill.c2.v = Color::hex(0xFFB03A);
            }
        }
        Effect::Blur => l.blur.v = 14.0,
        Effect::MotionBlur => l.motion_blur = true,
        Effect::Print | Effect::Mono => {
            if let Kind::Image(i) = &mut l.kind {
                let look = if e == Effect::Print { templates::print_look() } else { PhotoLook { tone: PhotoTone::Mono, ..Default::default() } };
                i.look = PhotoLook { fine: i.look.fine, ..look };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::scene::covers;

    fn doc() -> Doc {
        Doc::new(Project::fresh(Aspect::Tall), None)
    }

    /// Un film de cette taille et de cette durée, avec une forme cachée qui la tient.
    fn film(w: u32, h: u32, long: f64) -> Doc {
        let mut p = Project::fresh(Aspect::Wide);
        p.set_size(w, h);
        let id = p.new_id();
        let mut l = Layer::new(id, "durée", Kind::Shape(ShapeProps::new(ShapeKind::Rect, 9.0, 9.0)), 0.0, long);
        l.visible = false;
        p.scenes[0].layers.push(l);
        p.scenes[0].duration = long;
        Doc::new(p, None)
    }

    fn model(name: &str) -> Project {
        (templates::ALL.iter().find(|t| t.name == name).unwrap().build)(Aspect::Tall)
    }

    fn reel() -> Project {
        model("Reel affiches")
    }

    fn names(d: &Doc) -> Vec<u64> {
        // Dans l'ordre affiché : du plus proche au plus lointain.
        d.scene().layers.iter().rev().map(|l| l.id).collect()
    }

    #[test]
    fn dropping_an_animation_sets_it_and_undo_removes_it() {
        let mut d = doc();
        let id = d.insert(Element::Title, None, 0.0);
        d.commit();
        assert_eq!(d.apply(id, Drag::Enter(Preset::Blur), 0.0), None);
        d.commit();
        let m = d.layer().unwrap().enter.unwrap();
        assert_eq!((m.preset, m.unit), (Preset::Blur, Unit::Word));
        d.undo();
        assert!(d.layer().unwrap().enter.is_none());
        d.redo();
        assert!(d.layer().unwrap().enter.is_some());
    }

    #[test]
    fn trying_another_entrance_keeps_the_chosen_timing() {
        let mut d = doc();
        let id = d.insert(Element::Title, None, 0.0);
        d.apply(id, Drag::Enter(Preset::Blur), 0.0);
        let m = d.layer_mut().unwrap().enter.as_mut().unwrap();
        (m.dur, m.delay) = (1.7, 0.4);
        d.apply(id, Drag::Enter(Preset::Pop), 0.0);
        let m = d.layer().unwrap().enter.unwrap();
        assert_eq!((m.preset, m.dur, m.delay), (Preset::Pop, 1.7, 0.4));
    }

    #[test]
    fn effects_refuse_layers_they_cannot_change() {
        let mut d = doc();
        let t = d.insert(Element::Title, None, 0.0);
        assert!(d.apply(t, Drag::Effect(Effect::Print), 0.0).is_some());
        let p = d.insert(Element::Object(0), None, 0.0);
        assert!(d.apply(p, Drag::Effect(Effect::Print), 0.0).is_none());
        d.layer_mut().unwrap().locked = true;
        assert!(d.apply(p, Drag::Effect(Effect::Shadow), 0.0).is_some());
        assert!(d.layer().unwrap().shadow.is_none());
    }

    #[test]
    fn every_effect_visibly_changes_a_suitable_layer() {
        // Les deux qui rebouchent un décor passent par l'application, voir `split`, et celui qui efface attend un pinceau.
        for (e, name) in Effect::ALL.into_iter().filter(|e| !matches!(e.0, Effect::Depth | Effect::Behind | Effect::Wipe)) {
            let mut d = doc();
            let id = d.insert(Element::Title, None, 0.0);
            let id = match e {
                _ if matches!(e, Effect::Steady | Effect::Neat) || e.paces() => d.import(Media::Video(video("ecran.mkv")), None, None, 0.0),
                _ if e.suits(&d.layer().unwrap().kind) => id,
                _ => d.insert(Element::Object(0), None, 0.0),
            };
            if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind {
                i.look = PhotoLook::default();
            }
            d.commit();
            assert_eq!(d.apply(id, Drag::Effect(e), 0.0), None, "{name}");
            assert!(d.commit(), "{name} ne change rien");
        }
    }

    #[test]
    fn a_film_is_steadied_and_a_photo_is_not() {
        let mut d = doc();
        let photo = d.insert(Element::Object(0), None, 0.0);
        assert_eq!(d.apply(photo, Drag::Effect(Effect::Steady), 0.0), Some("Cet effet s'applique à une vidéo"));
        let id = d.import(Media::Video(video("ecran.mkv")), None, None, 0.0);
        d.apply(id, Drag::Effect(Effect::Steady), 0.0);
        let own = |d: &mut Doc| if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind { i.steady.as_mut().map(|s| (s.force = 0.8, *s).1) } else { None };
        assert_eq!(own(&mut d), Some(Steady { force: 0.8, still: false }));
        // Le glisser une seconde fois ne remet pas les réglages à zéro.
        d.apply(id, Drag::Effect(Effect::Steady), 0.0);
        assert_eq!(own(&mut d).unwrap().force, 0.8);
    }

    #[test]
    fn grain_leaves_a_film_and_a_photo_grows_well() {
        let mut d = doc();
        let photo = d.insert(Element::Object(0), None, 0.0);
        assert_eq!(d.apply(photo, Drag::Effect(Effect::Neat), 0.0), Some("Cet effet s'applique à une vidéo"));
        let fine = |d: &Doc| if let Kind::Image(i) = &d.layer().unwrap().kind { i.look.fine } else { 0.0 };
        d.apply(photo, Drag::Effect(Effect::Fine), 0.0);
        assert_eq!(fine(&d), FINE);
        // Un autre effet de couleur ne l'enlève pas, et le glisser à nouveau garde le réglage.
        if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind {
            i.look.fine = 0.9;
        }
        for e in [Effect::Fine, Effect::Print, Effect::Mono] {
            d.apply(photo, Drag::Effect(e), 0.0);
            assert_eq!(fine(&d), 0.9, "{e:?}");
        }
        let id = d.import(Media::Video(video("ecran.mkv")), None, None, 0.0);
        d.apply(id, Drag::Effect(Effect::Neat), 0.0);
        assert!(matches!(&d.layer().unwrap().kind, Kind::Image(i) if i.neat == Some(motion_core::Neat::default())));
    }

    #[test]
    fn layers_are_reordered_as_shown() {
        let mut d = doc();
        d.scene_mut().layers.clear();
        let a = d.insert(Element::Title, None, 0.0);
        let b = d.insert(Element::Text, None, 0.0);
        let c = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        assert_eq!(names(&d), [c, b, a]);
        (d.sel = Some(a), d.stack(true, true));
        assert_eq!(names(&d), [a, c, b]);
        (d.sel = Some(a), d.stack(false, true));
        assert_eq!(names(&d), [c, b, a]);
        (d.sel = Some(c), d.stack(false, false));
        assert_eq!(names(&d), [b, c, a]);
        (d.sel = Some(b), d.stack(true, true));
        assert_eq!(names(&d), [b, c, a], "déjà devant, il y reste");
    }

    #[test]
    fn a_dropped_element_lands_where_it_was_released() {
        let mut d = doc();
        d.insert(Element::Shape(ShapeKind::Star), Some(vec2(200.0, 300.0)), 0.5);
        let l = d.layer().unwrap();
        assert_eq!((l.pos.v, l.start), (vec2(200.0, 300.0), 0.5));
        // Un décor couvre toute l'image, quel que soit l'endroit visé, et passe derrière.
        let id = d.insert(Element::Decor(DecorStyle::Rays), Some(vec2(10.0, 10.0)), 0.0);
        assert_eq!(d.scene().layers[0].id, id);
        assert_eq!(d.layer().unwrap().pos.v, vec2(540.0, 960.0));
    }

    #[test]
    fn a_text_dropped_on_an_edge_is_brought_back_inside() {
        let mut d = doc();
        d.insert(Element::Title, Some(vec2(10.0, 1915.0)), 0.0);
        let l = d.layer().unwrap();
        let (a, p) = (motion_core::scene::content_area(l, 0.0), l.pos.v);
        assert!(p.x + a.x0 >= 0.0 && p.y + a.y1 <= 1920.0, "{p:?} {a:?}");
        assert_eq!(l.name, "Ton titre");
    }

    #[test]
    fn a_dark_text_glows_in_a_visible_colour() {
        let mut d = Doc::new(model("Disque rouge"), None);
        let id = d.scene().layers.iter().find(|l| l.name == "raconter ton idée").unwrap().id;
        assert_eq!(d.apply(id, Drag::Effect(Effect::Glow), 0.0), None);
        d.sel = Some(id);
        assert!(luma(d.layer().unwrap().glow.as_ref().unwrap().color) > 60.0);
    }

    fn cut_of(d: &Doc) -> &Cut {
        let Kind::Image(i) = &d.layer().unwrap().kind else { panic!() };
        &i.cut
    }

    #[test]
    fn removing_a_background_is_one_undo_step_and_keeps_the_brush() {
        let mut d = doc();
        let title = d.insert(Element::Title, None, 0.0);
        assert!(d.apply(title, Drag::Effect(Effect::Cut), 0.0).unwrap().contains("photo"));
        let id = d.insert(Element::Object(0), None, 0.0);
        d.commit();
        assert_eq!(d.apply(id, Drag::Effect(Effect::Cut), 0.0), None);
        assert!(d.commit());
        assert_eq!(cut_of(&d).mode, CutMode::Auto);
        d.undo();
        assert_eq!(cut_of(&d).mode, CutMode::Keep);
        d.redo();
        let touch = Touch { keep: true, size: 0.1, points: vec![vec2(0.5, 0.5)], when: None };
        d.set_touches(id, vec![touch.clone()]);
        d.set_cut(id, CutMode::Keep, 0.0);
        d.set_cut(id, CutMode::Auto, 0.0);
        assert_eq!(cut_of(&d).touches, [touch]);
        // Une autre photo n'a pas les mêmes contours : le détourage reste, les coups de pinceau non.
        d.import(Media::Image(templates::object(2)), Some(id), None, 0.0);
        assert_eq!((cut_of(&d).mode, cut_of(&d).touches.len()), (CutMode::Auto, 0));
    }

    #[test]
    fn a_video_is_brushed_over_the_passage_its_layer_shows() {
        let mut d = doc();
        let v = video("suivi.mp4");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        assert!(d.picture(id).is_none());
        d.set_cut(id, CutMode::Auto, 0.0);
        let l = d.scene_mut().layer_mut(id).unwrap();
        (l.start, l.end) = (0.2, 0.7);
        let Kind::Image(i) = &mut l.kind else { panic!() };
        i.video = Some(Take { from: 0.5, speed: 0.5, ..Take::default() });
        // Une demi-seconde au ralenti ×½ montre un quart de seconde du fichier.
        let (film, cut, (from, to)) = d.footage(id).unwrap();
        assert!(Arc::ptr_eq(film, &v) && cut.mode == CutMode::Auto);
        assert!((from - 0.5).abs() < 1e-6 && (to - 0.75).abs() < 1e-6, "{from} {to}");
        assert!((d.footage_at(id, 0.4).unwrap() - 0.6).abs() < 1e-6);
        assert!((d.footage_at(id, 0.0).unwrap() - 0.5).abs() < 1e-6, "avant le calque : sa première image");
        let when = Some(motion_core::cut::When::new(0.6));
        let touch = Touch { keep: true, size: 0.1, points: vec![vec2(0.5, 0.5)], when };
        d.set_touches(id, vec![touch.clone()]);
        d.commit();
        // « Garder » puis « Supprimer » : les traits reviennent.
        d.set_cut(id, CutMode::Keep, 0.0);
        d.set_cut(id, CutMode::Auto, 0.0);
        assert_eq!(cut_of(&d).touches, [touch]);
        // Une autre vidéo repart sans eux, et annuler les rend.
        d.commit();
        d.import(Media::Video(video("images-b.mp4")), Some(id), None, 0.0);
        assert_eq!((cut_of(&d).mode, cut_of(&d).touches.len()), (CutMode::Auto, 0));
        d.commit();
        d.undo();
        assert_eq!(cut_of(&d).touches.len(), 1);
    }

    /// Une image rouge avec un carré bleu au milieu.
    fn plain(back: [u8; 3]) -> Media {
        let mut p = motion_core::tiny_skia::Pixmap::new(200, 100).unwrap();
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let inside = (80..120).contains(&(i % 200)) && (30..70).contains(&(i / 200));
            let c = if inside { [20, 40, 220] } else { back };
            d.copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
        Media::Image(Arc::new(Asset::plain(p)))
    }

    #[test]
    fn the_plain_colour_is_found_once_then_kept() {
        let mut d = doc();
        let id = d.import(plain([200, 30, 30]), None, None, 0.0);
        d.set_cut(id, CutMode::Key, 0.0);
        assert_eq!(cut_of(&d).key, Color::hex(0xC81E1E));
        // Une couleur choisie à la main survit à un aller-retour.
        let l = d.layer().unwrap().clone();
        let blue = d.source_color(&l, 0.0, 0.5, 0.5).unwrap();
        assert_eq!(blue, Color::hex(0x1428DC));
        if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind {
            i.cut.key = blue;
        }
        d.set_cut(id, CutMode::Keep, 0.0);
        d.set_cut(id, CutMode::Key, 0.0);
        assert_eq!(cut_of(&d).key, blue);
        // Le fond d'une autre photo est à chercher de nouveau.
        d.import(plain([30, 160, 60]), Some(id), None, 0.0);
        assert_eq!((cut_of(&d).mode, cut_of(&d).key), (CutMode::Key, Color::hex(0x1EA03C)));
        // Une vidéo donne la couleur de l'image affichée.
        let id = d.import(Media::Video(video("images-b.mp4")), None, None, 0.0);
        let l = d.scene().layer(id).unwrap().clone();
        let c = d.source_color(&l, 0.5, 0.05, 0.05).unwrap();
        assert!(c.r > 170 && c.g < 90, "{c:?}");
    }

    #[test]
    fn replacing_a_photo_keeps_place_and_animation() {
        let mut d = doc();
        let id = d.insert(Element::Object(0), Some(vec2(400.0, 700.0)), 0.0);
        d.apply(id, Drag::Enter(Preset::Pop), 0.0);
        let before = d.layer().unwrap().clone();
        assert_eq!(d.import(Media::Image(templates::object(2)), Some(id), None, 0.0), id);
        let l = d.layer().unwrap();
        assert_eq!((l.pos.v, l.enter), (before.pos.v, before.enter));
        let (Kind::Image(a), Kind::Image(b)) = (&before.kind, &l.kind) else { panic!() };
        assert_ne!(a.asset, b.asset);
        let r = b.size.v.x / b.size.v.y;
        let o = templates::object(2);
        assert!((r - o.image.width() as f32 / o.image.height() as f32).abs() < 0.01);
    }

    fn picture(w: u32, h: u32) -> Media {
        let mut a = Asset::plain(tiny_skia::Pixmap::new(w, h).unwrap());
        a.name = format!("{w}x{h}");
        Media::Image(Arc::new(a))
    }

    fn framed(d: &Doc) -> (Vec2, Option<Mount>) {
        let Kind::Image(i) = &d.layer().unwrap().kind else { panic!() };
        (i.size.v, i.mount.clone())
    }

    fn banner(d: &Doc, id: u64) -> BannerProps {
        let Kind::Banner(b) = &d.scene().layer(id).unwrap().kind else { panic!() };
        b.clone()
    }

    #[test]
    fn a_name_lands_in_the_corner_for_five_seconds() {
        for (w, h) in [(1920, 1080), (1080, 1920), (1080, 1080)] {
            let mut d = film(w, h, 20.0);
            for (style, name) in BannerStyle::ALL {
                let id = d.insert(Element::Banner(style), None, 3.0);
                let l = d.scene().layer(id).unwrap();
                assert_eq!((l.start, l.end), (3.0, 8.0));
                assert_eq!(d.scene().layers.last().unwrap().id, id, "{name} passe devant la vidéo");
                let (a, p) = (motion_core::scene::content_area(l, 2.0), l.pos.v);
                let (wf, hf) = (w as f32, h as f32);
                assert!(p.x + a.x0 > wf * 0.03 && p.x + a.x1 < wf * 0.97, "{name} {w}x{h}");
                assert!(p.y + a.y1 < hf * 0.95 && p.y + a.y0 > hf * 0.55, "{name} {w}x{h}");
                assert_eq!(banner(&d, id).logo.is_some(), style == BannerStyle::Emblem, "{name}");
                assert_eq!(l.fill.c1.v, templates::BLUE, "sans autre couleur vive, le bleu Zurcher");
            }
        }
    }

    #[test]
    fn a_name_dropped_near_an_edge_stays_whole_even_at_the_end_of_the_film() {
        let mut d = film(1920, 1080, 6.0);
        for (x, y) in [(5.0, 1075.0), (1915.0, 1075.0), (1915.0, 4.0), (960.0, 540.0)] {
            let id = d.insert(Element::Banner(BannerStyle::Boxes), Some(vec2(x, y)), 5.9);
            let l = d.scene().layer(id).unwrap();
            let (a, p) = (motion_core::scene::content_area(l, 2.0), l.pos.v);
            assert!(p.x + a.x0 > 20.0 && p.x + a.x1 < 1900.0 && p.y + a.y0 > 20.0 && p.y + a.y1 < 1060.0, "{x} {y} {p:?} {a:?}");
            assert_eq!(banner(&d, id).right, x > 1300.0);
            assert!(l.start == 5.9 && (l.len() - 5.0).abs() < 1e-6, "{} {}", l.start, l.end);
        }
        // Retourné, il reste à la même place.
        let id = d.sel.unwrap();
        let at = |d: &Doc| {
            let l = d.scene().layer(id).unwrap();
            (l.pos.v.x + motion_core::scene::content_area(l, 2.0).x0).round()
        };
        let was = at(&d);
        d.flip(id);
        assert!(banner(&d, id).right);
        assert!((at(&d) - was).abs() < 2.0);
    }

    #[test]
    fn an_image_dropped_on_a_name_becomes_its_logo() {
        let mut d = film(1920, 1080, 6.0);
        let id = d.insert(Element::Banner(BannerStyle::Line), None, 0.0);
        assert!(d.scene().layer(id).unwrap().shadow.is_some());
        if let Kind::Banner(b) = &mut d.layer_mut().unwrap().kind {
            (b.name, b.role) = ("Hanta".into(), "Biologie".into());
        }
        let n = d.scene().layers.len();
        assert_eq!(d.import(Media::Image(templates::sample()), Some(id), None, 1.0), id);
        assert_eq!(d.scene().layers.len(), n, "pas de calque en plus");
        let b = banner(&d, id);
        assert_eq!((b.style, b.name.as_str(), b.role.as_str()), (BannerStyle::Emblem, "Hanta", "Biologie"));
        assert!(Arc::ptr_eq(&d.project.assets[&b.logo.unwrap()], &templates::sample()));
        // Un autre style garde tout, et ne perd le logo que de vue.
        d.restyle(id, BannerStyle::Boxes);
        assert!(d.scene().layer(id).unwrap().shadow.is_none());
        assert_eq!(banner(&d, id).logo, b.logo);
        d.restyle(id, BannerStyle::Emblem);
        assert_eq!(banner(&d, id).logo, b.logo);
    }

    #[test]
    fn a_brush_paints_a_photo_and_a_word_gets_its_copies() {
        let mut d = doc();
        let id = d.import(picture(900, 600), None, None, 0.0);
        d.apply(id, Drag::Effect(Effect::Brush), 0.0);
        assert_eq!(framed(&d).1.unwrap().style, MountStyle::Brush);
        assert_eq!(d.layer().unwrap().enter.unwrap().preset, Preset::Draw);
        let id = d.insert(Element::Title, None, 0.0);
        d.apply(id, Drag::Effect(Effect::Echo), 0.0);
        let Kind::Text(t) = &d.layer().unwrap().kind else { panic!() };
        assert_eq!(t.echo.unwrap().count, 2);
    }

    #[test]
    fn a_photo_goes_in_a_frame_whole_and_comes_back() {
        for (w, h) in [(1600, 900), (900, 1600), (700, 700)] {
            let mut d = doc();
            let id = d.import(picture(w, h), None, None, 0.0);
            let before = framed(&d).0;
            d.apply(id, Drag::Effect(Effect::Polaroid), 0.0);
            let (s, m) = framed(&d);
            let m = m.unwrap();
            let part = m.part(m.window(motion_core::geom::Box2::centered(s.x, s.y)), w as f32, h as f32);
            assert!(part[0].max(part[1]) < 1e-3 && part[2].min(part[3]) > 0.999, "{part:?}");
            assert!(s.x < d.project.width as f32 * 0.83 && s.y < d.project.height as f32 * 0.83);
            // Changer de cadre garde la taille et les réglages.
            if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind {
                i.mount.as_mut().unwrap().zoom = 2.0;
            }
            d.apply(id, Drag::Effect(Effect::Torn), 0.0);
            assert_eq!((framed(&d).0, framed(&d).1.unwrap().zoom), (s, 2.0));
            d.set_mount(id, None);
            let (s, m) = framed(&d);
            assert!(m.is_none() && (s.x / s.y - before.x / before.y).abs() < 1e-3);
        }
    }

    #[test]
    fn replacing_a_framed_photo_keeps_the_frame() {
        let mut d = doc();
        let id = d.import(picture(900, 900), None, None, 0.0);
        d.apply(id, Drag::Effect(Effect::Polaroid), 0.0);
        let before = framed(&d);
        if let Kind::Image(i) = &mut d.layer_mut().unwrap().kind {
            let m = i.mount.as_mut().unwrap();
            (m.x, m.zoom) = (0.7, 3.0);
        }
        d.import(picture(400, 1200), Some(id), None, 0.0);
        assert_eq!(framed(&d), before);
        d.import(Media::Video(video("ecran.mkv")), Some(id), None, 0.0);
        assert_eq!(framed(&d), before);
    }

    #[test]
    fn a_marker_never_hides_its_text() {
        for c in [Color::WHITE, Color::BLACK, Color::hex(0xFFE04A), Color::hex(0x232E65)] {
            let mut d = doc();
            let id = d.insert(Element::Title, None, 0.0);
            d.layer_mut().unwrap().fill = Fill::solid(c);
            assert_eq!(d.apply(id, Drag::Effect(Effect::Marker), 0.0), None);
            let m = d.layer().unwrap().marker.clone().unwrap();
            assert!((luma(m.color) - luma(c)).abs() > 60.0, "{c:?} sur {:?}", m.color);
        }
    }

    #[test]
    fn the_logo_is_kept_once_in_its_own_colours() {
        let mut d = doc();
        d.insert(Element::Logo, None, 0.0);
        d.insert(Element::Logo, None, 0.0);
        assert_eq!(d.project.assets.len(), 1);
        let Kind::Image(i) = &d.layer().unwrap().kind else { panic!() };
        assert_eq!((i.look.clone(), i.size.v.x), (PhotoLook::default(), i.size.v.y));
        assert_eq!(d.layer().unwrap().name, "Logo Zurcher");
    }

    fn video(name: &str) -> Arc<Video> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../motion-core/tests/videos/");
        Arc::new(Video::open(&PathBuf::from(dir).join(name)).unwrap())
    }

    #[test]
    fn the_sound_of_a_clip_lives_apart_from_its_images() {
        let mut d = film(1920, 1080, 12.0);
        let v = video("iphone.mov");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        d.scene_mut().duration = 12.0;
        d.absorb();
        d.move_clip(id, 3.0, None);
        let l = d.layer_mut().unwrap();
        l.end = l.start + 0.5;
        l.take_mut().unwrap().volume = 0.8.into();
        d.absorb();
        let (a, offset) = Audio::of_take(&v, &Take { from: 0.25, ..Take::default() }, 0.5, "Vœux").unwrap();
        let a = Arc::new(a);
        // Sa voix améliorée s'annule comme le reste.
        let film = d.project.videos.keys().copied().next().unwrap();
        d.project.care.insert(film, Care::default());
        assert!(d.commit());
        d.undo();
        assert!(d.project.care.is_empty());
        d.redo();
        // À côté de la vidéo, qui se tait : on entend la même chose qu'avant.
        let s = d.detach(id, a.clone(), offset, true, None).unwrap();
        let s = d.sound_mut(s).unwrap().clone();
        assert_eq!(d.project.care_of(s.audio), Some(&Care::default()));
        assert_eq!((s.name.as_str(), s.start, s.offset, s.len, s.volume.v, s.fade_out), ("Vœux", 3.0, 0.25, 0.5, 0.8, 0.0));
        assert!(d.project.layer(id).unwrap().take().unwrap().muted);
        assert_eq!(d.sel, Some(s.id));
        d.commit();
        d.undo();
        assert!(d.project.sounds.is_empty() && !d.project.layer(id).unwrap().take().unwrap().muted);
        // Glissée sur les sons : les images s'en vont, le son se pose où on l'a lâché.
        d.detach(id, a, offset, false, Some(5.5)).unwrap();
        assert_eq!((d.project.layer(id), d.project.sounds.len(), d.project.sounds[0].start), (None, 1, 5.5));
    }

    #[test]
    fn a_model_is_laid_as_layers_above_what_is_there_and_undone_at_once() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let of = |name: &str| templates::ALL.iter().position(|t| t.name == name).unwrap();
        let (theme, plain) = (of("Thème de l'année"), of("Stop"));
        let id = d.import(Media::Video(video("ecran.mkv")), None, None, 0.0);
        let long = d.project.videos.values().next().unwrap().duration;
        // Un film de douze secondes qui remplit l'image.
        let l = d.layer_mut().unwrap();
        let Kind::Image(i) = &mut l.kind else { panic!() };
        i.size = vec2(1920.0, 1080.0).into();
        i.video.as_mut().unwrap().speed = long / 12.0;
        l.end = 12.0;
        d.tidy();
        d.commit();
        let before = d.project.clone();
        for (i, seen) in [(theme, true), (plain, false)] {
            let end = d.lay_template(i, 3.0);
            d.tidy();
            assert!(end > 3.5 && d.project.scenes.len() == 1 && d.project.duration() == end.max(12.0));
            // La vidéo n'est ni coupée ni déplacée ; un modèle qui a son fond la cache, un modèle fait pour elle non.
            assert_eq!(d.span_of(id), Some((0.0, 12.0)));
            let ground = |l: &&Layer| matches!(l.kind, Kind::Ground) && l.start >= 3.0;
            assert_eq!(d.scene().layers.iter().find(ground).is_none(), seen);
            // Ses calques sont choisis ensemble, et liés.
            let one = d.chosen()[0];
            assert!(d.many() && !d.crowd() && d.project.linked(one).len() > 1);
            d.commit();
            d.undo();
            assert!(d.project == before);
        }
    }

    #[test]
    fn a_video_in_an_empty_film_gives_it_its_duration() {
        let mut d = doc();
        assert!(d.scene().layers.is_empty());
        let v = video("ecran.mkv");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        d.settle_new(id, 0.0);
        d.tidy();
        let l = d.scene().layer(id).unwrap().clone();
        assert!((d.scene().duration - v.duration).abs() < 1e-6 && (l.end - v.duration).abs() < 1e-6 && l.start == 0.0);
        assert_eq!((l.name.as_str(), d.sel), ("ecran", Some(id)));
        // Paysage dans un projet vertical : elle se voit en entier.
        let Kind::Image(i) = &l.kind else { panic!() };
        assert!((i.size.v.x - 1080.0).abs() < 1.0 && i.size.v.y < 1920.0, "{:?}", i.size.v);
        assert!(!covers(&d.project, &l, 0.0));
        assert_eq!(d.video(), Some(&v));
    }

    #[test]
    fn a_video_shaped_like_the_project_goes_behind_the_titles() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let back = d.insert(Element::Shape(ShapeKind::Rect), None, 0.0);
        let Kind::Shape(s) = &mut d.layer_mut().unwrap().kind else { panic!() };
        s.size = vec2(1920.0, 1080.0).into();
        let title = d.insert(Element::Title, None, 0.0);
        let id = d.import(Media::Video(video("ecran.mkv")), None, Some(vec2(10.0, 10.0)), 0.0);
        assert_eq!(names(&d), [title, id, back]);
        let l = d.layer().unwrap();
        assert!(covers(&d.project, l, 0.0));
        // Une vidéo d'un autre format se pose devant.
        let tall = d.import(Media::Video(video("telephone.mp4")), None, None, 0.0);
        assert_eq!(names(&d), [tall, title, id, back]);
        // Le nom suit le fichier, sauf si on l'a changé.
        d.import(Media::Video(video("iphone.mov")), Some(tall), None, 0.0);
        assert_eq!(d.layer().unwrap().name, "iphone");
        d.layer_mut().unwrap().name = "Mon plan".into();
        d.import(Media::Video(video("images-b.mp4")), Some(tall), None, 0.0);
        assert_eq!(d.layer().unwrap().name, "Mon plan");
    }

    #[test]
    fn a_photo_becomes_a_video_and_back() {
        let mut d = doc();
        let id = d.insert(Element::Object(0), Some(vec2(400.0, 700.0)), 0.0);
        d.apply(id, Drag::Enter(Preset::Pop), 0.0);
        let before = d.layer().unwrap().clone();
        assert_eq!(d.import(Media::Video(video("images-b.mp4")), Some(id), None, 0.0), id);
        let l = d.layer().unwrap();
        assert_eq!((l.pos.v, l.enter, l.start, l.end), (before.pos.v, before.enter, before.start, before.end));
        assert_eq!(l.take(), Some(&Take::default()));
        let k = d.layer_mut().unwrap().take_mut().unwrap();
        (k.from, k.volume, k.looped) = (0.4, 0.3.into(), true);
        // Une autre vidéo se montre depuis son début, avec le même volume.
        d.import(Media::Video(video("ecran.mkv")), Some(id), None, 0.0);
        let k = d.layer().unwrap().take().unwrap();
        assert_eq!((k.from, k.volume.v, k.looped), (0.0, 0.3, true));
        d.import(Media::Image(templates::object(1)), Some(id), None, 0.0);
        assert!(d.layer().unwrap().take().is_none() && d.video().is_none());
        d.project.drop_unused_assets();
        assert!(d.project.videos.is_empty());
    }

    #[test]
    fn a_film_lasts_until_the_end_of_its_last_clip() {
        let mut d = doc();
        let v = video("ecran.mkv");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        let l = d.scene_mut().layer_mut(id).unwrap();
        (l.start, l.end, l.take_mut().unwrap().from) = (0.5, 0.5 + v.duration - 0.25, 0.25);
        d.tidy();
        let want = 0.5 + v.duration - 0.25;
        assert!((d.scene().duration - want).abs() < 1e-6, "{} {want}", d.scene().duration);
        assert!((d.layer().unwrap().end - want).abs() < 1e-6);
    }

    #[test]
    fn slowing_a_video_down_then_fitting_the_scene() {
        let mut d = doc();
        let photo = d.insert(Element::Object(0), None, 0.0);
        assert_eq!(d.apply(photo, Drag::Effect(Effect::Slow), 0.0), Some("Cet effet s'applique à une vidéo"));
        let v = video("ecran.mkv");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        d.scene_mut().layer_mut(id).unwrap().end = 1.75;
        let scene = d.scene().duration;
        d.commit();
        assert_eq!(d.apply(id, Drag::Effect(Effect::Slow), 0.0), None);
        assert_eq!((d.layer().unwrap().end, d.scene().duration), (3.5, scene));
        d.commit();
        // Couper, ralentir encore le premier morceau : la suite reste collée, la scène peut suivre.
        let b = d.layer_mut().unwrap().split(2.0, 99).unwrap();
        d.scene_mut().layers.push(b);
        d.set_speed(id, 0.25);
        d.tidy();
        let bar = |d: &Doc, id| d.scene().layer(id).map(|l| (l.start, l.end)).unwrap();
        assert_eq!((bar(&d, id), bar(&d, 99), d.scene().duration), ((0.0, 4.0), (4.0, 5.5), 5.5));
        d.undo();
        d.undo();
        assert_eq!((bar(&d, id), d.scene().layer(id).unwrap().take().unwrap().speed), ((0.0, 1.75), 1.0));
    }

    #[test]
    fn a_movement_lands_on_the_picture_on_screen_and_follows_the_video() {
        let action = Drag::Effect(Effect::Ramp(RampKind::Action));
        let mut d = doc();
        let title = d.insert(Element::Title, None, 0.0);
        assert_eq!(d.apply(title, action, 0.0), Some("Cet effet s'applique à une vidéo"));
        let v = video("images-b.mp4");
        let id = d.import(Media::Video(v.clone()), None, None, 0.0);
        let l = d.scene_mut().layer_mut(id).unwrap();
        (l.start, l.end, l.take_mut().unwrap().from) = (0.5, 2.0, 0.25);
        d.commit();
        let take = |d: &Doc| d.layer().unwrap().take().unwrap().clone();
        let ramp = |d: &Doc| take(d).ramp.unwrap();
        // 1,3 s dans la scène : 1,05 s du fichier. Hors de la barre : le milieu du passage.
        assert_eq!(d.apply(id, action, 1.3), None);
        assert!((ramp(&d).at - 1.05).abs() < 1e-9);
        let (len, long) = (d.layer().unwrap().len(), v.duration);
        let (a, b) = take(&d).passage(len, long);
        assert!((a - 0.25).abs() < 1e-9 && (b - 1.75).abs() < 1e-9 && len > 1.6, "{a} {b} {len}");
        // Tirer le repère et doser la force : une seule étape à annuler, le même passage.
        for (at, force) in [(0.4, 0.5), (1.6, 0.5), (1.6, 0.9)] {
            d.set_ramp(id, Some(Ramp { at, force, ..ramp(&d) }));
        }
        let (a, b) = take(&d).passage(d.layer().unwrap().len(), long);
        assert!((a - 0.25).abs() < 1e-9 && (b - 1.75).abs() < 1e-9);
        // Un autre mouvement garde la force, et l'image hors de la barre ne compte pas.
        assert_eq!(d.apply(id, action, 0.1), None);
        assert!((ramp(&d).at - 1.0).abs() < 1e-9 && ramp(&d).force == 0.9);
        d.tidy();
        let l = d.layer().unwrap().clone();
        assert!((d.scene().duration - l.end.max(5.0)).abs() < 1e-6);
        // La vidéo ralentie autrement garde son mouvement, et la barre suit.
        d.set_speed(id, 2.0);
        assert!((d.layer().unwrap().len() * 2.0 - l.len()).abs() < 1e-6);
        // Remplacée par une vidéo plus courte : le mouvement tombe dedans.
        let short = video("rapide.mp4");
        d.import(Media::Video(short.clone()), Some(id), None, 0.0);
        let r = ramp(&d);
        assert!(r.force == 0.9 && r.at > 0.1 && r.at < short.duration - 0.1, "{r:?}");
        d.undo();
        assert!(take(&d).ramp.is_none() && d.layer().unwrap().end == 2.0);
    }

    #[test]
    fn a_video_can_be_pasted_into_another_project() {
        let mut d = doc();
        d.import(Media::Video(video("images-b.mp4")), None, None, 0.0);
        d.copy(0.0);
        let mut e = Doc::new(reel(), None);
        e.clipboard = d.clipboard.clone();
        e.paste(0.0);
        assert_eq!(e.video().map(|v| &v.path), d.video().map(|v| &v.path));
        // Deux collages ne gardent qu'un fichier.
        e.paste(0.0);
        assert_eq!(e.project.videos.len(), 1);
    }

    #[test]
    fn a_found_video_comes_back_even_in_undo_steps() {
        let mut d = doc();
        let v = video("images-b.mp4");
        let lost = Arc::new(Video::lost("Z:/ailleurs/clip.mp4".into(), v.width, v.height, v.duration));
        d.import(Media::Video(lost), None, None, 0.0);
        d.commit();
        d.insert(Element::Title, None, 0.0);
        d.commit();
        let (_, lost) = d.project.lost_videos().pop().unwrap();
        d.relink(&lost, v.clone());
        assert!(d.project.lost_videos().is_empty() && !d.commit());
        d.undo();
        assert!(d.project.lost_videos().is_empty() && d.project.videos.values().eq([&v]));
        d.redo();
        assert!(d.project.lost_videos().is_empty());
    }

    #[test]
    fn a_pasted_photo_keeps_its_picture() {
        let mut d = Doc::new(reel(), None);
        d.sel = d.scene().layers.iter().find(|l| matches!(l.kind, Kind::Image(_))).map(|l| l.id);
        d.copy(0.0);
        let n = d.scene().layers.len();
        d.paste(0.0);
        assert_eq!(d.scene().layers.len(), n + 1);
        let Kind::Image(i) = &d.layer().unwrap().kind else { panic!() };
        assert!(d.project.assets.contains_key(&i.asset));
    }

    #[test]
    fn saving_clears_the_unsaved_mark() {
        let mut d = doc();
        assert!(!d.dirty());
        d.insert(Element::Title, None, 0.0);
        assert!(d.dirty());
        d.mark_saved("x.motion".into());
        assert!(!d.dirty());
    }

    fn noise(secs: f64) -> Arc<Audio> {
        let pcm = vec![[8_000, 8_000]; (secs * 8_000.0) as usize];
        Arc::new(Audio::decode("Bruit", motion_core::audio::wav(&pcm, 8_000)).unwrap())
    }

    #[test]
    fn a_sound_is_selected_deleted_and_restored_like_a_layer() {
        let mut d = doc();
        let layer = d.insert(Element::Title, None, 0.0);
        let id = d.add_sound(noise(1.0), None, 2.0);
        d.tidy();
        assert_eq!(d.sel, Some(id));
        assert!(d.layer().is_none() && d.sound().unwrap().start == 2.0);
        d.commit();
        d.delete(0.0);
        assert!(d.project.sounds.is_empty() && d.scene().layer(layer).is_some());
        d.undo();
        assert_eq!(d.project.sounds.len(), 1);
        assert!(d.project.audios.contains_key(&d.project.sounds[0].audio));
    }

    #[test]
    fn sounds_are_cut_and_pasted_on_the_time_of_the_whole_video() {
        let mut d = film(1080, 1920, 8.0);
        // Musique de 12 s sur une vidéo de 8 s.
        d.add_sound(noise(12.0), None, 0.0);
        d.split(6.0);
        let ends: Vec<_> = d.project.sounds.iter().map(|s| (s.start, s.end())).collect();
        assert_eq!(ends, [(0.0, 6.0), (6.0, 12.0)]);
        assert_eq!(d.sound_end(&d.project.sounds[1]), 8.0);
        d.copy(0.0);
        d.paste(5.5);
        assert_eq!(d.sound().unwrap().start, 5.5);
        // Le fichier n'est rangé qu'une fois dans le projet.
        assert_eq!(d.project.audios.len(), 1);
    }

    #[test]
    fn a_voice_laid_first_keeps_its_length_and_films_follow_each_other_under_it() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        d.add_sound(noise(21.0), None, 0.0);
        d.tidy();
        assert!((d.project.duration() - 21.0).abs() < 1e-6);
        // Une vidéo plus courte se range dessous, sans rien retirer à la voix.
        let v = video("ecran.mkv");
        let (long, m) = (v.duration, Media::Video(v));
        let first = d.import(m.clone(), None, None, 0.0);
        let l = d.scene().layer(first).unwrap();
        assert!((l.end - long).abs() < 1e-6 && (d.project.duration() - 21.0).abs() < 1e-6, "{} {}", l.end, d.project.duration());
        // La suivante commence où elle finit, sur la même piste.
        let row = |d: &Doc, id: u64| crate::track::places(&d.project).iter().find(|p| p.id == id).unwrap().row;
        let second = d.chain(&m).unwrap();
        let l = d.scene().layer(second).unwrap();
        assert!((l.start - long).abs() < 1e-6 && (l.end - 2.0 * long).abs() < 1e-6 && row(&d, first) == row(&d, second));
        // Une fois la voix couverte, la vidéo s'allonge.
        while d.project.duration() < 21.0 + 1e-6 {
            d.chain(&m).unwrap();
        }
        let end = d.scene().layers.iter().map(|l| l.end).fold(0.0, f64::max);
        assert!((d.project.duration() - end).abs() < 1e-6 && d.project.scenes.len() == 1);
        // Sans son, la première vidéo donne sa durée au projet, et la suite l'allonge.
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        assert_eq!(d.chain(&m), None);
        let first = d.import(m.clone(), None, None, 0.0);
        d.settle_new(first, 0.0);
        d.tidy();
        assert!((d.project.duration() - long).abs() < 1e-6);
        // Un son ajouté à une vidéo déjà montée ne l'allonge pas.
        let id = d.add_sound(noise(21.0), None, 0.0);
        d.tidy();
        assert!(d.has(id) && (d.project.duration() - long).abs() < 1e-6);
    }

    #[test]
    fn a_looped_sound_follows_the_length_of_the_video() {
        let mut d = doc();
        let l = d.insert(Element::Title, None, 0.0);
        let id = d.add_sound(noise(1.0), None, 0.0);
        d.loop_sound(id, true);
        assert_eq!(d.sound_end(d.sound().unwrap()), 5.0);
        d.scene_mut().layer_mut(l).unwrap().end = 8.0;
        d.tidy();
        d.sel = Some(id);
        assert_eq!(d.sound_end(d.sound().unwrap()), 8.0);
        d.loop_sound(id, false);
        assert_eq!(d.sound().unwrap().len, 1.0);
    }

    #[test]
    fn aligning_on_the_beat_is_undone_in_one_go() {
        let mut d = doc();
        d.insert(Element::Title, None, 1.1);
        let id = d.add_sound(noise(12.0), None, 0.0);
        d.sound_mut(id).unwrap().beat = Some(motion_core::Beat { bpm: 100.0, first: 0.1 });
        d.commit();
        let before = d.project.clone();
        assert!(d.project.sync(id).unwrap());
        d.tidy();
        d.commit();
        assert!(d.project.scenes[0].layers[0].start != 1.1);
        d.undo();
        assert!(d.project == before);
    }

    #[test]
    fn replacing_a_sound_keeps_its_settings() {
        let mut d = doc();
        let id = d.add_sound(noise(1.0), None, 1.5);
        // Ses images clés de volume se parcourent et s'adoucissent comme celles d'un calque.
        let at = d.sound().unwrap().start;
        d.sound_mut(id).unwrap().volume.put_key(0.2, 1.0);
        d.sound_mut(id).unwrap().volume.put_key(0.6, 0.2);
        d.sound_mut(id).unwrap().volume.keys[0].ease = Ease::Linear;
        assert!(d.has_keys() && (d.next_key(at, true, 0.04).unwrap() - at - 0.2).abs() < 1e-9);
        assert!(d.soften(at + 0.6, 0.04) && d.sound().unwrap().volume.keys[0].ease == Ease::Smooth);
        d.sound_mut(id).unwrap().volume = 0.4.into();
        // Le tempo, lui, appartenait à l'ancienne musique.
        d.sound_mut(id).unwrap().beat = Some(motion_core::Beat { bpm: 100.0, first: 0.0 });
        d.add_sound(noise(2.0), Some(id), 0.0);
        let s = d.sound().unwrap();
        assert_eq!((s.id, s.start, s.volume.v, s.len, s.beat), (id, 1.5, 0.4, 2.0, None));
        assert_eq!(d.project.sounds.len(), 1);
    }

    fn cue_on(d: &mut Doc, s: Sfx, on: Option<Hook>, at: f64) -> u64 {
        let (a, hit) = cue::ready(s);
        d.add_cue(a, hit, on, at)
    }

    #[test]
    fn an_attached_sound_lives_with_its_layer_through_undo() {
        let mut d = doc();
        let l = d.insert(Element::Title, None, 1.0);
        cue_on(&mut d, Sfx::Impact, Some(Hook::Enter(l)), 0.0);
        d.commit();
        let first = d.project.sounds[0].struck().unwrap();
        d.scene_mut().layer_mut(l).unwrap().start = 2.0;
        d.tidy();
        assert!((d.project.sounds[0].struck().unwrap() - first - 1.0).abs() < 1e-9);
        d.commit();
        d.sel = Some(l);
        d.delete(0.0);
        d.tidy();
        d.commit();
        assert!(d.project.sounds.is_empty());
        d.undo();
        assert_eq!(d.project.sounds.len(), 1);
        d.undo();
        assert!((d.project.sounds[0].struck().unwrap() - first).abs() < 1e-9);
        d.redo();
        d.redo();
        assert!(d.project.sounds.is_empty() && !d.can_redo());
    }

    #[test]
    fn copies_of_a_layer_have_their_own_sound() {
        let mut d = doc();
        let l = d.insert(Element::Title, None, 1.0);
        cue_on(&mut d, Sfx::Pop, Some(Hook::Enter(l)), 0.0);
        cue_on(&mut d, Sfx::Whip, Some(Hook::Exit(l)), 0.0);
        d.sel = Some(l);
        d.duplicate();
        assert_eq!(d.project.sounds.len(), 4);
        d.sel = Some(l);
        d.copy(0.0);
        d.paste(0.0);
        assert_eq!(d.project.sounds.len(), 6);
        // Chaque fichier n'est rangé qu'une fois.
        assert_eq!(d.project.audios.len(), 2);
        d.delete(0.0);
        d.tidy();
        assert_eq!(d.project.sounds.len(), 4);
        // Collé dans un autre projet, le calque garde ses sons.
        let mut e = doc();
        e.clipboard = d.clipboard.clone();
        e.paste(0.0);
        e.tidy();
        assert_eq!((e.project.sounds.len(), e.project.audios.len()), (2, 2));
    }

    #[test]
    fn cutting_a_layer_leaves_each_sound_with_the_right_half() {
        let mut d = doc();
        let l = d.insert(Element::Title, None, 1.0);
        cue_on(&mut d, Sfx::Pop, Some(Hook::Enter(l)), 0.0);
        cue_on(&mut d, Sfx::Whip, Some(Hook::Exit(l)), 0.0);
        d.tidy();
        let before: Vec<_> = d.project.sounds.iter().map(|s| s.struck().unwrap()).collect();
        d.sel = Some(l);
        d.split(3.0);
        d.tidy();
        let after: Vec<_> = d.project.sounds.iter().map(|s| s.struck().unwrap()).collect();
        assert_eq!(before, after);
    }

    #[test]
    fn a_sound_is_replaced_shifted_detached_and_pasted() {
        let mut d = doc();
        let l = d.insert(Element::Title, None, 2.0);
        let id = cue_on(&mut d, Sfx::Pop, Some(Hook::Enter(l)), 0.0);
        let at = d.sound().unwrap().struck().unwrap();
        d.strike(id, at + 0.3);
        d.sound_mut(id).unwrap().volume = 0.5.into();
        let (a, hit) = cue::ready(Sfx::Riser);
        d.swap_cue(id, a, hit);
        let s = d.sound().unwrap();
        assert!((s.struck().unwrap() - at - 0.3).abs() < 1e-9 && s.volume.v == 0.5 && s.name == Sfx::Riser.label());
        // Un fichier choisi à la main prend la place du bruitage de la même façon.
        d.add_sound(noise(1.0), Some(id), 0.0);
        assert!((d.sound().unwrap().struck().unwrap() - at - 0.3).abs() < 1e-9);
        d.hook(id, None);
        d.scene_mut().layer_mut(l).unwrap().start = 0.0;
        d.tidy();
        assert!((d.sound().unwrap().struck().unwrap() - at - 0.3).abs() < 1e-9);
        d.copy(0.0);
        d.paste(4.0);
        assert!((d.sound().unwrap().struck().unwrap() - 4.0).abs() < 1e-9);
        d.sel = Some(id);
        d.hook(id, Some(Hook::Enter(l)));
        d.duplicate();
        assert!(d.sound().unwrap().cue.unwrap().on.is_none());
    }

    #[test]
    fn sounds_share_a_row_until_they_overlap() {
        let mut d = doc();
        let a = cue_on(&mut d, Sfx::Click, None, 1.0);
        let b = cue_on(&mut d, Sfx::Impact, None, 2.0);
        let c = cue_on(&mut d, Sfx::Pop, None, 2.5);
        let e = cue_on(&mut d, Sfx::Click, None, 0.2);
        d.add_sound(noise(1.0), None, 0.0);
        assert_eq!(d.cue_lanes(), [vec![a, b, e], vec![c]]);
    }

    /// Une voix coupée au couteau reste sur sa ligne ; un morceau posé par-dessus un autre a la sienne.
    #[test]
    fn the_pieces_of_a_sound_share_one_line() {
        let mut d = doc();
        d.project.scenes[0].duration = 20.0;
        let mut one = |audio: u64, start: f64, len: f64| {
            let mut s = Sound::new(d.project.new_id(), audio, &noise(1.0), start);
            s.len = len;
            d.project.sounds.push(s);
            d.project.sounds.last().unwrap().id
        };
        let (a, music, b, c, over) = (one(7, 0.0, 2.0), one(8, 0.0, 9.0), one(7, 4.0, 2.0), one(7, 2.0, 2.0), one(7, 5.0, 3.0));
        assert_eq!(d.sound_lanes(), [vec![a, b, c], vec![music], vec![over]]);
    }

    /// Une voix de dix secondes, un mot par demi-seconde.
    fn spoken() -> (Doc, Vec<Shown>) {
        let mut d = doc();
        d.project.scenes[0].duration = 12.0;
        let id = d.add_sound(noise(10.0), None, 0.0);
        let of = Source::Sound(d.sound_mut(id).unwrap().audio);
        let word = |(i, w): (usize, &str)| {
            let at = i as f64 * 0.5 + if i > 3 { 2.0 } else { 0.0 };
            listen::Heard { text: w.into(), from: at, to: at + 0.4 }
        };
        let words: Vec<_> = "Nous sommes venus étudier. La vie est simple ici.".split(' ').enumerate().map(word).collect();
        assert_eq!(d.project.caption_words(of, &words), 2);
        d.commit();
        let all = d.project.subtitles();
        d.pick(&all[0]);
        (d, all)
    }

    fn lines(d: &Doc) -> Vec<String> {
        d.project.subtitles().into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn the_playhead_trims_and_brings_what_is_chosen() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        d.scene_mut().duration = 10.0;
        let id = d.insert(Element::Title, None, 1.0);
        d.sel = Some(id);
        d.layer_mut().unwrap().end = 7.0;
        assert_eq!(d.extent(), Some((1.0, 7.0)));
        d.trim(Edge::Start, 2.0);
        d.trim(Edge::End, 5.0);
        assert_eq!(d.extent(), Some((2.0, 5.0)));
        d.bring(Edge::End, 9.0);
        assert_eq!(d.extent(), Some((6.0, 9.0)));
        d.bring(Edge::Start, 9.5);
        // Au-delà de la fin, la vidéo s'allonge.
        assert_eq!((d.extent(), d.project.duration()), (Some((9.5, 12.5)), 12.5));
        d.layer_mut().unwrap().locked = true;
        d.trim(Edge::Start, 11.0);
        d.bring(Edge::Start, 0.0);
        assert_eq!(d.extent(), Some((9.5, 12.5)));
        // Un son, compté sur toute la vidéo.
        let s = d.add_sound(noise(6.0), None, 0.0);
        d.sel = Some(s);
        d.trim(Edge::Start, 1.0);
        d.trim(Edge::End, 4.0);
        assert_eq!((d.sound().unwrap().offset, d.extent()), (1.0, Some((1.0, 4.0))));
        d.bring(Edge::Start, 3.0);
        assert_eq!((d.sound().unwrap().offset, d.extent()), (1.0, Some((3.0, 6.0))));
        assert_eq!(d.cuts(), [0.0, 9.5, 12.5]);
    }

    #[test]
    fn a_caption_answers_the_same_keys_as_a_layer() {
        let (mut d, _) = spoken();
        let s = d.project.subtitles()[0].clone();
        d.pick(&s);
        let (a, b) = d.extent().unwrap();
        d.trim(Edge::End, b - 0.4);
        assert!((d.extent().unwrap().1 - (b - 0.4)).abs() < 1e-6);
        d.trim(Edge::Start, a + 0.3);
        assert!((d.extent().unwrap().0 - (a + 0.3)).abs() < 1e-6);
        d.project.captions.as_mut().unwrap().locked = true;
        let before = d.extent();
        d.bring(Edge::Start, 0.0);
        assert_eq!(d.extent(), before);
    }

    #[test]
    fn key_images_are_visited_and_softened() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let id = d.insert(Element::Title, None, 1.0);
        d.sel = Some(id);
        assert!(!d.has_keys() && !d.soften(1.0, 0.04));
        let l = d.layer_mut().unwrap();
        for t in [0.0, 1.0, 2.0] {
            l.opacity.set(t, t as f32 / 2.0, true);
            l.set_key_ease(Prop::Opacity, t, Ease::Linear);
        }
        assert_eq!(d.next_key(1.0, true, 0.04), Some(2.0));
        assert_eq!(d.next_key(2.0, false, 0.04), Some(1.0));
        assert_eq!(d.next_key(3.0, true, 0.04), None);
        assert!(d.soften(2.0, 0.04));
        let l = d.layer().unwrap();
        assert_eq!([0.0, 1.0, 2.0].map(|t| l.key_ease(Prop::Opacity, t).unwrap()), [Ease::Smooth, Ease::Smooth, Ease::Linear]);
    }

    #[test]
    fn a_layer_climbs_and_goes_down_the_pile() {
        let mut d = Doc::new(Project::fresh(Aspect::Wide), None);
        let ids: Vec<u64> = (0..3).map(|_| d.insert(Element::Title, None, 0.0)).collect();
        let order = |d: &Doc| -> Vec<usize> { d.scene().layers.iter().filter_map(|l| ids.iter().position(|i| *i == l.id)).collect() };
        d.sel = Some(ids[0]);
        d.stack(true, false);
        assert_eq!(order(&d), [1, 0, 2]);
        d.stack(true, true);
        d.stack(true, false);
        assert_eq!(order(&d), [1, 2, 0]);
        d.stack(false, true);
        assert_eq!(order(&d), [0, 1, 2]);
    }

    #[test]
    fn a_caption_is_cut_copied_deleted_and_restored_like_a_layer() {
        let (mut d, all) = spoken();
        d.tidy();
        assert_eq!(d.shown().as_ref(), Some(&all[0]));
        // Avant le premier mot, il n'y a rien à couper.
        assert!(!d.split(0.01));
        assert!(d.split(1.0) && d.commit());
        assert_eq!(lines(&d), ["Nous sommes", "venus étudier.", "La vie est simple ici."]);
        assert_eq!(d.shown().unwrap().text, "venus étudier.");
        assert_eq!(d.copy(0.0).unwrap(), "venus étudier.");
        d.delete(0.0);
        assert!(d.commit() && d.sel.is_none());
        assert_eq!(lines(&d), ["Nous sommes", "La vie est simple ici."]);
        d.paste(8.0);
        assert!((d.shown().unwrap().start - 8.0).abs() < 1e-6);
        assert_eq!(lines(&d)[2], "venus étudier.");
        (0..3).for_each(|_| d.undo());
        assert_eq!(lines(&d), ["Nous sommes venus étudier.", "La vie est simple ici."]);
        assert!(d.sel.is_none());
        // Les autres calques et les sons n'ont pas bougé.
        assert_eq!(d.project.sounds.len(), 1);
    }

    #[test]
    fn a_style_changes_all_the_captions_or_only_one() {
        let (mut d, _) = spoken();
        let (w, h) = (d.project.width, d.project.height);
        d.set_look(Look::new(Style::Single, w, h));
        // Le découpage attend la fin du geste, et le choix reste au même endroit.
        assert_eq!(lines(&d).len(), 2);
        d.settle_captions();
        assert!(lines(&d).len() > 2);
        assert!(d.shown().unwrap().start < 0.1);
        d.own_look(true);
        let mine = Look { color: Color::hex(0xFF0000), ..d.look().unwrap().clone() };
        d.set_look(mine.clone());
        let id = d.sel.unwrap();
        let other = d.project.subtitles().into_iter().find(|s| s.id != id).unwrap();
        assert_eq!(d.project.look_of(id), Some(&mine));
        assert_ne!(d.project.look_of(other.id), Some(&mine));
        d.own_look(false);
        assert_eq!(d.project.look_of(id), d.project.look_of(other.id));
    }

    #[test]
    fn a_reopened_project_keeps_each_file_once() {
        let mut d = doc();
        cue_on(&mut d, Sfx::Click, None, 1.0);
        let mut e = Doc::new(Project::from_json(&d.project.to_json().unwrap()).unwrap(), None);
        cue_on(&mut e, Sfx::Click, None, 2.0);
        assert_eq!((e.project.sounds.len(), e.project.audios.len()), (2, 1));
    }
}
