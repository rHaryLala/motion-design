//! Les templates fournis. Chacun existe dans les trois formats et peut aussi être ajouté,
//! comme une ou plusieurs scènes, à un projet déjà commencé.

use crate::audio::Sound;
use crate::cue::{self, Hook};
use crate::model::*;
use crate::paper::{Mount, MountStyle};
use crate::presets::{LoopMotion, LoopPreset, Motion, Preset, Unit};
use crate::series::{Screen, Series, Share, Slot};
use crate::sfx::Sfx;
use crate::camera::{Make, Move};
use crate::{Anim, CutMode, Ease, Key, List, ListItem, ListStyle};
use std::sync::{Arc, OnceLock};

mod advert;
mod campus;
mod filmed;
mod hooks;
mod intros;
mod journey;
mod news;
mod onfilm;
mod passes;
mod reel;
mod school;
mod stories;
mod toons;

pub struct Template {
    pub name: &'static str,
    pub about: &'static str,
    pub group: &'static str,
    pub build: fn(Aspect) -> Project,
}

/// Bleu Zurcher, la couleur principale des modèles de l'université.
pub const BLUE: Color = Color::hex(0x2246D2);

/// Famille des modèles qu'on lâche sur une vidéo.
pub const ON_FILM: &str = "À poser sur ta vidéo";

pub const GROUPS: [&str; 9] = ["Université Zurcher", ON_FILM, "Intros de logo", "Hooks", "Histoires", "Dessin animé", "Affiches", "Titres", "News"];

pub const ALL: &[Template] = &[
    Template {
        name: "Inscriptions",
        about: "Le mot se répète et se découpe, puis les filières et le contact",
        group: "Université Zurcher",
        build: |a| project("Inscriptions", a, &[school::open, school::fields, school::contact]),
    },
    Template {
        name: "Événement",
        about: "La caméra tourne autour d'un grand titre, puis la date et le lieu",
        group: "Université Zurcher",
        build: |a| project("Événement", a, &[school::event, school::date]),
    },
    Template {
        name: "Tournoi",
        about: "Une seule photo, ouverte en deux : le titre passe derrière les joueurs",
        group: "Université Zurcher",
        build: |a| project("Tournoi", a, &[filmed::tournament, school::match_day]),
    },
    Template {
        name: "Publicité",
        about: "Panneaux inclinés, ton sujet au centre, des chiffres qui montent, puis le logo sur son socle",
        group: "Université Zurcher",
        build: |a| project("Publicité", a, &[advert::product, advert::podium]),
    },
    Template {
        name: "Campus en vol",
        about: "La caméra file entre tes photos, jusqu'au titre et au logo",
        group: "Université Zurcher",
        build: |a| one("Campus en vol", a, filmed::flight),
    },
    Template {
        name: "Journal du campus",
        about: "Les photos s'assemblent en un mur d'images, puis tes informations",
        group: "Université Zurcher",
        build: |a| project("Journal du campus", a, &[school::wall, school::story]),
    },
    Template {
        name: "Histoire",
        about: "Une photo d'archive peinte au pinceau, et l'année qui tourne",
        group: "Université Zurcher",
        build: |a| project("Histoire", a, &[school::past, school::past]),
    },
    Template {
        name: "Diplômés",
        about: "La mise au point passe d'un diplômé à l'autre, puis son portrait",
        group: "Université Zurcher",
        build: |a| project("Diplômés", a, &[filmed::trio, school::graduate]),
    },
    Template {
        name: "2026 → 2027",
        about: "L'année qui finit brûle et laisse apparaître la nouvelle",
        group: "Université Zurcher",
        build: |a| project("2026 → 2027", a, &[passes::old_year, passes::new_year]),
    },
    Template {
        name: "Campus en pop-up",
        about: "Chaque personne surgit, découpée, sur l'image d'avant",
        group: "Université Zurcher",
        build: |a| project("Campus en pop-up", a, &[passes::popup, passes::popup, passes::popup, passes::popup]),
    },
    Template {
        name: "Pensée de la semaine",
        about: "Un verset qui remplit l'image, mot après mot",
        group: "Université Zurcher",
        build: |a| one("Pensée de la semaine", a, school::thought),
    },
    Template {
        name: "Affiches Zurcher",
        about: "Six affiches bleu et or qui suivent ta phrase, mot par mot, jusqu'au logo",
        group: "Université Zurcher",
        build: reel::zurcher,
    },
    Template {
        name: "Programme",
        about: "La date, puis les heures de la journée le long d'un fil",
        group: "Université Zurcher",
        build: |a| project("Programme", a, &[school::date, campus::program]),
    },
    Template {
        name: "Conférence",
        about: "L'intervenant et son sujet, puis la date et le lieu",
        group: "Université Zurcher",
        build: |a| project("Conférence", a, &[campus::speaker, campus::talk_day]),
    },
    Template {
        name: "Compte à rebours",
        about: "Trois, deux, un, puis ton annonce",
        group: "Université Zurcher",
        build: |a| project("Compte à rebours", a, &[campus::count, campus::count, campus::count, campus::reveal]),
    },
    Template {
        name: "Témoignage",
        about: "Une phrase, mot après mot, et la personne qui la dit",
        group: "Université Zurcher",
        build: |a| project("Témoignage", a, &[campus::testimony, campus::sign]),
    },
    Template {
        name: "Vie de campus",
        about: "Un verbe par photo : étudier, croire, bouger, grandir, puis le logo",
        group: "Université Zurcher",
        build: |a| project("Vie de campus", a, &[campus::life, campus::life, campus::life, campus::life, campus::sign]),
    },
    Template {
        name: "L'année en chiffres",
        about: "Trois nombres qui montent, chacun avec sa barre",
        group: "Université Zurcher",
        build: |a| project("L'année en chiffres", a, &[campus::tally, campus::sign]),
    },
    Template {
        name: "Soirée musicale",
        about: "Deux projecteurs, de la poussière dorée et un titre qui brille",
        group: "Université Zurcher",
        build: |a| one("Soirée musicale", a, campus::concert),
    },
    Template {
        name: "Écran de fin",
        about: "Dix secondes, avec la place de deux vidéos conseillées et du bouton d'abonnement",
        group: "Université Zurcher",
        build: |a| one("Écran de fin", a, campus::ending),
    },
    Template {
        name: "Vidéo de vœux",
        about: "Toute la vidéo : ouverture, année nouvelle, mots clés, points clés, thème, verset, vœux",
        group: "Université Zurcher",
        build: |a| {
            let all = [onfilm::opening, onfilm::change, onfilm::words, onfilm::points, onfilm::theme, onfilm::verse, onfilm::wishes];
            project("Vidéo de vœux", a, &all)
        },
    },
    Template {
        name: "Question d'ouverture",
        about: "Une question pour les premières secondes, signée par l'université",
        group: ON_FILM,
        build: |a| one("Question d'ouverture", a, onfilm::opening),
    },
    Template {
        name: "D'une année à l'autre",
        about: "La caméra passe au travers de 2026, et 2027 est derrière",
        group: ON_FILM,
        build: |a| one("D'une année à l'autre", a, onfilm::change),
    },
    Template {
        name: "Mots clés",
        about: "Quatre expressions de part et d'autre de la personne, chacune à sa distance",
        group: ON_FILM,
        build: |a| one("Mots clés", a, onfilm::words),
    },
    Template {
        name: "Points clés",
        about: "Une courte liste numérotée, à côté de la personne",
        group: ON_FILM,
        build: |a| one("Points clés", a, onfilm::points),
    },
    Template {
        name: "Chiffres clés",
        about: "Deux nombres montent jusqu'à leur valeur, à côté de la personne",
        group: ON_FILM,
        build: |a| one("Chiffres clés", a, onfilm::numbers),
    },
    Template {
        name: "Thème de l'année",
        about: "Le thème de l'année académique, tenu par un filet bleu",
        group: ON_FILM,
        build: |a| one("Thème de l'année", a, onfilm::theme),
    },
    Template {
        name: "Verset",
        about: "Un verset, mot après mot, pendant que l'image s'assombrit",
        group: ON_FILM,
        build: |a| one("Verset", a, onfilm::verse),
    },
    Template {
        name: "Le saviez-vous ?",
        about: "Une information étonnante, à côté de la personne",
        group: ON_FILM,
        build: |a| one("Le saviez-vous ?", a, onfilm::fact),
    },
    Template {
        name: "Chapitre",
        about: "Le numéro et le titre d'une partie de ta vidéo",
        group: ON_FILM,
        build: |a| one("Chapitre", a, onfilm::part),
    },
    Template {
        name: "Abonne-toi",
        about: "Le nom de la chaîne et un bouton que la souris vient cliquer",
        group: ON_FILM,
        build: |a| one("Abonne-toi", a, onfilm::subscribe),
    },
    Template {
        name: "Carte de vœux",
        about: "Bonne et heureuse année, avec le logo et le nom de l'université",
        group: ON_FILM,
        build: |a| one("Carte de vœux", a, onfilm::wishes),
    },
    Template {
        name: "Logo en relief",
        about: "Gros plans sur les bords, puis le logo entier sur fond blanc",
        group: "Intros de logo",
        build: |a| project("Logo en relief", a, &[intros::close, intros::close, intros::whole]),
    },
    Template {
        name: "Logo dessiné",
        about: "Le trait se dessine sur un mur, puis les couleurs arrivent",
        group: "Intros de logo",
        build: |a| one("Logo dessiné", a, intros::drawn),
    },
    Template {
        name: "Logo cinéma",
        about: "Une lumière chaude et de la poussière, dans le noir",
        group: "Intros de logo",
        build: |a| one("Logo cinéma", a, intros::cinema),
    },
    Template {
        name: "Logo rapide",
        about: "Deux secondes, pour ouvrir une vidéo courte",
        group: "Intros de logo",
        build: |a| one("Logo rapide", a, intros::quick),
    },
    Template {
        name: "Notification",
        about: "Elle tombe, puis le message s'ouvre",
        group: "Hooks",
        build: |a| project("Notification", a, &[hooks::phone, hooks::message]),
    },
    Template {
        name: "Recherche",
        about: "La question s'écrit, la réponse claque",
        group: "Hooks",
        build: |a| project("Recherche", a, &[hooks::search, hooks::answer]),
    },
    Template {
        name: "Surligneur",
        about: "Les mots importants se colorent",
        group: "Hooks",
        build: |a| one("Surligneur", a, hooks::highlight),
    },
    Template {
        name: "Stop",
        about: "Un panneau, puis à qui tu parles",
        group: "Hooks",
        build: |a| project("Stop", a, &[hooks::stop, hooks::you]),
    },
    Template {
        name: "3 choses à savoir",
        about: "De gros chiffres qui s'enchaînent",
        group: "Hooks",
        build: |a| project("3 choses à savoir", a, &[hooks::three, hooks::point, hooks::point, hooks::point]),
    },
    Template {
        name: "Avant / Après",
        about: "Deux photos et un trait qui glisse",
        group: "Hooks",
        build: |a| one("Avant / Après", a, hooks::before),
    },
    Template {
        name: "Carnet de voyage",
        about: "Le titre s'allume lettre par lettre derrière le décor, puis tes photos s'enchaînent. Pour une sortie, un camp, une visite",
        group: "Histoires",
        build: journal,
    },
    Template {
        name: "Rétrospective",
        about: "On traverse tes photos, l'année passe",
        group: "Histoires",
        build: |a| one("Rétrospective", a, journey::retrospective),
    },
    Template {
        name: "Pellicule",
        about: "Tes photos défilent sur un film, de biais",
        group: "Histoires",
        build: |a| one("Pellicule", a, campus::reel),
    },
    Template {
        name: "Album photo",
        about: "Des photos qui tombent sur la table",
        group: "Histoires",
        build: |a| one("Album photo", a, stories::album),
    },
    Template {
        name: "Papier déchiré",
        about: "Un collage qui bouge image par image",
        group: "Histoires",
        build: |a| project("Papier déchiré", a, &[stories::collage, stories::scrap, stories::ending]),
    },
    Template {
        name: "Parcours",
        about: "Quatre dates sur une ligne",
        group: "Histoires",
        build: |a| one("Parcours", a, stories::journey),
    },
    Template {
        name: "Chapitres",
        about: "Comme un documentaire",
        group: "Histoires",
        build: |a| project("Chapitres", a, &[stories::chapter, stories::scene_one, stories::next]),
    },
    Template {
        name: "Un nouvel ami",
        about: "Trois scènes en dessin animé : il est seul, quelqu'un lui parle, ils sont ensemble",
        group: "Dessin animé",
        build: |a| project("Un nouvel ami", a, &[toons::alone, toons::hello, toons::friends]),
    },
    Template {
        name: "Question en classe",
        about: "Le professeur demande, une élève répond",
        group: "Dessin animé",
        build: |a| project("Question en classe", a, &[toons::asks, toons::answers]),
    },
    Template {
        name: "Invitation au culte",
        about: "Du village à l'église, avec le jour et l'heure",
        group: "Dessin animé",
        build: |a| project("Invitation au culte", a, &[toons::invites, toons::church]),
    },
    Template {
        name: "Affiches animées",
        about: "Six affiches s'enchaînent : photo détourée, rond de couleur, phrase dite mot par mot",
        group: "Affiches",
        build: reel::emerald,
    },
    Template {
        name: "Reel affiches",
        about: "Cinq affiches qui s'enchaînent",
        group: "Affiches",
        build: posters,
    },
    Template {
        name: "Disque rouge",
        about: "Photo détourée sur un disque",
        group: "Affiches",
        build: |a| one("Disque rouge", a, disc),
    },
    Template {
        name: "Nuit",
        about: "Fond noir et halo chaud",
        group: "Affiches",
        build: |a| one("Nuit", a, night),
    },
    Template {
        name: "Plein rouge",
        about: "Fond vermillon, disque noir",
        group: "Affiches",
        build: |a| one("Plein rouge", a, red),
    },
    Template {
        name: "Mur de photos",
        about: "Six vignettes qui tombent en place",
        group: "Affiches",
        build: |a| one("Mur de photos", a, wall),
    },
    Template {
        name: "Mot géant",
        about: "Un mot énorme et un appel à l'action",
        group: "Affiches",
        build: |a| one("Mot géant", a, giant),
    },
    Template {
        name: "Titres épurés",
        about: "Trois titres nets, révélés ligne par ligne",
        group: "Titres",
        build: clean,
    },
    Template {
        name: "Mots rythmés",
        about: "Un mot par temps, couleurs franches",
        group: "Titres",
        build: beats,
    },
    Template {
        name: "Écho",
        about: "Un mot répété en contour",
        group: "Titres",
        build: |a| one("Écho", a, echo),
    },
    Template {
        name: "Citation",
        about: "Une phrase et son auteur",
        group: "Titres",
        build: |a| one("Citation", a, quote),
    },
    Template {
        name: "Intro journal",
        about: "Photos froides semées de croix, une rubrique par plan, puis le titre rouge et blanc",
        group: "News",
        build: |a| project("Intro journal", a, &[news::shot, news::shot, news::shot, news::shot, news::masthead]),
    },
    Template {
        name: "Mosaïque info",
        about: "La caméra file d'une photo à l'autre, puis recule sur tout le mur et son titre",
        group: "News",
        build: |a| one("Mosaïque info", a, news::mosaic),
    },
    Template {
        name: "Journal papier",
        about: "Photos sur papier clair, lettres rouges géantes, puis le logo et le titre",
        group: "News",
        build: |a| project("Journal papier", a, &[news::strip, news::initials, news::seal]),
    },
    Template {
        name: "Journal du matin",
        about: "Globe, lever de soleil et titre en relief",
        group: "News",
        build: |a| one("Journal du matin", a, morning),
    },
    Template {
        name: "Breaking news",
        about: "Impact rouge, globe et bandeau défilant",
        group: "News",
        build: breaking,
    },
    Template {
        name: "Bandeau info",
        about: "Bas d'écran transparent à poser sur une vidéo",
        group: "News",
        build: |a| one("Bandeau info", a, lower_third),
    },
];

const CREAM: Color = Color::hex(0xF1E3C6);
const INK: Color = Color::hex(0x17130F);
const RED: Color = Color::hex(0xFF3A0A);
const LIGHT: Color = Color::hex(0xFBF4E4);

// ---------------------------------------------------------------- objets fournis

pub const OBJECTS: [&str; 6] = ["Micro", "Mégaphone", "Trophée", "Ampoule", "Fusée", "Casque"];

/// Objet détouré fourni avec le logiciel, décodé une seule fois.
pub fn object(i: usize) -> Arc<Asset> {
    static CACHE: OnceLock<Vec<OnceLock<Arc<Asset>>>> = OnceLock::new();
    let files: [&[u8]; 6] = [
        include_bytes!("../assets/objects/micro.png"),
        include_bytes!("../assets/objects/megaphone.png"),
        include_bytes!("../assets/objects/trophee.png"),
        include_bytes!("../assets/objects/ampoule.png"),
        include_bytes!("../assets/objects/fusee.png"),
        include_bytes!("../assets/objects/casque.png"),
    ];
    let i = i % files.len();
    let slots = CACHE.get_or_init(|| (0..files.len()).map(|_| OnceLock::new()).collect());
    slots[i]
        .get_or_init(|| {
            Arc::new(Asset::decode(OBJECTS[i], files[i].to_vec()).expect("objet fourni valide"))
        })
        .clone()
}

/// Le logo de l'université, tel qu'elle l'a fourni.
pub fn logo() -> Arc<Asset> {
    static LOGO: OnceLock<Arc<Asset>> = OnceLock::new();
    LOGO.get_or_init(|| {
        let file = include_bytes!("../assets/zurcher.webp");
        Arc::new(Asset::decode("Logo Zurcher", file.to_vec()).expect("logo valide"))
    })
    .clone()
}

/// Photos d'exemple, à remplacer par les siennes.
#[derive(Clone, Copy)]
enum Picture {
    Baobabs,
    Fields,
    /// Le campus vu du ciel, au coucher du soleil.
    Campus,
    /// Le mur d'entrée, au nom de l'université.
    Gate,
    Road,
    Church,
    Library,
    Class,
    Sport,
    Graduate,
    /// Plus aucun modèle ne s'en sert, mais des projets déjà enregistrés la montrent.
    #[allow(dead_code)]
    Portrait,
    /// Quatre visages cadrés à la même hauteur.
    FaceA,
    FaceB,
    FaceC,
    FaceD,
    // Sujets détourés.
    Baobab,
    Player,
    /// Deux joueurs, ensemble sur la même photo.
    Team,
    Laureate,
    Student,
    Graduated,
    /// Trois joueurs de `Sport`, et le terrain rebouché derrière eux.
    Players,
    Court,
}

/// Dans l'ordre de `Picture`.
const PICTURES: [(&str, &[u8]); 23] = [
    ("Baobabs", include_bytes!("../assets/pictures/baobabs.jpg")),
    ("Rizières", include_bytes!("../assets/pictures/rizieres.jpg")),
    ("Campus", include_bytes!("../assets/pictures/campus.jpg")),
    ("Entrée du campus", include_bytes!("../assets/pictures/entree.jpg")),
    ("Chemin", include_bytes!("../assets/pictures/chemin.jpg")),
    ("Église", include_bytes!("../assets/pictures/eglise.jpg")),
    ("Bibliothèque", include_bytes!("../assets/pictures/livres.jpg")),
    ("Étudiants", include_bytes!("../assets/pictures/etudiants.jpg")),
    ("Match", include_bytes!("../assets/pictures/sport.jpg")),
    ("Diplômé", include_bytes!("../assets/pictures/diplome.jpg")),
    ("Portrait", include_bytes!("../assets/pictures/portrait.webp")),
    ("Visage 1", include_bytes!("../assets/pictures/visage1.jpg")),
    ("Visage 2", include_bytes!("../assets/pictures/visage2.jpg")),
    ("Visage 3", include_bytes!("../assets/pictures/visage3.jpg")),
    ("Visage 4", include_bytes!("../assets/pictures/visage4.jpg")),
    ("Baobab", include_bytes!("../assets/pictures/baobab.webp")),
    ("Joueur", include_bytes!("../assets/pictures/joueur.webp")),
    ("Équipe", include_bytes!("../assets/pictures/equipe.webp")),
    ("Diplômée", include_bytes!("../assets/pictures/diplomee.webp")),
    ("Étudiant", include_bytes!("../assets/pictures/etudiant.webp")),
    ("Étudiante", include_bytes!("../assets/pictures/etudiante.webp")),
    ("Joueurs", include_bytes!("../assets/pictures/joueurs.webp")),
    ("Terrain", include_bytes!("../assets/pictures/terrain.jpg")),
];

fn picture(p: Picture) -> Arc<Asset> {
    static CACHE: [OnceLock<Arc<Asset>>; 23] = [const { OnceLock::new() }; 23];
    let (name, file) = PICTURES[p as usize];
    CACHE[p as usize].get_or_init(|| Arc::new(Asset::decode(name, file.to_vec()).expect("photo fournie valide"))).clone()
}

/// Vrai pour une photo venue d'un modèle, que l'utilisateur est censé remplacer.
pub fn is_example(a: &Asset) -> bool {
    PICTURES.iter().any(|(name, file)| a.name == *name && a.bytes == *file)
}

/// Photos d'exemple d'un nouvel écran.
pub(crate) fn examples() -> Vec<Arc<Asset>> {
    use Picture::*;
    [Library, Gate, Graduate, Campus, Fields, Class, Church, Sport, Road, Baobabs].map(picture).into()
}

/// Une photo d'exemple, pour montrer un effet.
pub fn sample() -> Arc<Asset> {
    picture(Picture::Fields)
}

/// Un paysage et une personne détourée : les deux plans des vignettes de transition.
pub fn pair() -> [Arc<Asset>; 2] {
    [picture(Picture::Campus), picture(Picture::Student)]
}

/// Traitement « photo imprimée » : deux tons et trame.
pub fn print_look() -> PhotoLook {
    PhotoLook {
        tone: PhotoTone::Duo,
        dark: INK,
        light: CREAM,
        contrast: 0.3,
        halftone: 0.35,
        dot: 6.0,
        fine: 0.0,
    }
}

// ---------------------------------------------------------------- outils

/// Repères de mise en page d'une affiche, selon le format.
struct Frame {
    align: Align,
    /// Première ligne de texte.
    tx: f32,
    ty: f32,
    /// Largeur disponible et échelle du texte.
    tw: f32,
    ts: f32,
    /// Centre et rayon du sujet.
    hx: f32,
    hy: f32,
    hr: f32,
    tag: Vec2,
    foot: Vec2,
    dot: Vec2,
    cross: Vec2,
}

fn frame(a: Aspect) -> Frame {
    match a {
        Aspect::Tall => Frame {
            align: Align::Center,
            tx: 540.0,
            ty: 500.0,
            tw: 940.0,
            ts: 1.0,
            hx: 540.0,
            hy: 1270.0,
            hr: 430.0,
            tag: vec2(90.0, 300.0),
            foot: vec2(90.0, 1800.0),
            dot: vec2(120.0, 850.0),
            cross: vec2(960.0, 850.0),
        },
        Aspect::Wide => Frame {
            align: Align::Left,
            tx: 130.0,
            ty: 470.0,
            tw: 800.0,
            ts: 1.05,
            hx: 1400.0,
            hy: 560.0,
            hr: 410.0,
            tag: vec2(135.0, 180.0),
            foot: vec2(135.0, 950.0),
            dot: vec2(930.0, 890.0),
            cross: vec2(910.0, 200.0),
        },
        Aspect::Square => Frame {
            align: Align::Center,
            tx: 540.0,
            ty: 200.0,
            tw: 940.0,
            ts: 0.82,
            hx: 540.0,
            hy: 740.0,
            hr: 300.0,
            tag: vec2(70.0, 80.0),
            foot: vec2(70.0, 1010.0),
            dot: vec2(130.0, 470.0),
            cross: vec2(950.0, 470.0),
        },
    }
}

struct Build<'a> {
    p: &'a mut Project,
    s: Scene,
    a: Aspect,
    w: f32,
    h: f32,
    /// Premier calque qui n'a pas encore reçu sa profondeur.
    flat: usize,
}

fn one(name: &str, a: Aspect, f: fn(&mut Build, u32)) -> Project {
    project(name, a, &[f])
}

fn project(name: &str, a: Aspect, scenes: &[fn(&mut Build, u32)]) -> Project {
    let (w, h) = a.size();
    let mut p = Project::empty(name, w, h);
    p.grain = 0.3;
    for (i, f) in scenes.iter().enumerate() {
        scene(&mut p, a, i as u32, *f);
    }
    p.place_cues();
    p
}

fn scene(p: &mut Project, a: Aspect, i: u32, f: impl Fn(&mut Build, u32)) {
    let id = p.new_id();
    let (w, h) = (p.width as f32, p.height as f32);
    let s = Scene::new(id, "Scène", 2.4, Fill::solid(CREAM));
    let mut b = Build { p, s, a, w, h, flat: 0 };
    f(&mut b, i);
    // Le temps de lecture ne change pas : un calque ne prend plus de temps que si un autre arrive encore après lui.
    let last = b.s.layers.iter().flat_map(|l| std::iter::once(l).chain(l.block().into_iter().flat_map(|b| &b.layers))).map(|l| l.start + l.enter.map_or(0.0, |m| (m.delay + m.dur) as f64)).fold(0.0, f64::max);
    b.s.layers.iter_mut().for_each(|l| flow(l, last));
    // Sauf indication contraire, un calque reste jusqu'à la fin de sa scène.
    let end = b.s.duration;
    for l in &mut b.s.layers {
        if l.end <= 0.0 {
            l.end = end;
        }
    }
    let s = b.s;
    p.scenes.push(s);
}

/// Les modèles bougent tous en douceur : départ doux, long freinage, et un peu plus de temps pour arriver quand
/// la scène n'est pas encore en place à l'instant `last`.
fn flow(l: &mut Layer, last: f64) {
    if let Some(m) = &mut l.enter {
        m.glide = true;
        if m.preset != Preset::Flash && m.preset != Preset::Typewriter {
            let room = (last - l.start) as f32 - m.delay;
            m.dur = (m.dur * 1.35).min(room.max(m.dur));
        }
    }
    if let Some(m) = &mut l.exit {
        m.glide = true;
    }
}

impl Build<'_> {
    fn scene(&mut self, name: &str, dur: f64, back: Fill, tr: TransitionKind, dir: Dir) {
        self.s.name = name.into();
        self.s.duration = dur;
        self.s.background = back;
        self.s.transition = Transition { kind: tr, dir, dur: 0.33, color: None, late: false };
    }

    fn add(&mut self, name: &str, kind: Kind, x: f32, y: f32) -> &mut Layer {
        let id = self.p.new_id();
        let mut l = Layer::new(id, name, kind, 0.0, 0.0);
        l.pos = vec2(x, y).into();
        self.s.layers.push(l);
        self.s.layers.last_mut().unwrap()
    }

    /// Profondeur, sous la caméra, des calques posés depuis le dernier appel.
    fn plane(&mut self, away: f32) {
        self.s.layers[self.flat..].iter_mut().for_each(|l| l.away = away);
        self.flat = self.s.layers.len();
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, font: &str, weight: u16, size: f32, c: Color, x: f32, y: f32) -> &mut Layer {
        let mut t = TextProps::new(s, font, weight, size);
        t.fit = self.w * 0.9;
        let name = s.replace('\n', " ");
        let l = self.add(&name, Kind::Text(t), x, y);
        l.fill = Fill::solid(c);
        l
    }

    fn shape(&mut self, name: &str, k: ShapeKind, w: f32, h: f32, c: Color, x: f32, y: f32) -> &mut Layer {
        let l = self.add(name, Kind::Shape(ShapeProps::new(k, w, h)), x, y);
        l.fill = Fill::solid(c);
        l
    }

    fn decor(&mut self, style: DecorStyle, count: u32, fill: Fill) -> &mut Layer {
        let d = DecorProps {
            style,
            size: vec2(self.w, self.h),
            count,
            scale: 1.0,
            speed: 1.0,
            angle: 0.0,
            seed: 7,
        };
        let (x, y) = (self.w / 2.0, self.h / 2.0);
        let l = self.add(style.label(), Kind::Decor(d), x, y);
        l.fill = fill;
        l
    }

    /// Valeur selon le format : vertical, horizontal, carré.
    fn by<T>(&self, tall: T, wide: T, square: T) -> T {
        match self.a {
            Aspect::Tall => tall,
            Aspect::Wide => wide,
            Aspect::Square => square,
        }
    }

    fn image(&mut self, name: &str, asset: Arc<Asset>, w: f32, h: f32, mount: Option<Mount>, x: f32, y: f32) -> &mut Layer {
        let asset = self.p.keep_asset(asset);
        let size = vec2(w, h);
        let look = PhotoLook::default();
        let props = ImageProps { look, mount, ..ImageProps::new(asset, size) };
        self.add(name, Kind::Image(props), x, y)
    }

    /// Photo d'exemple dans un cadre : on la remplace sans toucher à la mise en page.
    fn print(&mut self, p: Picture, m: Mount, w: f32, h: f32, x: f32, y: f32) -> &mut Layer {
        self.image("Photo", picture(p), w, h, Some(m), x, y)
    }

    /// Photo sur toute l'image, qui avance ou recule doucement.
    fn backdrop(&mut self, p: Picture, from: f32, to: f32) -> &mut Layer {
        let (w, h, end) = (self.w, self.h, self.s.duration);
        let l = self.print(p, Mount::new(MountStyle::Full), w, h, w / 2.0, h / 2.0);
        l.name = "Photo de fond".into();
        l.scale.keys = vec![key(0.0, vec2(from, from), Ease::Linear), key(end, vec2(to, to), Ease::Linear)];
        l
    }

    /// Voile de couleur sur toute l'image.
    fn veil(&mut self, fill: Fill) -> &mut Layer {
        let (w, h) = (self.w, self.h);
        let l = self.shape("Voile", ShapeKind::Rect, w * 1.02, h * 1.02, Color::BLACK, w / 2.0, h / 2.0);
        l.fill = fill;
        l
    }

    /// Le logo de l'université, toujours entier et à ses proportions.
    fn logo(&mut self, size: f32, x: f32, y: f32) -> &mut Layer {
        self.image("Logo Zurcher", logo(), size, size, None, x, y)
    }

    /// Sujet détouré, à sa hauteur `h`.
    fn cutout(&mut self, p: Picture, h: f32, x: f32, y: f32) -> &mut Layer {
        let a = picture(p);
        let w = h * a.image.width() as f32 / a.image.height() as f32;
        self.image("Photo", a, w, h, None, x, y)
    }

    fn sound(&mut self, s: Sfx, volume: f32, on: Hook, nudge: f64) {
        let (a, hit) = cue::ready(s);
        let id = self.p.keep_audio(a.clone());
        let mut sound = Sound::cue(self.p.new_id(), id, &a, hit, 0.0);
        sound.volume = volume.into();
        if let Some(c) = &mut sound.cue {
            (c.on, c.nudge) = (Some(on), nudge);
        }
        self.p.sounds.push(sound);
    }

    /// Bruitage à l'arrivée du dernier calque posé, `late` secondes plus tard.
    fn hit(&mut self, s: Sfx, volume: f32, late: f64) {
        let id = self.s.layers.last().unwrap().id;
        self.sound(s, volume, Hook::Enter(id), late);
    }

    /// Une liste qui se met en page toute seule, avec un bruitage à l'arrivée de chaque ligne.
    fn list(&mut self, name: &str, list: List, sfx: (Sfx, f32), away: f32) {
        let (id, end) = (self.p.new_id(), self.s.duration);
        let l = Layer::of_list(id, name, list, away, (0.0, end), (self.w, self.h), &mut || self.p.new_id());
        let first: Vec<u64> = l.list().unwrap().items.iter().map(|i| i.ids[0]).collect();
        first.into_iter().for_each(|id| self.sound(sfx.0, sfx.1, Hook::Enter(id), 0.0));
        self.s.layers.push(l);
        self.flat = self.s.layers.len();
    }

    /// Commence une suite d'écrans.
    fn series(&mut self, name: &str, share: Share, total: Option<u64>) {
        self.p.series.push(Series { name: name.into(), screens: Vec::new(), total, share, bars: None, forms: Vec::new() });
    }

    /// La scène est un écran de la dernière suite. `texts` : ses textes et leur taille voulue, déjà en place.
    fn screen(&mut self, texts: &[(u64, f32)], s: Screen) {
        let of = |id: u64| self.s.layer(id).and_then(|l| Some((l, l.text()?))).unwrap();
        let slots: Vec<Slot> = texts.iter().map(|(id, size)| Slot { id: *id, text: of(*id).1.text.clone(), size: *size, at: Some([of(*id).0.pos.v.x, of(*id).0.pos.v.y]) }).collect();
        let box_of = |id: u64| {
            let (l, t) = of(id);
            let half = t.text.split('\n').count() as f32 * t.line_height * t.size / 2.0;
            (l.pos.v.y - half, l.pos.v.y + half)
        };
        let (first, last) = (box_of(texts[0].0), box_of(texts[texts.len() - 1].0));
        let gap = if s.beside { texts[0].1 * 0.2 } else { last.0 - first.1 };
        let anchor = if s.beside { of(texts[0].0).0.pos.v.y } else if s.middle { (first.0 + last.1) / 2.0 } else { first.0 };
        let ids = self.s.layers.iter().map(|l| l.id).collect();
        self.p.series.last_mut().unwrap().screens.push(Screen { ids, slots, gap, anchor, ..s });
    }

    /// Bruitage au milieu de la transition qui suit la scène.
    fn cut(&mut self, s: Sfx, volume: f32) {
        self.sound(s, volume, Hook::Scene(self.s.id), 0.0);
    }

    /// Objet détouré, à remplacer par une photo. `size` est sa plus grande dimension.
    fn photo(&mut self, i: usize, size: f32, x: f32, y: f32) -> &mut Layer {
        let asset = object(i);
        let (w, h) = (asset.image.width() as f32, asset.image.height() as f32);
        let k = size / w.max(h);
        let id = self.p.new_id();
        self.p.assets.insert(id, asset);
        let props = ImageProps { look: print_look(), ..ImageProps::new(id, vec2(w * k, h * k)) };
        self.add("Photo", Kind::Image(props), x, y)
    }

    /// Les deux lignes d'une affiche : une fine, une grasse, révélées mot par mot.
    fn headline(&mut self, thin: &str, bold: &str, c: Color, at: f32) {
        let f = frame(self.a);
        let (s1, s2) = (92.0 * f.ts, 126.0 * f.ts);
        let words = |s: &str| s.split_whitespace().count().max(1) as f32;
        let d1 = 0.35 + 0.12 * words(thin);
        let mut y = f.ty;
        if !thin.is_empty() {
            let l = self.text(thin, "Inter Tight", 300, s1, c, f.tx, y);
            l.enter = Some(Motion::new(Preset::Blur, d1).by(Unit::Word, 0.65).delay(at));
            tune(l, f.align, -45.0, f.tw);
            y += s2 * 0.98;
        }
        let l = self.text(bold, "Inter Tight", 600, s2, c, f.tx, y);
        let d2 = 0.4 + 0.14 * words(bold);
        let start = if thin.is_empty() { at } else { at + d1 * 0.7 };
        l.enter = Some(Motion::new(Preset::Blur, d2).by(Unit::Word, 0.6).delay(start));
        tune(l, f.align, -50.0, f.tw);
    }

    /// Petits signes graphiques autour du sujet.
    fn marks(&mut self, i: u32, c: Color, accent: Color) {
        let f = frame(self.a);
        let (x, y) = (f.tag.x, f.tag.y);
        let quick = |d: f32| Some(Motion::new(Preset::Pop, 0.35).delay(d));
        self.shape("Pastille", ShapeKind::Ellipse, 26.0, 26.0, c, x + 13.0, y).enter = quick(0.1);
        self.shape("Carré", ShapeKind::Rect, 26.0, 26.0, c, x + 47.0, y).enter = quick(0.16);
        let l = self.shape("Étiquette", ShapeKind::Rect, 128.0, 42.0, c, x + 140.0, y);
        l.fill = Fill::none();
        l.stroke = Some(Stroke { color: c, width: 2.5 });
        l.enter = Some(Motion::new(Preset::Draw, 0.5).delay(0.2));
        let l = self.text(&format!("N° {:02}", i + 1), "Space Mono", 700, 24.0, c, x + 140.0, y);
        l.enter = Some(Motion::new(Preset::Fade, 0.3).delay(0.4));
        let l = self.shape("Point", ShapeKind::Ellipse, 52.0, 52.0, accent, f.dot.x, f.dot.y);
        l.enter = quick(0.35);
        let l = self.shape("Croix", ShapeKind::Cross, 74.0, 74.0, accent, f.cross.x, f.cross.y);
        l.fill = Fill::none();
        l.stroke = Some(Stroke { color: accent, width: 3.0 });
        if let Kind::Shape(s) = &mut l.kind {
            s.inner = 0.3;
        }
        l.enter = Some(Motion::new(Preset::Spin, 0.6).delay(0.4));
        l.repeat = Some(LoopMotion { speed: 0.06, ..LoopMotion::new(LoopPreset::Spin) });
        let l = self.text("Ton nom ici\n@toncompte", "Space Mono", 400, 23.0, c, f.foot.x, f.foot.y);
        tune(l, Align::Left, 0.0, 500.0);
        l.enter = Some(Motion::new(Preset::Fade, 0.5).delay(0.5));
    }
}

/// Alignement, espacement et largeur maximale d'un texte.
fn tune(l: &mut Layer, align: Align, tracking: f32, fit: f32) {
    if let Kind::Text(t) = &mut l.kind {
        (t.align, t.tracking, t.fit) = (align, tracking, fit);
    }
}

fn key<T>(t: f64, v: T, ease: Ease) -> Key<T> {
    Key { t, v, ease }
}

fn enter(p: Preset, dur: f32, delay: f32) -> Option<Motion> {
    Some(Motion::new(p, dur).delay(delay))
}

fn soft(alpha: u8, y: f32, blur: f32) -> Option<Shadow> {
    Some(Shadow { color: Color::BLACK.alpha(alpha), offset: vec2(0.0, y), blur })
}

fn round(l: &mut Layer, r: f32) {
    match &mut l.kind {
        Kind::Shape(s) => s.radius = r,
        Kind::Image(i) => i.radius = r,
        _ => {}
    }
}

fn rise(d: f32) -> Option<Motion> {
    Some(Motion::new(Preset::Slide, 0.75).amount(3.0).delay(d))
}

// ---------------------------------------------------------------- affiches

fn posters(a: Aspect) -> Project {
    project("Reel affiches", a, &[disc, night, red, wall, giant])
}

fn disc(b: &mut Build, i: u32) {
    b.scene("Disque rouge", 2.4, Fill::solid(CREAM), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.035;
    let f = frame(b.a);
    let l = b.shape("Trait", ShapeKind::Line, 2.0, 460.0, INK.alpha(90), f.hx - f.hr - 40.0, f.hy - 60.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Down).delay(0.2));
    let l = b.shape("Disque", ShapeKind::Ellipse, f.hr * 2.0, f.hr * 2.0, RED, f.hx, f.hy);
    l.enter = Some(Motion::new(Preset::Pop, 0.55));
    let l = b.photo(0, f.hr * 2.35, f.hx, f.hy + f.hr * 0.05);
    l.enter = rise(0.12);
    l.motion_blur = true;
    l.shadow = Some(Shadow { color: INK.alpha(110), offset: vec2(14.0, 22.0), blur: 30.0 });
    b.marks(i, INK, RED);
    b.headline("Voici comment", "raconter ton idée", INK, 0.25);
}

fn night(b: &mut Build, i: u32) {
    let glow = Fill::radial(Color::hex(0x5B4A30), Color::hex(0x0E0C0A));
    b.scene("Nuit", 2.4, glow, TransitionKind::Whip, Dir::Left);
    b.s.drift = 0.04;
    let f = frame(b.a);
    let arc = |b: &mut Build, r: f32, x: f32, y: f32, d: f32| {
        let l = b.shape("Arc", ShapeKind::Ring, r * 2.0, r * 2.0, LIGHT.alpha(120), x, y);
        if let Kind::Shape(s) = &mut l.kind {
            s.inner = 1.0 - 2.5 / r;
            s.sweep.keys = vec![
                crate::Key { t: d as f64, v: 0.0, ease: Ease::Out },
                crate::Key { t: d as f64 + 0.9, v: 0.42, ease: Ease::Smooth },
            ];
        }
        l.rot = 150.0.into();
    };
    arc(b, f.hr * 0.75, b.w * 0.98, b.h * 0.05, 0.1);
    arc(b, f.hr * 0.45, f.hx - f.hr, f.hy + f.hr * 0.6, 0.3);
    let l = b.photo(3, f.hr * 2.2, f.hx, f.hy + f.hr * 0.1);
    l.enter = rise(0.1);
    l.motion_blur = true;
    l.glow = Some(Glow { color: Color::hex(0xC9A46A), radius: 90.0, strength: 0.55 });
    l.repeat = Some(LoopMotion::new(LoopPreset::Swing));
    b.marks(i, LIGHT, RED);
    b.headline("et chaque mot tombe", "au bon moment.", LIGHT, 0.25);
}

fn red(b: &mut Build, i: u32) {
    b.scene("Plein rouge", 2.2, Fill::solid(RED), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.035;
    let f = frame(b.a);
    let l = b.shape("Disque", ShapeKind::Ellipse, f.hr * 2.0, f.hr * 2.0, INK, f.hx, f.hy);
    l.enter = Some(Motion::new(Preset::Pop, 0.55));
    let l = b.photo(4, f.hr * 2.45, f.hx, f.hy);
    l.enter = Some(Motion::new(Preset::Slide, 0.7).amount(4.0).delay(0.08));
    l.motion_blur = true;
    l.cutout = Some(Stroke { color: LIGHT, width: 9.0 });
    b.marks(i, LIGHT, INK);
    b.headline("", "Prêt à décoller.", LIGHT, 0.2);
}

fn wall(b: &mut Build, i: u32) {
    b.scene("Mur de photos", 2.6, Fill::solid(CREAM), TransitionKind::Whip, Dir::Left);
    b.s.drift = 0.03;
    // Grille : deux rangées de trois, à droite en 16:9, en bas sinon.
    let (x0, y0, tw, th, gap) = match b.a {
        Aspect::Tall => (90.0, 880.0, 285.0, 370.0, 22.0),
        Aspect::Wide => (980.0, 130.0, 262.0, 400.0, 22.0),
        Aspect::Square => (90.0, 440.0, 285.0, 260.0, 22.0),
    };
    for k in 0..6usize {
        let (c, r) = ((k % 3) as f32, (k / 3) as f32);
        let (x, y) = (x0 + tw / 2.0 + c * (tw + gap), y0 + th / 2.0 + r * (th + gap));
        let back = [INK, CREAM.shade(0.86), RED, RED, INK, CREAM.shade(0.86)][k];
        let d = 0.15 + 0.09 * k as f32;
        let tilt = [-2.5, 1.5, 3.0, 2.0, -1.5, -3.0][k];
        let l = b.shape("Vignette", ShapeKind::Rect, tw, th, back, x, y);
        l.rot = tilt.into();
        l.enter = Some(Motion::new(Preset::ZoomOut, 0.45).delay(d).amount(0.6));
        let l = b.photo(k, tw.min(th) * 1.12, x, y + th * 0.02);
        l.rot = (tilt * 2.0).into();
        l.cutout = Some(Stroke { color: LIGHT, width: 6.0 });
        l.enter = Some(Motion::new(Preset::Pop, 0.5).delay(d + 0.12));
    }
    b.marks(i, INK, RED);
    // Le point et la croix tomberaient sur les vignettes.
    b.s.layers.retain(|l| l.name != "Point" && l.name != "Croix");
    b.headline("Six images,", "une histoire", INK, 0.2);
}

fn giant(b: &mut Build, i: u32) {
    b.scene("Mot géant", 3.0, Fill::solid(CREAM), TransitionKind::Whip, Dir::Up);
    b.s.drift = 0.03;
    let (w, h) = (b.w, b.h);
    let (px, py, pw, ph) = match b.a {
        Aspect::Tall => (520.0, 820.0, 600.0, 760.0),
        Aspect::Wide => (700.0, 420.0, 620.0, 560.0),
        Aspect::Square => (440.0, 420.0, 500.0, 520.0),
    };
    let l = b.shape("Grand arc", ShapeKind::Ellipse, w * 0.9, w * 0.9, INK, w * 0.85, h * 0.15);
    l.fill = Fill::none();
    l.stroke = Some(Stroke { color: INK.alpha(70), width: 2.0 });
    l.enter = Some(Motion::new(Preset::Draw, 1.2));
    let l = b.shape("Cadre fin", ShapeKind::Rect, pw + 70.0, ph + 70.0, INK, px + 18.0, py - 10.0);
    l.fill = Fill::none();
    l.stroke = Some(Stroke { color: INK.alpha(120), width: 2.0 });
    l.enter = Some(Motion::new(Preset::Draw, 0.9).delay(0.1));
    let size = if b.a == Aspect::Wide { 560.0 } else { 520.0 };
    let l = b.text("GO", "Inter Tight", 900, size, INK, w * 0.5, h - size * 0.24);
    tune(l, Align::Center, -60.0, w * 1.05);
    l.enter = Some(Motion::new(Preset::Reveal, 0.7).by(Unit::Letter, 0.5).delay(0.1));
    let l = b.shape("Panneau", ShapeKind::Rect, pw, ph, RED, px, py);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.05));
    let hero = match b.a {
        Aspect::Tall => (800.0, 1190.0, 620.0),
        Aspect::Wide => (1400.0, 520.0, 760.0),
        Aspect::Square => (800.0, 600.0, 520.0),
    };
    let l = b.photo(1, hero.2, hero.0, hero.1);
    l.enter = Some(Motion::new(Preset::Slide, 0.7).dir(Dir::Left).amount(3.0).delay(0.2));
    l.motion_blur = true;
    l.shadow = Some(Shadow { color: INK.alpha(120), offset: vec2(12.0, 20.0), blur: 26.0 });
    let (tx, ty) = (px - pw / 2.0 + 60.0, py - ph * 0.22);
    let l = b.text("Commente", "Inter Tight", 300, 92.0, LIGHT, tx, ty);
    tune(l, Align::Left, -45.0, pw - 110.0);
    l.enter = Some(Motion::new(Preset::Blur, 0.45).delay(0.45));
    let l = b.text("« GO »", "Inter Tight", 700, 132.0, LIGHT, tx, ty + 122.0);
    tune(l, Align::Left, -50.0, pw - 110.0);
    l.enter = Some(Motion::new(Preset::Blur, 0.45).delay(0.7));
    b.marks(i, INK, RED);
    b.s.layers.retain(|l| !["Point", "Croix"].contains(&l.name.as_str()) && !l.name.starts_with("Ton nom"));
}

// ---------------------------------------------------------------- titres

fn clean(a: Aspect) -> Project {
    const BLUE: Color = Color::hex(0x2B4BFF);
    const WHITE: Color = Color::hex(0xF7F6F2);
    let mut p = Project::empty("Titres épurés", a.size().0, a.size().1);
    let sets = [
        ("Le design,", "c'est clair.", WHITE, INK, BLUE, Dir::Up),
        ("Moins d'effets,", "plus d'impact.", INK, WHITE, BLUE, Dir::Left),
        ("À toi", "de jouer.", BLUE, WHITE, INK, Dir::Up),
    ];
    for (i, set) in sets.into_iter().enumerate() {
        scene(&mut p, a, i as u32, |b, i| {
            let (one, two, back, ink, accent, dir) = set;
            b.scene(&format!("Titre {}", i + 1), 2.6, Fill::solid(back), TransitionKind::Panel, dir);
            b.s.transition.dur = 0.5;
            let (m, tw) = (b.w * 0.08, b.w * 0.84);
            let size = if b.a == Aspect::Wide { 190.0 } else { 150.0 };
            let y = b.h * 0.5;
            let l = b.shape("Trait", ShapeKind::Line, 120.0, 10.0, accent, m + 60.0, y - size * 1.45);
            l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right));
            let l = b.text(one, "Inter Tight", 300, size, ink, m, y - size * 0.5);
            tune(l, Align::Left, -45.0, tw);
            l.enter = Some(Motion::new(Preset::Reveal, 0.8).by(Unit::Word, 0.4).delay(0.12));
            let l = b.text(two, "Inter Tight", 700, size, ink, m, y + size * 0.52);
            tune(l, Align::Left, -50.0, tw);
            l.enter = Some(Motion::new(Preset::Reveal, 0.8).by(Unit::Word, 0.4).delay(0.32));
            let l = b.text(&format!("0{} / 03", i + 1), "Space Mono", 400, 30.0, ink.alpha(170), m, b.h * 0.9);
            tune(l, Align::Left, 0.0, 400.0);
            l.enter = Some(Motion::new(Preset::Fade, 0.5).delay(0.5));
            let l = b.shape("Progression", ShapeKind::Rect, b.w, 8.0, accent, b.w / 2.0, b.h - 4.0);
            l.enter = Some(Motion::new(Preset::Wipe, 2.4).dir(Dir::Right));
        });
    }
    p
}

fn beats(a: Aspect) -> Project {
    const LIME: Color = Color::hex(0xD8F20A);
    const VIOLET: Color = Color::hex(0x5B3DF5);
    const WHITE: Color = Color::hex(0xFFFFFF);
    const DARK: Color = Color::hex(0x111111);
    let mut p = Project::empty("Mots rythmés", a.size().0, a.size().1);
    let words = [
        ("UN", LIME, DARK, Preset::ZoomOut, 0.5),
        ("MOT", DARK, LIME, Preset::Reveal, 0.5),
        ("PAR", VIOLET, WHITE, Preset::Flip, 0.5),
        ("TEMPS", WHITE, DARK, Preset::Slide, 0.6),
        ("ET ÇA", DARK, WHITE, Preset::Bounce, 0.6),
        ("BOUGE", LIME, DARK, Preset::Pop, 0.9),
    ];
    for (i, set) in words.into_iter().enumerate() {
        scene(&mut p, a, i as u32, |b, _| {
            let (word, back, ink, preset, dur) = set;
            b.scene(word, dur, Fill::solid(back), TransitionKind::Cut, Dir::Up);
            b.s.drift = 0.08;
            let (x, y, w) = (b.w / 2.0, b.h / 2.0, b.w);
            let l = b.text(word, "Anton", 400, if w > 1500.0 { 700.0 } else { 520.0 }, ink, x, y);
            tune(l, Align::Center, -10.0, w * 0.86);
            let unit = if matches!(preset, Preset::ZoomOut) { Unit::Whole } else { Unit::Letter };
            l.enter = Some(Motion::new(preset, 0.4).by(unit, 0.5));
            l.motion_blur = true;
        });
    }
    scene(&mut p, a, 6, |b, _| {
        b.scene("Signature", 2.0, Fill::solid(VIOLET), TransitionKind::Cut, Dir::Up);
        let (x, y, w) = (b.w / 2.0, b.h / 2.0, b.w);
        let l = b.text("Ton message ici", "Inter Tight", 700, 130.0, WHITE, x, y);
        tune(l, Align::Center, -45.0, w * 0.84);
        l.enter = Some(Motion::new(Preset::Blur, 0.7).by(Unit::Word, 0.6));
        let l = b.shape("Souligné", ShapeKind::Rect, w * 0.3, 12.0, LIME, x, y + 110.0);
        l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.5));
    });
    p
}

fn echo(b: &mut Build, _: u32) {
    const ORANGE: Color = Color::hex(0xFF7A1A);
    b.scene("Écho", 4.0, Fill::solid(Color::hex(0x101014)), TransitionKind::Zoom, Dir::Up);
    let size = if b.a == Aspect::Wide { 250.0 } else { 230.0 };
    // Autant de rangées dans tous les formats : en large, les dernières sont hors de l'image.
    let rows = 11i32;
    let mid = rows / 2;
    let (cx, cy, w) = (b.w / 2.0, b.h / 2.0, b.w);
    for r in 0..rows {
        let main = r == mid;
        let y = cy + (r - mid) as f32 * size * 0.92;
        let side = if r % 2 == 0 { 1.0 } else { -1.0 };
        let word = if main { "MOTION" } else { "MOTION MOTION MOTION" };
        let l = b.text(word, "Anton", 400, size, ORANGE, cx, y);
        tune(l, Align::Center, 10.0, if main { w * 0.92 } else { 0.0 });
        if !main {
            l.fill = Fill::none();
            l.stroke = Some(Stroke { color: ORANGE.alpha(150), width: 3.0 });
            l.name = "Écho".into();
        }
        // Les rangées glissent doucement en sens opposés.
        let d = if main { 0.0 } else { 70.0 * side };
        l.pos.keys = vec![
            crate::Key { t: 0.0, v: vec2(cx - d, y), ease: Ease::Linear },
            crate::Key { t: 4.0, v: vec2(cx + d, y), ease: Ease::Linear },
        ];
        let far = (r - mid).unsigned_abs() as f32;
        let m = if main { Preset::ZoomOut } else { Preset::Fade };
        l.enter = Some(Motion::new(m, 0.5).delay(if main { 0.0 } else { 0.25 + far * 0.08 }));
        if main {
            l.motion_blur = true;
            l.shadow = Some(Shadow { color: Color::BLACK.alpha(200), offset: vec2(0.0, 10.0), blur: 50.0 });
        }
    }
    // La rangée pleine passe devant les autres.
    let i = b.s.layers.iter().position(|l| l.name == "MOTION").unwrap();
    let l = b.s.layers.remove(i);
    b.s.layers.push(l);
}

fn quote(b: &mut Build, _: u32) {
    const PAPER: Color = Color::hex(0xEFE9DD);
    const GREEN: Color = Color::hex(0x1F3B2D);
    b.scene("Citation", 5.0, Fill::solid(GREEN), TransitionKind::Fade, Dir::Up);
    b.s.drift = 0.03;
    let (w, h) = (b.w, b.h);
    let blobs = Fill::linear(Color::hex(0x2F5A43).alpha(200), Color::hex(0x14271D).alpha(200), 0.0);
    b.decor(DecorStyle::Blobs, 5, blobs);
    let size = if b.a == Aspect::Wide { 104.0 } else { 86.0 };
    let l = b.text("“", "Playfair Display", 700, size * 3.4, Color::hex(0xE0B45A), w * 0.5, h * 0.5 - size * 2.2);
    l.enter = Some(Motion::new(Preset::Pop, 0.6));
    let l = b.text(
        "La simplicité est\nla sophistication\nsuprême.",
        "Playfair Display",
        700,
        size,
        PAPER,
        w * 0.5,
        h * 0.5 + size * 0.3,
    );
    tune(l, Align::Center, -10.0, w * 0.86);
    l.enter = Some(Motion::new(Preset::Blur, 1.6).by(Unit::Word, 0.8).delay(0.3));
    let l = b.shape("Trait", ShapeKind::Line, 130.0, 3.0, Color::hex(0xE0B45A), w * 0.5, h * 0.5 + size * 2.45);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(1.6));
    let l = b.text("Nom de l'auteur", "Inter Tight", 500, 38.0, PAPER.alpha(210), w * 0.5, h * 0.5 + size * 3.05);
    l.enter = Some(Motion::new(Preset::Tracking, 0.9).delay(1.7));
}

// ---------------------------------------------------------------- news

fn morning(b: &mut Build, _: u32) {
    const NAVY: Color = Color::hex(0x0A2A5E);
    const SUN: Color = Color::hex(0xFFC24B);
    const SKY: Color = Color::hex(0xFF8A4C);
    b.scene("Journal du matin", 6.0, Fill::linear(NAVY, SKY, 90.0), TransitionKind::Fade, Dir::Up);
    b.s.drift = 0.05;
    let (w, h) = (b.w, b.h);
    let u = w.min(h);
    let (gy, ty) = match b.a {
        Aspect::Tall => (h * 0.36, h * 0.62),
        Aspect::Wide => (h * 0.37, h * 0.61),
        Aspect::Square => (h * 0.38, h * 0.66),
    };
    let cx = w / 2.0;
    let l = b.decor(DecorStyle::Rays, 14, Fill::radial(SUN.alpha(120), SKY.alpha(0)));
    l.pos = vec2(cx, gy).into();
    l.blend = Blend::Screen;
    l.enter = Some(Motion::new(Preset::Fade, 1.0));
    // Soleil derrière le globe.
    let l = b.shape("Soleil", ShapeKind::Ellipse, u * 1.5, u * 1.5, SUN, cx, gy);
    l.fill = Fill::radial(SUN, SUN.alpha(0));
    l.blend = Blend::Screen;
    l.enter = Some(Motion::new(Preset::ZoomIn, 1.4));
    l.repeat = Some(LoopMotion::new(LoopPreset::Pulse));
    let l = b.decor(DecorStyle::Streaks, 16, Fill::linear(Color::WHITE.alpha(170), SUN.alpha(170), 0.0));
    l.blend = Blend::Add;
    if let Kind::Decor(d) = &mut l.kind {
        (d.angle, d.speed) = (-18.0, 1.4);
    }
    let globe = GlobeProps {
        style: GlobeStyle::Solid,
        radius: u * 0.31,
        speed: 28.0,
        longitude: -60.0,
        latitude: 14.0,
        ocean: Color::hex(0x1C5FB8),
        grid: Color::WHITE.alpha(60),
        dot: 1.0,
    };
    let l = b.add("Globe", Kind::Globe(globe), cx, gy);
    l.fill = Fill::linear(Color::hex(0xFFE3A3), Color::hex(0xFF9D4D), 60.0);
    l.enter = Some(Motion::new(Preset::ZoomIn, 1.1).amount(1.3));
    l.glow = Some(Glow { color: SUN, radius: 60.0, strength: 0.8 });
    // Anneaux en orbite.
    for (k, (r, tx, ty_, rot)) in [(0.92, 74.0, 0.0, -16.0), (1.06, 72.0, 0.0, 12.0)].into_iter().enumerate() {
        let c = if k == 0 { Color::WHITE } else { SUN };
        let l = b.shape("Orbite", ShapeKind::Ring, u * r, u * r, c, cx, gy);
        if let Kind::Shape(s) = &mut l.kind {
            s.inner = 0.965;
            s.sweep.keys = vec![
                crate::Key { t: 0.3 + 0.2 * k as f64, v: 0.0, ease: Ease::Smooth },
                crate::Key { t: 1.7 + 0.2 * k as f64, v: 0.86, ease: Ease::Linear },
            ];
        }
        l.tilt_x = tx.into();
        l.tilt_y = ty_.into();
        l.rot.keys = vec![
            crate::Key { t: 0.0, v: rot, ease: Ease::Linear },
            crate::Key { t: 6.0, v: rot + 14.0, ease: Ease::Linear },
        ];
    }
    let big = if b.a == Aspect::Wide { 210.0 } else { 170.0 };
    let l = b.text("LE JOURNAL", "Montserrat", 900, big, Color::WHITE, cx, ty);
    tune(l, Align::Center, -20.0, w * 0.88);
    l.fill = Fill::linear(Color::WHITE, Color::hex(0xD5E4FF), 90.0);
    l.extrude = Some(Extrude { depth: 60.0, color: NAVY });
    l.enter = Some(Motion::new(Preset::Flip, 1.0).by(Unit::Letter, 0.6).delay(0.7));
    l.tilt_x.keys = vec![
        crate::Key { t: 0.0, v: -14.0, ease: Ease::Smooth },
        crate::Key { t: 6.0, v: 6.0, ease: Ease::Smooth },
    ];
    l.shine = Some(Shine { delay: 2.0, sweep: 0.9, every: 2.6, ..Default::default() });
    l.shadow = Some(Shadow { color: NAVY.alpha(170), offset: vec2(0.0, 18.0), blur: 34.0 });
    let by = ty + big * 0.92;
    let bw = (big * 4.6).min(w * 0.8);
    let l = b.shape("Bandeau", ShapeKind::Rect, bw, big * 0.56, SUN, cx, by);
    if let Kind::Shape(s) = &mut l.kind {
        s.slant = 44.0;
    }
    l.fill = Fill::linear(SUN, Color::hex(0xFFA02E), 0.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.6).dir(Dir::Right).delay(1.5));
    l.shine = Some(Shine { delay: 2.3, sweep: 0.8, every: 2.6, ..Default::default() });
    let l = b.text("DU MATIN", "Montserrat", 700, big * 0.36, NAVY, cx, by);
    tune(l, Align::Center, 160.0, bw * 0.86);
    l.enter = Some(Motion::new(Preset::Reveal, 0.7).by(Unit::Letter, 0.6).delay(1.8));
    let l = b.text("Chaque jour à 6 h 30", "Montserrat", 500, 44.0, Color::WHITE, cx, by + big * 0.72);
    l.enter = Some(Motion::new(Preset::Fade, 0.8).delay(2.4));
}

const NEWS_RED: Color = Color::hex(0xE1061B);
const NEWS_DARK: Color = Color::hex(0x07122B);

/// Un film tout monté, avec les photos du campus et du pays. Il se remplit avec les siennes.
fn journal(a: Aspect) -> Project {
    use crate::montage::{Film, Seen, Wish, build, look};
    static SEEN: OnceLock<Vec<Seen>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| {
        use Picture::*;
        let all = [Baobabs, Road, Church, Fields, Gate, Campus];
        all.into_iter().filter_map(|p| look(&Film::Photo(picture(p)), None, &|| true)).collect()
    });
    let wish = Wish { line: "Carnet de".into(), title: "Voyage".into(), color: Color::hex(0xE01B24), secs: 11.0, brisk: false, aspect: a };
    let mut p = build(seen, None, &wish).unwrap_or_else(|| Project::fresh(a));
    p.name = "Carnet de voyage".into();
    p
}

fn breaking(a: Aspect) -> Project {
    let mut p = Project::empty("Breaking news", a.size().0, a.size().1);
    scene(&mut p, a, 0, |b, _| {
        let back = Fill::radial(Color::hex(0x7A0611), Color::hex(0x14020A));
        b.scene("Impact", 2.4, back, TransitionKind::Panel, Dir::Left);
        b.s.transition.dur = 0.45;
        b.s.drift = 0.06;
        let (w, h) = (b.w, b.h);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let l = b.decor(DecorStyle::Stripes, 12, Fill::solid(NEWS_RED.alpha(70)));
        if let Kind::Decor(d) = &mut l.kind {
            (d.angle, d.speed, d.scale) = (24.0, 1.6, 0.9);
        }
        let l = b.decor(DecorStyle::Streaks, 22, Fill::linear(Color::hex(0xFF6A6A), Color::WHITE, 0.0));
        l.blend = Blend::Add;
        if let Kind::Decor(d) = &mut l.kind {
            (d.angle, d.speed) = (-66.0, 3.0);
        }
        let size = if b.a == Aspect::Wide { 330.0 } else { 260.0 };
        let gap = size * 0.52;
        let l = b.shape("Panneau", ShapeKind::Rect, size * 2.9, size * 0.98, NEWS_RED, cx, cy + gap);
        if let Kind::Shape(s) = &mut l.kind {
            s.slant = 80.0;
        }
        l.fill = Fill::linear(NEWS_RED, Color::hex(0x9E0412), 90.0);
        l.enter = Some(Motion::new(Preset::Wipe, 0.35).dir(Dir::Right).delay(0.5));
        l.shine = Some(Shine { delay: 1.0, sweep: 0.6, every: 2.0, ..Default::default() });
        let l = b.text("BREAKING", "Barlow Condensed", 900, size, Color::WHITE, cx, cy - gap);
        tune(l, Align::Center, -10.0, w * 0.9);
        l.fill = Fill::linear(Color::WHITE, Color::hex(0xC9CEDA), 90.0);
        l.extrude = Some(Extrude { depth: 70.0, color: Color::hex(0x5A0610) });
        l.enter = Some(Motion::new(Preset::ZoomOut, 0.45).amount(1.6));
        l.motion_blur = true;
        l.tilt_y.keys = vec![
            crate::Key { t: 0.0, v: -16.0, ease: Ease::Out },
            crate::Key { t: 2.4, v: 6.0, ease: Ease::Linear },
        ];
        l.shine = Some(Shine { delay: 0.8, sweep: 0.6, every: 2.0, ..Default::default() });
        let l = b.text("NEWS", "Barlow Condensed", 900, size * 0.92, Color::WHITE, cx, cy + gap);
        tune(l, Align::Center, 40.0, w * 0.8);
        l.enter = Some(Motion::new(Preset::Reveal, 0.4).by(Unit::Letter, 0.5).delay(0.75));
        // Éclair blanc au moment de l'impact.
        let l = b.shape("Éclair", ShapeKind::Rect, w * 1.2, h * 1.2, Color::WHITE, cx, cy);
        l.opacity.keys = vec![
            crate::Key { t: 0.2, v: 0.0, ease: Ease::Linear },
            crate::Key { t: 0.25, v: 0.85, ease: Ease::Out },
            crate::Key { t: 0.55, v: 0.0, ease: Ease::Linear },
        ];
        l.end = 0.6;
    });
    scene(&mut p, a, 1, |b, _| {
        let back = Fill::linear(NEWS_DARK, Color::hex(0x12377A), 90.0);
        b.scene("Titre du jour", 6.0, back, TransitionKind::Fade, Dir::Up);
        let (w, h) = (b.w, b.h);
        let wide = b.a == Aspect::Wide;
        let l = b.decor(DecorStyle::Grid, 26, Fill::solid(Color::hex(0x5C8DFF).alpha(38)));
        if let Kind::Decor(d) = &mut l.kind {
            d.angle = 45.0;
        }
        let globe = GlobeProps {
            style: GlobeStyle::Dots,
            radius: if wide { 430.0 } else { 440.0 },
            speed: 16.0,
            longitude: -20.0,
            latitude: 12.0,
            ocean: Color::hex(0x0E2A63).alpha(200),
            grid: Color::hex(0x6FA0FF).alpha(70),
            dot: 1.1,
        };
        let g = match b.a {
            Aspect::Wide => (w * 0.74, h * 0.38),
            Aspect::Tall => (w * 0.5, h * 0.33),
            Aspect::Square => (w * 0.5, h * 0.36),
        };
        let l = b.add("Globe", Kind::Globe(globe), g.0, g.1);
        l.fill = Fill::solid(Color::hex(0x9CC0FF));
        l.glow = Some(Glow { color: Color::hex(0x2F6BFF), radius: 90.0, strength: 0.7 });
        l.enter = Some(Motion::new(Preset::ZoomIn, 0.9));
        let l = b.decor(DecorStyle::Streaks, 12, Fill::linear(Color::hex(0x6FA0FF), Color::hex(0xFF5566), 0.0));
        l.blend = Blend::Add;
        // Habillage bas : étiquette rouge, titre, sous-titre, bandeau défilant.
        let th = if wide { 74.0 } else { 84.0 };
        let base = if wide { h - 60.0 } else { h - h * 0.10 };
        let bar_h = if wide { 150.0 } else { 260.0 };
        let bar_y = base - th / 2.0 - bar_h / 2.0;
        let m = if wide { 90.0 } else { 0.0 };
        let l = b.shape("Fond du titre", ShapeKind::Rect, w - 2.0 * m, bar_h, Color::WHITE, w / 2.0, bar_y);
        l.fill = Fill::linear(Color::WHITE, Color::hex(0xDCE3F0), 90.0);
        l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.3));
        l.shadow = Some(Shadow { color: Color::BLACK.alpha(120), offset: vec2(0.0, 10.0), blur: 30.0 });
        let label_h = if wide { 78.0 } else { 90.0 };
        let label_w = if wide { 440.0 } else { 470.0 };
        let ly = bar_y - bar_h / 2.0 - label_h / 2.0;
        let lx = m + label_w / 2.0 + if wide { 0.0 } else { 40.0 };
        let l = b.shape("Étiquette", ShapeKind::Rect, label_w, label_h, NEWS_RED, lx, ly);
        if let Kind::Shape(s) = &mut l.kind {
            s.slant = 30.0;
        }
        l.enter = Some(Motion::new(Preset::Reveal, 0.45).delay(0.65));
        l.shine = Some(Shine { delay: 1.6, sweep: 0.7, every: 2.4, ..Default::default() });
        let l = b.text("BREAKING NEWS", "Barlow Condensed", 900, label_h * 0.74, Color::WHITE, lx, ly);
        tune(l, Align::Center, 20.0, label_w - 60.0);
        l.enter = Some(Motion::new(Preset::Reveal, 0.4).by(Unit::Word, 0.4).delay(0.8));
        let size = if wide { 88.0 } else { 96.0 };
        let title = if wide { "Le titre de ton information principale" } else { "Le titre de ton\ninformation principale" };
        let l = b.text(title, "Barlow Condensed", 700, size, NEWS_DARK, m + 44.0, bar_y);
        tune(l, Align::Left, 0.0, w - 2.0 * m - 88.0);
        l.enter = Some(Motion::new(Preset::Reveal, 0.7).by(Unit::Word, 0.6).delay(0.9));
        ticker(b, th, base, m);
    });
    p
}

/// Bandeau défilant en bas d'écran, avec son étiquette.
fn ticker(b: &mut Build, th: f32, y: f32, m: f32) {
    let w = b.w;
    let l = b.shape("Fond du bandeau", ShapeKind::Rect, w - 2.0 * m, th, NEWS_DARK, w / 2.0, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.5));
    let l = b.text(
        "Première information à écrire ici   •   Deuxième information   •   Troisième information   •",
        "Barlow Condensed",
        500,
        th * 0.62,
        Color::WHITE,
        w / 2.0,
        y,
    );
    if let Kind::Text(t) = &mut l.kind {
        (t.ticker, t.ticker_width, t.fit) = (190.0, w - 2.0 * m, 0.0);
    }
    l.name = "Bandeau défilant".into();
    l.enter = Some(Motion::new(Preset::Fade, 0.5).delay(0.9));
    let l = b.shape("Fond DIRECT", ShapeKind::Rect, 190.0, th, NEWS_RED, m + 95.0, y);
    l.enter = Some(Motion::new(Preset::Wipe, 0.4).dir(Dir::Right).delay(0.7));
    let l = b.text("DIRECT", "Barlow Condensed", 900, th * 0.66, Color::WHITE, m + 95.0, y);
    l.enter = Some(Motion::new(Preset::Fade, 0.3).delay(1.0));
    l.repeat = Some(LoopMotion { amount: 0.55, speed: 0.8, ..LoopMotion::new(LoopPreset::Blink) });
}

fn lower_third(b: &mut Build, _: u32) {
    let none = Fill { mode: FillMode::None, ..Fill::solid(Color::BLACK) };
    b.scene("Bandeau info", 8.0, none, TransitionKind::Cut, Dir::Up);
    b.p.grain = 0.0;
    let (w, h) = (b.w, b.h);
    let wide = b.a == Aspect::Wide;
    let m = if wide { 90.0 } else { 50.0 };
    let base = if wide { h - 70.0 } else { h * 0.84 };
    let bw = if wide { 900.0 } else { w - 2.0 * m - 60.0 };
    let (y1, y2) = (base - 205.0, base - 98.0);
    let out = |d: f32| Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Left).delay(d));
    let l = b.shape("Fond du nom", ShapeKind::Rect, bw, 120.0, NEWS_RED, m + bw / 2.0, y1);
    if let Kind::Shape(s) = &mut l.kind {
        s.slant = 36.0;
    }
    l.fill = Fill::linear(NEWS_RED, Color::hex(0xA80414), 0.0);
    l.enter = Some(Motion::new(Preset::Wipe, 0.55).dir(Dir::Right));
    l.exit = out(0.0);
    l.shine = Some(Shine { delay: 1.4, sweep: 0.8, every: 3.0, ..Default::default() });
    let l = b.text("Prénom Nom", "Barlow Condensed", 900, 92.0, Color::WHITE, m + 50.0, y1);
    tune(l, Align::Left, 0.0, bw - 100.0);
    l.enter = Some(Motion::new(Preset::Reveal, 0.6).by(Unit::Letter, 0.6).delay(0.3));
    l.exit = out(0.0);
    let l = b.shape("Fond du rôle", ShapeKind::Rect, bw * 0.78, 78.0, Color::WHITE, m + bw * 0.39 - 14.0, y2);
    if let Kind::Shape(s) = &mut l.kind {
        s.slant = 24.0;
    }
    l.enter = Some(Motion::new(Preset::Wipe, 0.5).dir(Dir::Right).delay(0.2));
    l.exit = out(0.0);
    let l = b.text("Journaliste, envoyé spécial", "Barlow Condensed", 500, 52.0, NEWS_DARK, m + 36.0, y2);
    tune(l, Align::Left, 0.0, bw * 0.78 - 80.0);
    l.enter = Some(Motion::new(Preset::Fade, 0.5).delay(0.55));
    l.exit = out(0.0);
    ticker(b, 66.0, base, 0.0);
    let n = b.s.layers.len();
    for l in &mut b.s.layers[n - 4..] {
        l.exit = Some(Motion::new(Preset::Fade, 0.4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Options, render};

    #[test]
    fn every_template_renders_in_every_format() {
        for t in ALL {
            assert!(GROUPS.contains(&t.group));
            for (a, _) in Aspect::ALL {
                let p = (t.build)(a);
                assert_eq!((p.width, p.height), a.size(), "{}", t.name);
                assert!(!p.scenes.is_empty());
                let mut o = Options::fit(&p, 96);
                o.transparent = true;
                for (i, s) in p.scenes.iter().enumerate() {
                    let pm = render(&p, p.scene_start(i) + s.duration * 0.6, &o);
                    let ink = pm.pixels().iter().filter(|p| p.alpha() > 100).count();
                    assert!(ink > 80, "{} / {} est presque vide ({ink})", t.name, s.name);
                }
            }
        }
    }

    #[test]
    fn template_ids_are_unique_and_files_reload() {
        for t in ALL {
            let p = (t.build)(Aspect::Tall);
            let mut ids: Vec<u64> =
                p.scenes.iter().flat_map(|s| s.layers.iter().map(|l| l.id).chain([s.id])).collect();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{}", t.name);
            assert!(Project::from_json(&p.to_json().unwrap()).unwrap() == p, "{}", t.name);
        }
    }

    #[test]
    fn main_text_stays_inside_the_picture() {
        for t in ALL {
            for (a, _) in Aspect::ALL {
                let p = (t.build)(a);
                for s in &p.scenes {
                    for l in &s.layers {
                        let Kind::Text(tp) = &l.kind else { continue };
                        // Les perforations d'une pellicule débordent exprès : ce n'est pas un texte à lire.
                        if tp.ticker != 0.0 || tp.size > 300.0 || matches!(l.name.as_str(), "Écho" | "Perforations") {
                            continue;
                        }
                        let at = |t: f64| crate::scene::content_area(l, t).mapped(&crate::scene::layer_proj(&p, l, t));
                        let inside = |t: f64| {
                            let b = at(t);
                            b.x0 > 5.0 && b.x1 < p.width as f32 - 5.0 && b.y1 < p.height as f32
                        };
                        let half = l.len() * 0.5;
                        // Une légende qui défile avec sa photo sort de l'image : elle doit y tenir entière à un arrêt.
                        let xs = || l.pos.keys.iter().map(|k| k.v.x);
                        let travel = xs().fold(f32::MIN, f32::max) - xs().fold(f32::MAX, f32::min);
                        let scrolls = travel > p.width as f32 * 0.5 && l.pos.keys.iter().any(|k| inside(k.t));
                        assert!(inside(half) || scrolls, "{} {a:?} « {} » {:?}", t.name, tp.text, at(half));
                    }
                }
            }
        }
    }

    fn new_ones() -> impl Iterator<Item = (&'static Template, Project)> {
        let mine = ALL.iter().filter(|t| GROUPS[..6].contains(&t.group));
        mine.flat_map(|t| Aspect::ALL.map(|(a, _)| (t, (t.build)(a))))
    }

    #[test]
    fn the_logo_is_whole_and_never_deformed() {
        let mut seen = 0;
        for (t, p) in new_ones() {
            for s in &p.scenes {
                for l in &s.layers {
                    let Kind::Image(i) = &l.kind else { continue };
                    if !Arc::ptr_eq(&p.assets[&i.asset], &logo()) {
                        continue;
                    }
                    seen += 1;
                    let z = i.size.at(0.0);
                    assert!((z.x / z.y - 1.0).abs() < 1e-6 && i.mount.is_none() && i.look == PhotoLook::default(), "{}", t.name);
                    // Un gros plan est coupé exprès : l'intro montre ensuite le logo entier.
                    if z.x > p.width.min(p.height) as f32 * 1.5 {
                        continue;
                    }
                    let q = crate::scene::layer_proj(&p, l, l.len());
                    let b = crate::scene::content_area(l, l.len()).mapped(&q);
                    let inside = b.x0 > 15.0 && b.y0 > 15.0 && b.x1 < p.width as f32 - 15.0 && b.y1 < p.height as f32 - 15.0;
                    assert!(inside, "{} : logo coupé, {b:?}", t.name);
                }
            }
        }
        assert!(seen >= 24, "{seen} logos");
    }

    #[test]
    fn a_hook_speaks_within_a_second_and_is_heard() {
        for (t, p) in new_ones().filter(|(t, _)| t.group == "Hooks") {
            let first = p.scenes[0].layers.iter().filter(|l| matches!(l.kind, Kind::Text(_))).map(cue::arrives);
            assert!(first.fold(f64::MAX, f64::min) < 1.0, "{}", t.name);
            assert!(p.sounds.len() >= 2, "{} n'a que {} bruitages", t.name, p.sounds.len());
        }
        for (t, p) in new_ones() {
            for s in &p.sounds {
                assert!(s.cue.is_some_and(|c| c.on.is_some()) && !p.unheard(s), "{} : {}", t.name, s.name);
                assert!(s.start < p.duration(), "{} : {}", t.name, s.name);
            }
            // Un même son n'est rangé qu'une fois.
            let used: std::collections::BTreeSet<u64> = p.sounds.iter().map(|s| s.audio).collect();
            assert_eq!(used.len(), p.audios.len(), "{}", t.name);
        }
    }

    /// Une vidéo filmée d'un trait laisse le modèle arriver et repartir : l'image ne saute ni avant ni après.
    #[test]
    fn a_model_laid_on_a_film_joins_it_without_a_jump() {
        use crate::{Take, Video, render};
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos/fragments.mp4");
        let clip = Arc::new(Video::open(&file).unwrap());
        let list: Vec<_> = ALL.iter().filter(|t| t.group == ON_FILM).collect();
        assert_eq!(list.len(), 11);
        for (t, (a, _)) in list.iter().flat_map(|t| Aspect::ALL.map(|a| (t, a))) {
            let model = (t.build)(a);
            let (w, h) = a.size();
            let (long, all) = (model.duration(), model.duration() + 4.0);
            assert_eq!(model.scenes.len(), 1, "{}", t.name);
            let mut p = Project::empty("film", w, h);
            p.next_id = 3;
            let v = p.keep_video(clip.clone());
            let take = Take { speed: clip.duration / all, ..Take::default() };
            let kind = Kind::Image(ImageProps { video: Some(take), ..ImageProps::new(v, vec2(w as f32, h as f32)) });
            let mut s = Scene::new(1, "Film", all, Fill::solid(Color::BLACK));
            s.layers.push(Layer { pos: vec2(w as f32 / 2.0, h as f32 / 2.0).into(), ..Layer::new(2, "film", kind, 0.0, all) });
            p.scenes.push(s);
            let bare = p.clone();
            assert!(!p.lay(model, 2.0, true).is_empty(), "{}", t.name);
            assert!((p.duration() - all).abs() < 1e-6);
            let ended = t.name == "Carte de vœux";
            for at in [2.0, 2.0 + long - 0.001].into_iter().take(2 - ended as usize) {
                let o = Options::fit(&p, 160);
                let (x, y) = (render::render(&bare, at, &o), render::render(&p, at, &o));
                let gap = x.data().iter().zip(y.data()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / x.data().len() as f64;
                assert!(gap < 2.5, "{} {a:?} : l'image saute de {gap:.1} à {at:.2} s", t.name);
            }
            // Au milieu, il se voit.
            let o = Options::fit(&p, 160);
            let (x, y) = (render::render(&bare, 2.0 + long / 2.0, &o), render::render(&p, 2.0 + long / 2.0, &o));
            let gap = x.data().iter().zip(y.data()).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / x.data().len() as f64;
            assert!(gap > 6.0, "{} {a:?} ne se voit pas ({gap:.1})", t.name);
        }
    }

    #[test]
    fn a_template_added_to_a_project_keeps_its_sounds() {
        let build = |n: &str| (ALL.iter().find(|t| t.name == n).unwrap().build)(Aspect::Tall);
        let mut p = build("Stop");
        let (mine, files) = (p.sounds.len(), p.audios.len());
        let other = build("Notification");
        let theirs: Vec<f64> = other.sounds.iter().map(|s| s.struck().unwrap()).collect();
        // Une musique posée dans l'autre projet, elle, n'est pas emportée.
        let mut with_music = other.clone();
        let (id, a) = with_music.audios.iter().next().map(|(id, a)| (*id, a.clone())).unwrap();
        with_music.sounds.push(Sound::new(9999, id, &a, 0.0));
        let start = p.duration();
        p.lay(with_music, start, false);
        assert_eq!(p.sounds.len(), mine + theirs.len());
        for (s, t) in p.sounds[mine..].iter().zip(&theirs) {
            assert!((s.struck().unwrap() - start - t).abs() < 1e-6, "{} : {:?} au lieu de {}", s.name, s.struck(), start + t);
            assert!(p.audios.contains_key(&s.audio));
        }
        assert!(p.audios.len() < files + other.audios.len(), "les bruitages communs sont rangés deux fois");
        let mut ids: Vec<u64> = p.scenes.iter().flat_map(|s| s.layers.iter().map(|l| l.id).chain([s.id])).chain(p.sounds.iter().map(|s| s.id)).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        // Ajouté deux fois, le logo n'est qu'une fois dans le fichier.
        let mut q = build("Pensée de la semaine");
        q.lay(build("Pensée de la semaine"), 1.0, false);
        assert_eq!(q.assets.len(), 1);
    }
}
