//! Garder un sujet au milieu de l'écran : l'image glisse et grossit dans sa fenêtre pour que le sujet, une personne
//! trouvée toute seule ou ce qu'on a montré d'un clic, y reste.

use crate::Within;
use crate::cut::Mask;
use crate::geom::Box2;
use crate::model::*;
use crate::scene::{content_area, framed};
use crate::steady::{self, Calm, Steady};
use crate::video::{For, Look, Mark, Quest, Video};
use crate::want::{Want, wish};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, Weak};

/// Images étudiées par seconde de clip.
const FINE: f64 = 30.0;
/// Le zoom automatique ne dépasse pas cette valeur : au-delà, l'image perd trop.
const MOST: f32 = 2.0;
pub const ZOOMS: std::ops::RangeInclusive<f32> = 1.0..=4.0;
/// Part du clip où le zoom automatique garantit que le sujet arrive au milieu.
const OFTEN: f32 = 0.92;
/// Place gardée au-dessus d'une tête, et autour d'une personne, en part de la fenêtre.
const HAIR: f32 = 0.06;
const ROOM: f32 = 1.12;

/// Réglage d'une photo ou d'une vidéo dont le sujet reste au milieu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Center {
    /// Points posés sur le sujet. Aucun : les personnes, ou le sujet d'une photo, trouvés tout seuls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    /// Grossissement. Rien : juste assez pour que le sujet arrive au milieu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
    /// Douceur du mouvement, de 0 à 1.
    #[serde(default = "half")]
    pub calm: f32,
}

fn half() -> f32 {
    0.5
}

impl Default for Center {
    fn default() -> Center {
        Center { marks: Vec::new(), zoom: None, calm: half() }
    }
}

impl Center {
    pub(crate) fn sanitize(&mut self) {
        self.marks.retain(|m| m.at.is_finite() && m.x.is_finite() && m.y.is_finite());
        for m in &mut self.marks {
            (m.at, m.x, m.y) = (m.at.max(0.0), m.x.clamp(0.0, 1.0), m.y.clamp(0.0, 1.0));
        }
        self.zoom = self.zoom.filter(|z| z.is_finite()).map(|z| z.within(*ZOOMS.start(), *ZOOMS.end()));
        self.calm = if self.calm.is_finite() { self.calm.clamp(0.0, 1.0) } else { half() };
    }

    /// Largeur du lissage, en secondes.
    fn slow(&self) -> f64 {
        0.04 + 1.2 * (self.calm as f64).powi(2)
    }
}

/// Un sujet dans une image, en proportion de celle-ci.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Figure {
    pub x: f32,
    pub y: f32,
    /// Place qu'il prend. Nulle pour un simple point.
    pub w: f32,
    pub h: f32,
    /// Part de l'image qu'il couvre.
    pub mass: f32,
    /// Sa tête : milieu, haut, menton et largeur. Nulle si l'on ne la reconnaît pas.
    pub head: [f32; 4],
}

impl Figure {
    fn mix(&self, o: &Figure, k: f32) -> Figure {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Figure { x: m(self.x, o.x), y: m(self.y, o.y), w: m(self.w, o.w), h: m(self.h, o.h), mass: m(self.mass, o.mass), head: if k < 0.5 { self.head } else { o.head } }
    }

    fn dot(m: &Mark) -> Figure {
        Figure { x: m.x, y: m.y, ..Figure::default() }
    }
}

/// Personnes, ou groupes de personnes qui se touchent, d'un masque.
pub(crate) fn figures(m: &Mask) -> Vec<Figure> {
    let mut cols = vec![0u64; m.w];
    m.data.iter().enumerate().filter(|v| *v.1 > 100).for_each(|(i, v)| cols[i % m.w] += *v as u64);
    let low = cols.iter().max().map_or(0, |v| v / 16);
    // Un groupe s'arrête où l'on voit franchement le décor derrière.
    let gap = (m.w / 100).max(1);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for x in (0..m.w).filter(|x| cols[*x] > low) {
        match spans.last_mut() {
            Some(s) if x - s.1 <= gap => s.1 = x,
            _ => spans.push((x, x)),
        }
    }
    let all: Vec<Figure> = spans.into_iter().filter_map(|(a, b)| figure(m, a, b)).collect();
    let most = all.iter().map(|f| f.mass).fold(0.0, f32::max);
    all.into_iter().filter(|f| f.mass > most * 0.05).collect()
}

/// Ce que montre le masque entre deux colonnes : son milieu, et son étendue sans les bouts qui dépassent.
fn figure(m: &Mask, from: usize, to: usize) -> Option<Figure> {
    let wide = to - from + 1;
    let own = || (0..m.h).flat_map(|y| (from..=to).map(move |x| (x, y))).map(|(x, y)| (x, y, m.data[y * m.w + x])).filter(|v| v.2 > 100);
    let (mut cols, mut rows, mut all) = (vec![0u64; wide], vec![0u64; m.h], 0u64);
    for (x, y, v) in own() {
        cols[x - from] += v as u64;
        rows[y] += v as u64;
        all += v as u64;
    }
    let mass = all as f32 / (255.0 * m.data.len() as f32);
    if mass < 0.0012 {
        return None;
    }
    // Entre un cinquantième et le reste : une main levée ne déplace pas tout le cadre.
    let ends = |v: &[u64]| {
        let mut sum = 0;
        let mut kept = v.iter().enumerate().filter(|(_, c)| {
            sum += **c;
            sum > all / 50 && sum - **c < all - all / 50
        });
        let a = kept.next().map_or(0, |f| f.0);
        (a, kept.last().map_or(a, |f| f.0) + 1)
    };
    let ((x0, x1), (y0, y1)) = (ends(&cols), ends(&rows));
    // Le milieu est celui de la tête et du buste : ni un bras tendu, ni un pas, ne le déplace vraiment.
    let bust = y0 + (y1 - y0) * 9 / 20;
    let mut thick = vec![0f64; wide];
    own().for_each(|(x, y, v)| thick[x - from] += v as f64 * if y <= bust { 1.0 } else { 0.25 });
    let (sum, at) = thick.iter().enumerate().fold((0.0, 0.0), |(s, a), (i, c)| (s + c * c, a + c * c * (i as f64 + 0.5)));
    let (w, h) = (m.w as f32, m.h as f32);
    let x = (from as f32 + (at / sum) as f32) / w;
    let head = head(m, (x * w) as usize, (x1 - x0) / 5).unwrap_or_default();
    Some(Figure { head, x, y: (y0 + y1) as f32 / 2.0 / h, w: (x1 - x0) as f32 / w, h: (y1 - y0) as f32 / h, mass })
}

/// La tête d'une silhouette dont le buste est vers la colonne `x`, à `reach` près. On descend depuis le haut du crâne :
/// une tête est un peu plus haute que large, et les épaules ne viennent qu'après.
fn head(m: &Mask, x: usize, reach: usize) -> Option<[f32; 4]> {
    let (from, to) = (x.saturating_sub(reach), (x + reach).min(m.w - 1));
    // Le plus large trait du masque, sur cette ligne, qui passe par là.
    let row = |y: usize| {
        let on = |x: usize| m.data[y * m.w + x] > 127;
        let mut best: Option<(usize, usize)> = None;
        let mut x = from;
        while x <= to {
            if !on(x) {
                x += 1;
                continue;
            }
            let a = (0..=x).rev().take_while(|x| on(*x)).last()?;
            let b = (x..m.w).take_while(|x| on(*x)).last()? + 1;
            if best.is_none_or(|r| b - a > r.1 - r.0) {
                best = Some((a, b));
            }
            x = b + 1;
        }
        best
    };
    let top = (0..m.h).find(|y| row(*y).is_some())?;
    let mut rows: Vec<(usize, usize)> = Vec::new();
    for y in top..m.h {
        // Une barbe ou un col de la couleur du décor coupe parfois la silhouette sous le menton.
        let here = row(y);
        rows.extend(here);
        let n = rows.len();
        // La moitié du milieu, sans le sommet du crâne ni le cou.
        let mut wide: Vec<usize> = rows[n / 4..(n * 3 / 4).max(n / 4 + 1)].iter().map(|r| r.1 - r.0).collect();
        wide.sort_unstable();
        let w = wide[wide.len() / 2];
        if n as f32 >= w as f32 * if here.is_some() { 1.38 } else { 0.9 } && n >= 4 {
            let mid = rows[n / 2];
            let tiny = (w as f32) < 0.02 * m.w as f32;
            return (!tiny).then_some([(mid.0 + mid.1) as f32 / 2.0 / m.w as f32, top as f32 / m.h as f32, (top + n) as f32 / m.h as f32, w as f32 / m.w as f32]);
        }
        here?;
    }
    None
}

/// Ce que montrent ensemble plusieurs groupes. Rien s'ils ne tiennent pas dans la fenêtre, large de `share`.
fn together(all: &[Figure], share: f32) -> Option<Figure> {
    if all.len() < 2 {
        return all.first().copied();
    }
    let mut b = Box2::EMPTY;
    for f in all {
        b.add(f.x - f.w / 2.0, f.y - f.h / 2.0);
        b.add(f.x + f.w / 2.0, f.y + f.h / 2.0);
    }
    let (x, y) = b.center();
    let mass = all.iter().map(|f| f.mass).sum();
    (b.w() * ROOM <= share).then_some(Figure { x, y, w: b.w(), h: b.h(), mass, head: [0.0; 4] })
}

/// Le sujet, instant après instant, parmi tous ceux qu'on voit : tout le monde si l'on tient d'habitude dans la
/// fenêtre, sinon le plus présent, sans sauter de l'un à l'autre.
fn follow(seen: &[Arc<[Figure]>], share: f32) -> Vec<Option<Figure>> {
    let many = seen.iter().filter(|s| s.len() > 1).count();
    let fit = seen.iter().filter(|s| s.len() > 1 && together(s, share).is_some()).count();
    if fit * 3 >= many * 2 {
        let main = |s: &Arc<[Figure]>| s.iter().max_by(|a, b| a.mass.total_cmp(&b.mass)).copied();
        return seen.iter().map(|s| together(s, share).or_else(|| main(s))).collect();
    }
    let most = seen.iter().flat_map(|s| s.iter()).map(|f| f.mass).fold(1e-6, f32::max);
    // Meilleur chemin : la place prise à l'écran compte, les sauts coûtent.
    let full: Vec<usize> = (0..seen.len()).filter(|i| !seen[*i].is_empty()).collect();
    let mut back: Vec<Vec<usize>> = Vec::new();
    let mut score: Vec<f32> = Vec::new();
    for (k, i) in full.iter().enumerate() {
        let mut next = Vec::new();
        let mut from = Vec::new();
        for f in seen[*i].iter() {
            let jump = |j: usize| score[j] - 5.0 * (seen[full[k - 1]][j].x - f.x).abs();
            let best = if k == 0 { 0 } else { (0..score.len()).max_by(|a, b| jump(*a).total_cmp(&jump(*b))).unwrap_or(0) };
            next.push(f.mass / most + if k == 0 { 0.0 } else { jump(best) });
            from.push(best);
        }
        score = next;
        back.push(from);
    }
    let mut out = vec![None; seen.len()];
    let mut j = (0..score.len()).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(0);
    for (k, i) in full.iter().enumerate().rev() {
        out[*i] = Some(seen[*i][j]);
        j = back[k][j];
    }
    out
}

/// Le cadrage de tout un clip.
#[derive(Debug)]
pub struct Plan {
    /// Milieu de la fenêtre dans l'image, à intervalles réguliers.
    path: Vec<(f32, f32)>,
    pub zoom: f32,
    /// Faux si aucun sujet n'a été trouvé.
    pub found: bool,
    /// Vrai quand plus rien ne peut changer.
    pub done: bool,
}

/// Ce qu'un calque montre, vu comme une fenêtre fixe : sa place, et la part de l'image qu'elle laisse voir sans zoom.
struct Window {
    /// Le calque couvre l'écran : la fenêtre est l'écran lui-même.
    full: bool,
    share: (f32, f32),
}

/// Un calque droit qui remplit l'écran.
fn covers(l: &Layer, t: f64, w: f32, h: f32) -> Option<Box2> {
    if l.rot.at(t) != 0.0 || l.tilt_x.at(t) != 0.0 || l.tilt_y.at(t) != 0.0 {
        return None;
    }
    let (a, k, p) = (content_area(l, t), l.scale.at(t), l.pos.at(t));
    let (u, v) = ((p.x + a.x0 * k.x, p.x + a.x1 * k.x), (p.y + a.y0 * k.y, p.y + a.y1 * k.y));
    let b = Box2::new(u.0.min(u.1), v.0.min(v.1), u.0.max(u.1), v.0.max(v.1));
    (b.x0 <= 1.0 && b.y0 <= 1.0 && b.x1 >= w - 1.0 && b.y1 >= h - 1.0).then_some(b)
}

fn window(p: &Project, l: &Layer, i: &ImageProps, t: f64, size: (f32, f32)) -> Window {
    let area = content_area(l, t);
    let (b, part) = framed(i, area, size.0, size.1);
    let share = (part[2] - part[0], part[3] - part[1]);
    let (w, h) = (p.width as f32, p.height as f32);
    match covers(l, t, w, h).filter(|_| b == area) {
        Some(b) => Window { full: true, share: (share.0 * (w / b.w()).min(1.0), share.1 * (h / b.h()).min(1.0)) },
        None => Window { full: false, share },
    }
}

/// Le même calque, réduit à l'écran s'il le couvre : ce qui en dépasse sert seulement à recadrer.
pub(crate) fn trimmed(l: &Layer, t: f64, w: f32, h: f32) -> Cow<'_, Layer> {
    let Kind::Image(i) = &l.kind else { return Cow::Borrowed(l) };
    let whole = i.mount.as_ref().is_none_or(|m| m.window(content_area(l, t)) == content_area(l, t));
    if i.center.is_none() || !whole || covers(l, t, w, h).is_none() {
        return Cow::Borrowed(l);
    }
    let mut out = l.clone();
    let k = l.scale.at(t);
    out.pos = vec2(w / 2.0, h / 2.0).into();
    let Kind::Image(i) = &mut out.kind else { unreachable!() };
    i.size = vec2(w / k.x.abs().max(1e-4), h / k.y.abs().max(1e-4)).into();
    i.radius = 0.0;
    Cow::Owned(out)
}

/// Taille de l'image d'un calque.
fn size_of(p: &Project, i: &ImageProps) -> Option<(f32, f32)> {
    match i.video {
        Some(_) => p.videos.get(&i.asset).map(|v| (v.width as f32, v.height as f32)),
        None => p.assets.get(&i.asset).map(|a| (a.image.width() as f32, a.image.height() as f32)),
    }
}

/// Temps pendant lequel un calque peut se voir dans sa scène, compté depuis son début.
pub(crate) fn extent(p: &Project, l: &Layer) -> f64 {
    // Un calque qui passe sous ceux des scènes en traverse plusieurs : aucune ne l'arrête.
    let end = crate::follow::scene_of(p, l.id).filter(|_| !l.low).map_or(f64::MAX, |s| s.duration - l.start);
    l.len().min(end).max(0.0)
}

/// Le calque tel qu'il se montre, une fois son sujet ramené au milieu.
pub(crate) fn settle<'a>(p: &Project, l: Cow<'a, Layer>, t: f64) -> Cow<'a, Layer> {
    let Kind::Image(i) = &l.kind else { return l };
    let Some((_, size)) = i.center.as_ref().zip(size_of(p, i)) else { return l };
    let win = window(p, &l, i, t, size);
    let Some(plan) = plan_of(p, &l, i, win.share) else { return l };
    let part = between(p, &l, i, t, win.share).unwrap_or_else(|| plan.part(t, win.share));
    let mut out = if win.full { trimmed(&l, t, p.width as f32, p.height as f32).into_owned() } else { l.into_owned() };
    let Kind::Image(i) = &mut out.kind else { unreachable!() };
    (i.center, i.view) = (None, Some(part));
    Cow::Owned(out)
}

/// Ce que montre un cadre plein qui change de taille : entre deux cadrages voisins, pour glisser sans à-coups.
fn between(p: &Project, l: &Layer, i: &ImageProps, t: f64, share: (f32, f32)) -> Option<[f32; 4]> {
    if !i.size.animated() || i.mount.as_ref()?.style != crate::paper::MountStyle::Full {
        return None;
    }
    // Un seul côté change : l'autre montre déjà tout.
    let wide = share.0 < share.1;
    let s = if wide { share.0 } else { share.1 } * 64.0;
    let low = s.floor();
    let of = |n: f32| {
        let n = n.max(1.0).min(64.0) / 64.0;
        plan_of(p, l, i, if wide { (n, share.1) } else { (share.0, n) }).map(|k| k.part(t, share))
    };
    let (a, b) = (of(low)?, of(low + 1.0)?);
    Some(std::array::from_fn(|n| a[n] + (b[n] - a[n]) * (s - low)))
}

/// Le cadrage d'un calque, tel qu'on le connaît à cette heure. Rien s'il ne garde pas son sujet au milieu.
pub fn plan(p: &Project, l: &Layer) -> Option<Arc<Plan>> {
    let Kind::Image(i) = &l.kind else { return None };
    let (_, size) = i.center.as_ref().zip(size_of(p, i))?;
    plan_of(p, l, i, window(p, l, i, (l.rest_time() - l.start).max(0.0), size).share)
}

/// De quoi reconnaître un cadrage déjà calculé.
#[derive(Clone, PartialEq)]
struct Key {
    center: Center,
    take: Option<Take>,
    steady: Option<Steady>,
    len: f64,
    share: (f32, f32),
}

enum Whose {
    Film(Weak<Video>),
    Photo(Weak<Asset>),
}

static KNOWN: Mutex<Vec<(Whose, Key, Arc<Plan>)>> = Mutex::new(Vec::new());

fn plan_of(p: &Project, l: &Layer, i: &ImageProps, share: (f32, f32)) -> Option<Arc<Plan>> {
    let c = i.center.as_ref()?;
    // Un calque qui grossit peu à peu ne change pas de cadrage à chaque image.
    let near = |v: f32| (v * 64.0).round().max(1.0) / 64.0;
    let share = (near(share.0), near(share.1));
    let key = Key { center: c.clone(), take: i.video.clone().map(|t| Take { volume: 1.0.into(), ..t }), steady: i.steady, len: extent(p, l), share };
    let film = i.video.as_ref().and_then(|_| p.videos.get(&i.asset));
    let photo = p.assets.get(&i.asset).filter(|_| i.video.is_none());
    let same = |w: &Whose| match (w, film, photo) {
        (Whose::Film(w), Some(v), _) => w.as_ptr() == Arc::as_ptr(v),
        (Whose::Photo(w), _, Some(a)) => w.as_ptr() == Arc::as_ptr(a),
        _ => false,
    };
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known().iter().find(|k| k.1 == key && same(&k.0)) {
        return Some(k.2.clone());
    }
    let (raw, done) = match (film, photo) {
        (Some(v), _) => {
            let calm = steady::plan(p, l);
            let (raw, done) = on_film(v, c, i.video.as_ref()?, key.len, share.0, calm.as_deref());
            (raw, done && (calm.is_some() || i.steady.is_none() || v.sway_error().is_some()))
        }
        (_, Some(a)) => on_photo(a, c, share.0),
        _ => return None,
    };
    let plan = Arc::new(Plan::new(raw, c, share, done));
    if done {
        let whose = film.map(|v| Whose::Film(Arc::downgrade(v))).or(photo.map(|a| Whose::Photo(Arc::downgrade(a))))?;
        let mut all = known();
        all.retain(|k| match &k.0 {
            Whose::Film(w) => w.strong_count() > 0,
            Whose::Photo(w) => w.strong_count() > 0,
        });
        if all.len() >= 64 {
            all.remove(0);
        }
        all.push((whose, key, plan.clone()));
    }
    Some(plan)
}

/// Où est le sujet d'une photo, et si l'on est sûr de la réponse.
fn on_photo(a: &Arc<Asset>, c: &Center, share: f32) -> (Vec<Option<Figure>>, bool) {
    if let Some(m) = c.marks.last() {
        return (vec![Some(Figure::dot(m))], true);
    }
    if a.has_holes() {
        let of = |[x0, y0, x1, y1]: [f32; 4]| Figure { x: (x0 + x1) / 2.0, y: (y0 + y1) / 2.0, w: x1 - x0, h: y1 - y0, mass: 1.0, head: [0.0; 4] };
        return (vec![a.bounds(false).map(of)], true);
    }
    if !a.mask_done() {
        wish(Want::Mask(a.clone()));
        return (vec![None], false);
    }
    (follow(&[a.mask_ready().map_or(Vec::new(), figures).into()], share), true)
}

/// Où est le sujet au fil d'un clip, dans l'image telle qu'elle se montre.
fn on_film(v: &Arc<Video>, c: &Center, take: &Take, len: f64, share: f32, calm: Option<&Calm>) -> (Vec<Option<Figure>>, bool) {
    let n = ((len * FINE).ceil() as usize).max(1) + 1;
    let shots = (0..n).map(|k| take.shot((k as f64 / FINE).min(len), v.duration));
    if !c.marks.is_empty() {
        let mut late = None;
        let all: Vec<_> = shots
            .map(|s| {
                let h = v.peek(&c.marks, s, calm);
                if late.is_none() && h.is_some_and(|h| !h.sure) {
                    late = Some(s);
                }
                h.map(|h| Figure { x: h.x, y: h.y, ..Figure::default() })
            })
            .collect();
        let late = late.filter(|_| v.paths_error().is_none());
        // Une seule demande : la première image dont la réponse peut encore changer.
        late.iter().for_each(|s| _ = v.held(&c.marks, *s, calm));
        if all.iter().all(Option::is_none) {
            return (vec![Some(Figure::dot(&c.marks[0]))], false);
        }
        return (all, late.is_none());
    }
    let lay = |n: u32, all: Arc<[Figure]>| {
        let Some(k) = calm else { return all };
        let one = |f: &Figure| {
            let (x, y) = k.shown(n as usize, (f.x, f.y));
            Figure { x, y, w: f.w * k.zoom as f32, h: f.h * k.zoom as f32, ..*f }
        };
        all.iter().map(one).collect()
    };
    let mut waiting = false;
    let (when, seen): (Vec<f64>, Vec<Arc<[Figure]>>) = glances(v, take, len)
        .into_iter()
        .filter_map(|n| match v.figures(n) {
            Look::Seen(f) => Some((v.moment(n), lay(n, f))),
            Look::Later => {
                if !std::mem::replace(&mut waiting, true) {
                    v.await_figure(n);
                }
                None
            }
            Look::Never => None,
        })
        .unzip();
    let known: Vec<(f64, Figure)> = when.into_iter().zip(follow(&seen, share)).filter_map(|(t, f)| Some((t, f?))).collect();
    let at = |t: f64| {
        let i = known.partition_point(|k| k.0 <= t);
        let (a, b) = (i.checked_sub(1).map(|i| known[i]), known.get(i).copied());
        match (a, b) {
            (Some(a), Some(b)) => Some(a.1.mix(&b.1, ((t - a.0) / (b.0 - a.0).max(1e-6)) as f32)),
            (a, b) => a.or(b).map(|k| k.1),
        }
    };
    (shots.map(|s| at(s.t)).collect(), !waiting)
}

/// Images d'une vidéo où chercher les personnes, pour un clip de cette durée.
fn glances(v: &Video, take: &Take, len: f64) -> BTreeSet<u32> {
    let (from, to) = take.passage(len, v.duration);
    v.glances(from, to)
}

/// Lisse une suite de valeurs par une courbe en cloche, large de `s` pas. Aux deux bouts, le mouvement est supposé
/// continuer comme il allait.
fn calm(v: &[f32], s: f32) -> Vec<f32> {
    if v.len() < 2 || s < 0.3 {
        return v.to_vec();
    }
    let r = (s * 3.0).ceil() as i64;
    let bell: Vec<f32> = (-r..=r).map(|k| (-(k * k) as f32 / (2.0 * s * s)).exp()).collect();
    let all: f32 = bell.iter().sum();
    let last = v.len() as i64 - 1;
    let at = |i: i64| {
        let own = |i: i64| v[i.within(0, last) as usize];
        if i < 0 { 2.0 * own(0) - own(-i) } else if i > last { 2.0 * own(last) - own(2 * last - i) } else { own(i) }
    };
    let one = |i: i64| (-r..=r).zip(&bell).map(|(k, b)| b * at(i + k)).sum::<f32>() / all;
    (0..=last).map(one).collect()
}

impl Plan {
    /// `share` : part de l'image que montre la fenêtre sans zoom.
    fn new(raw: Vec<Option<Figure>>, c: &Center, share: (f32, f32), done: bool) -> Plan {
        let found = raw.iter().any(Option::is_some);
        let first = raw.iter().flatten().next().copied().unwrap_or(Figure { x: 0.5, y: 0.5, ..Figure::default() });
        // Quand le sujet ne se voit plus, la fenêtre l'attend là où il était.
        let all: Vec<Figure> = raw.iter().scan(first, |last, f| {
            *last = f.unwrap_or(*last);
            Some(*last)
        }).collect();
        let s = (c.slow() * FINE) as f32;
        let of = |f: fn(&Figure) -> f32| calm(&all.iter().map(f).collect::<Vec<_>>(), s);
        let (x, y, w, h) = (of(|f| f.x), of(|f| f.y), of(|f| f.w), of(|f| f.h));
        // Zoom qu'il faut pour amener le sujet au milieu sans montrer de bord, tant qu'il tient dans la fenêtre.
        let need = |at: f32, share: f32, own: f32| {
            let fit = if own > 0.0 { share / (own * ROOM) } else { f32::MAX };
            (share / (2.0 * at.min(1.0 - at)).max(1e-3)).min(fit).max(1.0)
        };
        // Une personne n'a pas besoin d'être au milieu de haut en bas : ce serait lui couper les pieds pour rien.
        let tall = |i: usize| if h[i] > 0.0 { 1.0 } else { need(y[i], share.1, h[i]) };
        let mut wish: Vec<f32> = (0..x.len()).map(|i| need(x[i], share.0, w[i]).max(tall(i))).collect();
        wish.sort_by(f32::total_cmp);
        let auto = wish[((wish.len() - 1) as f32 * OFTEN).round() as usize].min(MOST);
        let zoom = c.zoom.unwrap_or(if found { auto } else { 1.0 });
        let (pw, ph) = (share.0 / zoom, share.1 / zoom);
        let hold = |v: f32, half: f32| if half >= 0.5 { 0.5 } else { v.within(half, 1.0 - half) };
        // Retenu au bord avant d'être lissé : la fenêtre y arrive en douceur, et n'en sort jamais.
        let xs: Vec<f32> = all.iter().map(|f| hold(f.x, pw / 2.0)).collect();
        let ys: Vec<f32> = all.iter().map(|f| {
            // Une tête ne se coupe pas, même pour mettre un corps au milieu.
            let head = f.y - f.h / 2.0 - HAIR * ph + ph / 2.0;
            hold(if f.h > 0.0 { f.y.min(head) } else { f.y }, ph / 2.0)
        }).collect();
        Plan { path: calm(&xs, s).into_iter().zip(calm(&ys, s)).collect(), zoom, found, done }
    }

    /// Milieu de la fenêtre dans l'image, `t` secondes après le début du clip.
    pub fn look(&self, t: f64) -> (f32, f32) {
        let last = self.path.len() - 1;
        let k = (t * FINE).within(0.0, last as f64);
        let (i, f) = (k as usize, k.fract() as f32);
        let (a, b) = (self.path[i], self.path[(i + 1).min(last)]);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }

    /// Partie de l'image montrée `t` secondes après le début du clip : gauche, haut, droite, bas.
    fn part(&self, t: f64, share: (f32, f32)) -> [f32; 4] {
        let (x, y) = self.look(t);
        let (pw, ph) = ((share.0 / self.zoom).min(1.0), (share.1 / self.zoom).min(1.0));
        let from = |v: f32, p: f32| (v - p / 2.0).within(0.0, 1.0 - p);
        let (x, y) = (from(x, pw), from(y, ph));
        [x, y, x + pw, y + ph]
    }
}

/// Une vidéo dont le sujet reste au milieu, et le passage qu'elle montre.
struct Kept<'a> {
    id: u64,
    video: &'a Arc<Video>,
    center: &'a Center,
    take: &'a Take,
    len: f64,
}

impl Project {
    /// Vidéos gardées au centre qui se voient à l'un de ces instants.
    fn kept(&self, times: impl Iterator<Item = f64>) -> Vec<Kept<'_>> {
        let on = |l: &Layer| matches!(&l.kind, Kind::Image(i) if i.center.is_some() && i.video.is_some());
        if !self.layers().any(on) {
            return Vec::new();
        }
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut out = Vec::new();
        for t in times {
            let Some((k, lt)) = self.locate(t) else { break };
            for (s, lt) in self.shown_at(k, lt) {
                for l in s.layers.iter().filter(|l| l.active_at(lt) && on(l)) {
                    let Kind::Image(i) = &l.kind else { continue };
                    if let (Some(center), Some(take), Some(video)) = (&i.center, &i.video, self.videos.get(&i.asset))
                        && seen.insert(l.id)
                    {
                        out.push(Kept { id: i.asset, video, center, take, len: extent(self, l) });
                    }
                }
            }
        }
        out
    }

    /// Images où chercher des personnes pour les garder au milieu : tout le clip, dont dépend le zoom.
    pub(crate) fn watched(&self, times: impl Iterator<Item = f64>) -> Vec<(u64, BTreeSet<u32>)> {
        let kept = self.kept(times).into_iter().filter(|k| k.center.marks.is_empty());
        kept.map(|k| (k.id, glances(k.video, k.take, k.len))).collect()
    }

    /// Sujets montrés d'un clic à suivre d'un bout à l'autre de leur clip.
    pub(crate) fn chased(&self, times: impl Iterator<Item = f64>) -> Vec<(u64, Quest)> {
        let kept = self.kept(times).into_iter().filter(|k| !k.center.marks.is_empty());
        kept.map(|k| {
            let (from, to) = k.take.passage(k.len, k.video.duration);
            (k.id, Quest { marks: k.center.marks.clone(), from, to: to + 1.1 / k.video.rate() })
        })
        .collect()
    }

    /// Où en est la recherche du sujet d'un calque, pour l'aperçu.
    pub fn center_progress(&self, l: &Layer) -> Option<f32> {
        let Kind::Image(i) = &l.kind else { return None };
        let (c, v) = i.center.as_ref().zip(self.videos.get(&i.asset).filter(|_| i.video.is_some()))?;
        if c.marks.is_empty() { v.people_progress(For::Preview) } else { v.paths_progress(For::Preview) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, w: f32, mass: f32) -> Figure {
        Figure { x, y: 0.5, w, h: 0.6, mass, head: [0.0; 4] }
    }

    #[test]
    fn people_apart_are_told_apart_and_an_arm_does_not_count() {
        let mut m = Mask { w: 200, h: 100, data: vec![0; 20_000] };
        let mut block = |x0: usize, y0: usize, w: usize, h: usize| (0..w * h).for_each(|i| m.data[(y0 + i / w) * 200 + x0 + i % w] = 255);
        // Un corps et son bras tendu, puis quelqu'un d'autre, puis une poussière.
        block(40, 10, 20, 80);
        block(60, 40, 40, 5);
        block(150, 30, 16, 60);
        block(190, 50, 3, 3);
        let all = figures(&m);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!((all[0].x - 0.25).abs() < 0.02 && (all[1].x - 0.79).abs() < 0.01, "{all:?}");
        assert!((all[0].h - 0.8).abs() < 0.05 && all[0].mass > all[1].mass);
        assert!(figures(&Mask { w: 20, h: 20, data: vec![90; 400] }).is_empty());
    }

    #[test]
    fn a_head_is_told_from_the_shoulders() {
        // Une tête ovale, un cou, des épaules ; une main levée sur le côté.
        let mut m = Mask { w: 200, h: 200, data: vec![0; 40_000] };
        for y in 0..200 {
            for x in 0..200 {
                let (u, v) = (x as f32 - 100.0, y as f32 - 60.0);
                let on = (u / 20.0).powi(2) + (v / 27.0).powi(2) < 1.0 || (u.abs() < 9.0 && (80..100).contains(&y)) || (u.abs() < 50.0 && y >= 98) || ((140..150).contains(&x) && y > 20);
                m.data[y * 200 + x] = on as u8 * 255;
            }
        }
        let [x, top, chin, w] = figures(&m)[0].head;
        assert!((x - 0.5).abs() < 0.03 && (top - 0.165).abs() < 0.02 && (chin - 0.435).abs() < 0.05 && (w - 0.19).abs() < 0.04, "{x} {top} {chin} {w}");
        // Un simple bloc, trop étroit ou trop bas pour finir une tête, n'en a pas.
        let mut m = Mask { w: 200, h: 100, data: vec![0; 20_000] };
        (0..200 * 30).for_each(|i| m.data[200 * 70 + i] = 255);
        assert_eq!(figures(&m)[0].head, [0.0; 4]);
    }

    #[test]
    fn everybody_fits_or_the_main_one_wins() {
        let two = |a: f32, b: f32| -> Arc<[Figure]> { [at(a, 0.1, 0.1), at(b, 0.1, 0.14)].into() };
        // À deux dans une fenêtre assez large : le milieu du groupe.
        let x = |v: Vec<Option<Figure>>| v.into_iter().map(|f| f.map(|f| (f.x * 100.0).round() as i32)).collect::<Vec<_>>();
        assert_eq!(x(follow(&[two(0.3, 0.5), two(0.4, 0.6)], 0.5)), [Some(40), Some(50)]);
        // Trop loin l'un de l'autre : le plus présent.
        assert_eq!(x(follow(&[two(0.1, 0.8), two(0.1, 0.8)], 0.3)), [Some(80), Some(80)]);
        // Un passant plus gros, un instant, n'arrache pas le cadre au sujet.
        let pass: Arc<[Figure]> = [at(0.1, 0.1, 0.1), at(0.8, 0.3, 0.2)].into();
        let alone: Arc<[Figure]> = [at(0.1, 0.1, 0.1)].into();
        let none: Arc<[Figure]> = [].into();
        let all = [alone.clone(), alone.clone(), pass, none, alone.clone(), alone];
        assert_eq!(x(follow(&all, 0.3)), [Some(10), Some(10), Some(10), None, Some(10), Some(10)]);
        assert!(follow(&[], 0.3).is_empty());
    }
}
