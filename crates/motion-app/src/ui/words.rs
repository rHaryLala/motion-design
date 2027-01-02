//! La page des paroles : tout ce que dit une voix, où retirer une phrase la retire de la vidéo.

use super::captions::{clock, progress};
use crate::app::App;
use crate::hear::Speaker;
use crate::keys::say;
use crate::theme::*;
use crate::words::{Page, span};
use eframe::egui::*;
use motion_core::script::Kind;
use motion_core::{Project, Script, Source};
use std::ops::RangeInclusive;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    /// La voix montrée.
    pub of: Option<Source>,
    pub page: Option<Page>,
    /// Le projet dont cette page est tirée.
    known: Option<Project>,
    /// Du premier morceau touché au dernier, dans un sens ou dans l'autre.
    pub sel: Option<(usize, usize)>,
    /// On s'apprête à enlever les blancs d'au moins cette durée.
    pub hush: Option<f64>,
    /// Blancs qu'on a choisi de garder.
    spared: Vec<usize>,
    lay: Option<Lay>,
    passed: Option<usize>,
}

impl State {
    pub fn range(&self) -> Option<RangeInclusive<usize>> {
        self.sel.map(|(a, b)| a.min(b)..=a.max(b))
    }
}

const RED: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x5E);
const GONE: Color32 = Color32::from_rgb(0x74, 0x74, 0x7E);
const LINE_H: f32 = 25.0;
const TIME_H: f32 = 24.0;
const SIZE: f32 = 14.5;
/// Durée proposée pour les blancs à enlever.
const USUAL: f64 = 0.6;

/// Où s'écrit chaque morceau, pour une largeur de page.
struct Lay {
    of: Arc<Script>,
    width: f32,
    spots: Vec<Rect>,
    /// Premier morceau de chaque paragraphe, et hauteur où s'écrit son instant.
    heads: Vec<(usize, f32)>,
    height: f32,
}

impl Lay {
    fn new(s: &Arc<Script>, width: f32, size: &mut dyn FnMut(&str) -> f32) -> Lay {
        let gap = size("n n") - size("nn");
        let (mut spots, mut heads) = (Vec::with_capacity(s.bits.len()), vec![(0, 0.0)]);
        let (mut x, mut y, mut count) = (0.0, TIME_H, 0);
        for (i, b) in s.bits.iter().enumerate() {
            let w = (if b.kind == Kind::Word { size(&b.text) } else { size(&chip(b.kind, b.len())) + 12.0 }).min(width);
            if x > 0.0 && x + w > width {
                (x, y) = (0.0, y + LINE_H);
            }
            spots.push(Rect::from_min_size(pos2(x, y), vec2(w, LINE_H)));
            x += w + gap;
            count += 1;
            // Une respiration, ou assez de phrases : la page reprend son souffle.
            let stop = b.text.ends_with(['.', '!', '?', '…']);
            let pause = b.kind != Kind::Word && i > 0 && (b.len() > 1.0 || s.bits[i - 1].text.ends_with(['.', '!', '?', '…']) && count > 12);
            let before_blank = s.bits.get(i + 1).is_some_and(|n| n.kind != Kind::Word);
            if i + 1 < s.bits.len() && (pause || stop && count > 45 && !before_blank) {
                y += LINE_H + 6.0;
                heads.push((i + 1, y));
                (x, y, count) = (0.0, y + TIME_H, 0);
            }
        }
        Lay { of: s.clone(), width, spots, heads, height: y + LINE_H }
    }

    /// Le morceau sous ce point, ou le plus proche sur sa ligne.
    fn at(&self, p: Pos2) -> Option<usize> {
        let below = self.spots.partition_point(|r| r.bottom() <= p.y);
        let y = self.spots.get(below).or(self.spots.last())?.top();
        let from = self.spots.partition_point(|r| r.top() < y);
        let to = self.spots.partition_point(|r| r.top() <= y);
        let far = |r: &Rect| (r.left() - p.x).max(p.x - r.right()).max(0.0);
        (from..to).min_by(|a, b| far(&self.spots[*a]).total_cmp(&far(&self.spots[*b])))
    }
}

fn chip(k: Kind, long: f64) -> String {
    let s = format!("{long:.1} s").replace('.', ",");
    if k == Kind::Noise { format!("bruit {s}") } else { s }
}

impl App {
    /// Des mots sont choisis dans la page, et rien d'autre ne l'est ailleurs.
    pub fn words_held(&self) -> bool {
        let w = &self.words;
        self.library.tab == super::library::Tab::Words && !self.doc.inside() && self.doc.sel.is_none() && w.page.is_some() && (w.sel.is_some() || w.hush.is_some())
    }

    /// La page suit le montage : une coupe faite dans la timeline se voit aussi dans le texte.
    fn fresh_page(&mut self, of: Source) {
        let (p, w) = (&self.doc.project, &mut self.words);
        let same = |o: &Project| o.scenes == p.scenes && o.sounds == p.sounds && o.scripts == p.scripts;
        if w.page.as_ref().is_some_and(|g| g.of == of) && w.known.as_ref().is_some_and(same) {
            return;
        }
        w.page = Page::new(p, of);
        w.known = Some(p.clone());
        let n = w.page.as_ref().map_or(0, |g| g.times.len());
        w.sel = w.sel.filter(|s| s.0.max(s.1) < n);
    }

    /// Passages de la vidéo que la page s'apprête à retirer, pour les montrer dans la timeline.
    pub fn doomed(&self) -> Vec<[f64; 2]> {
        let w = &self.words;
        let Some(page) = w.page.as_ref().filter(|_| self.words_held()) else { return Vec::new() };
        let which = match (w.hush, w.range()) {
            (Some(least), _) => blanks(self, page, least),
            (None, Some(r)) => page.taken(r),
            _ => return Vec::new(),
        };
        self.doc.project.where_said(page.of, &page.script.spans(&which))
    }
}

fn blanks(app: &App, page: &Page, least: f64) -> Vec<usize> {
    let mut all = page.blanks(&app.doc.project, least);
    all.retain(|i| !app.words.spared.contains(i));
    all
}

fn hint(ui: &mut Ui, s: &str) {
    ui.add(Label::new(weak(say(s)).size(12.0)).wrap());
}

pub fn tab(app: &mut App, ui: &mut Ui) {
    ui.expand_to_include_x(ui.max_rect().right());
    ui.set_max_width(ui.available_width() - 6.0);
    ui.add_space(4.0);
    let voices = app.speakers();
    if voices.is_empty() {
        app.words.page = None;
        return hint(ui, "Pose une vidéo où quelqu'un parle, ou l'enregistrement d'une voix. Tout ce qui est dit s'écrira ici : efface une phrase, et elle quitte la vidéo.");
    }
    let of = app.words.of.filter(|of| voices.iter().any(|s| s.of == *of)).unwrap_or(voices[0].of);
    if voices.len() > 1 {
        choose(app, ui, &voices, of);
    }
    // Ce qu'on choisit dans la timeline prend la main.
    if app.doc.sel.is_some() {
        (app.words.sel, app.words.hush) = (None, None);
    }
    app.fresh_page(of);
    if app.listening.is_some() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        progress(app, ui, r);
    }
    let Some(page) = app.words.page.clone() else {
        if app.listening.is_none() {
            ui.add_space(4.0);
            if primary(ui, "Écrire ce qui est dit", 36.0).clicked() {
                app.write_words(of);
            }
        }
        ui.add_space(4.0);
        return hint(ui, "Hetsika écoute la voix, en français ou en anglais, sans internet, et l'écrit ici mot à mot. Ensuite, efface une phrase : l'image, le son et les sous-titres se resserrent tout seuls.");
    };
    if app.doc.project.whole_script(of).is_none() && app.listening.is_none() {
        hint(ui, "Une partie de cette voix n'a pas encore été écoutée.");
        if ui.button("Écouter la suite").clicked() {
            app.write_words(of);
        }
    }
    if app.words.hush.is_some() { silences(app, ui, &page) } else { tools(app, ui, &page) }
    ui.add_space(2.0);
    show(app, ui, &page);
}

/// Quelle voix on lit, s'il y en a plusieurs.
fn choose(app: &mut App, ui: &mut Ui, voices: &[Speaker], of: Source) {
    let name = |s: &Speaker| if s.music { format!("{} — musique ?", s.name) } else { s.name.clone() };
    let now = voices.iter().find(|s| s.of == of).map_or(String::new(), name);
    ComboBox::from_id_salt("voix des paroles").width(ui.available_width() - 8.0).truncate().selected_text(now).show_ui(ui, |ui| {
        for s in voices {
            if ui.selectable_label(s.of == of, name(s)).clicked() {
                app.words.of = Some(s.of);
                (app.words.sel, app.words.hush) = (None, None);
            }
        }
    });
}

fn tools(app: &mut App, ui: &mut Ui, page: &Page) {
    let range = app.words.range();
    let there = range.clone().map_or(Vec::new(), |r| page.taken(r));
    let gone: Vec<usize> = range.map_or(Vec::new(), |r| r.filter(|i| !page.heard(*i)).collect());
    let (mut cut, mut back) = (false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.spacing_mut().button_padding.x = 8.0;
        let b = ui.add_enabled(!there.is_empty(), Button::new("Retirer"));
        cut = b.on_hover_text(say("Ce passage quitte la vidéo, et la suite se rapproche (Suppr)")).on_disabled_hover_text("Choisis d'abord des mots : glisse dessus").clicked();
        if !gone.is_empty() {
            back = ui.button("Remettre").on_hover_text("Ce passage revient à sa place").clicked();
        }
        if ui.button("Enlever les silences…").on_hover_text("Montre d'abord ce qui va partir").clicked() {
            app.words.hush = Some(USUAL);
            (app.words.sel, app.doc.sel) = (None, None);
            app.words.spared.clear();
        }
    });
    if primary(ui, "Trouver les passages forts…", 30.0).on_hover_text("Chacun devient une vidéo verticale prête à publier").clicked() {
        super::shorts::open(app, Some(page.of), true);
    }
    super::mend::button(app, ui);
    if cut {
        app.cut_page(page, &there);
    } else if back {
        app.restore_page(page, &gone);
    }
    let less: f64 = (0..page.times.len()).filter(|i| !page.heard(*i)).map(|i| page.long(&[i])).sum();
    let s = match app.words.range() {
        Some(_) if !there.is_empty() => format!("{} choisies", span(page.long(&there))),
        _ if less > 0.05 => format!("{} retirées. Clique sur un passage barré pour le remettre.", span(less)),
        _ => "Glisse sur des mots, puis Suppr. Un double-clic prend la phrase.".into(),
    };
    still(ui, &s);
}

/// Une phrase d'aide qui garde toujours la même place : le texte ne bouge pas sous la souris quand elle change.
fn still(ui: &mut Ui, s: &str) {
    ui.scope(|ui| {
        ui.set_min_height(2.0 * ui.text_style_height(&TextStyle::Small) + 4.0);
        hint(ui, s);
    });
}

/// Avant d'enlever les silences : lesquels, et combien de temps on gagne.
fn silences(app: &mut App, ui: &mut Ui, page: &Page) {
    let mut least = app.words.hush.unwrap_or(USUAL);
    ui.horizontal(|ui| {
        ui.label("Silences de plus de");
        ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(40.0);
        let f = |v: f64, _: RangeInclusive<usize>| format!("{v:.1} s").replace('.', ",");
        ui.add(Slider::new(&mut least, 0.3..=3.0).step_by(0.1).custom_formatter(f));
    });
    app.words.hush = Some(least);
    let which = blanks(app, page, least);
    let s = match which.len() {
        0 => "Aucun silence aussi long. Un passage bruyant, une musique ou des applaudissements ne comptent pas.".into(),
        1 => format!("1 silence, en rouge : {} en moins. Clique dessus pour le garder.", span(page.long(&which))),
        n => format!("{n} silences, en rouge : {} en moins. Clique sur un silence pour le garder.", span(page.long(&which))),
    };
    still(ui, &s);
    let (mut go, mut stop) = (false, false);
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.scope(|ui| {
            ui.set_max_width(w - 90.0);
            ui.add_enabled_ui(!which.is_empty(), |ui| go = primary(ui, "Enlever", 30.0).clicked());
        });
        stop = ui.add(Button::new("Annuler").min_size(vec2(76.0, 30.0))).clicked();
    });
    if go {
        app.cut_page(page, &which);
    } else if stop {
        app.words.hush = None;
    }
}

fn show(app: &mut App, ui: &mut Ui, page: &Page) {
    let font = FontId::proportional(SIZE);
    let width = (ui.available_width() - 16.0).max(80.0);
    let fits = |l: &Lay| Arc::ptr_eq(&l.of, &page.script) && l.width == width;
    if !app.words.lay.as_ref().is_some_and(fits) {
        let p = ui.painter().clone();
        app.words.lay = Some(Lay::new(&page.script, width, &mut |s| p.layout_no_wrap(s.into(), font.clone(), TEXT).size().x));
    }
    let lay = app.words.lay.take().unwrap();
    let doomed = app.words.hush.map_or(Vec::new(), |least| blanks(app, page, least));
    let now = page.times.iter().enumerate().filter(|(_, t)| t.is_some_and(|t| t <= app.time + 1e-3)).max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).map(|x| x.0);
    let follow = app.reading() && now != app.words.passed;
    app.words.passed = now;
    ScrollArea::vertical().id_salt("page des paroles").auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        ui.set_width(width + 4.0);
        let (area, resp) = ui.allocate_exact_size(vec2(width, lay.height + 40.0), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Paroles"));
        let off = area.min.to_vec2();
        if let Some(i) = now.filter(|_| follow) {
            let r = lay.spots[i].translate(off);
            if !ui.clip_rect().shrink(30.0).contains_rect(r) {
                ui.scroll_to_rect(r.expand2(vec2(0.0, 80.0)), Some(Align::Center));
            }
        }
        let over = resp.hover_pos().and_then(|m| lay.at(m - off).filter(|i| lay.spots[*i].translate(off).expand2(vec2(3.0, 0.0)).contains(m)));
        // Tout le passage barré réagit d'un bloc.
        let lit = over.filter(|i| !page.heard(*i) && app.words.sel.is_none_or(|s| s.0 == s.1)).map(|i| page.gap(i));
        let p = ui.painter().clone();
        for (i, y) in lay.heads.iter().filter(|h| h.1 + TIME_H > view.top() && h.1 < view.bottom()) {
            let first = page.times[*i..].iter().flatten().next();
            let s = first.map_or("—".into(), |t| clock(*t));
            p.text(pos2(off.x, off.y + y + TIME_H - 9.0), Align2::LEFT_CENTER, s, FontId::proportional(11.0), WEAK);
        }
        let sel = app.words.range();
        let from = lay.spots.partition_point(|r| r.bottom() < view.top());
        for (i, spot) in lay.spots.iter().enumerate().skip(from).take_while(|(_, r)| r.top() < view.bottom()) {
            let r = spot.translate(off);
            let b = &page.script.bits[i];
            let (heard, on) = (page.heard(i), sel.as_ref().is_some_and(|s| s.contains(&i)));
            let red = doomed.contains(&i);
            // Un fond continu, d'un mot à l'autre d'une même ligne.
            let joined = |other: &dyn Fn(usize) -> bool| lay.spots.get(i + 1).is_some_and(|n| n.top() == spot.top() && other(i + 1)).then(|| lay.spots[i + 1].left() + off.x);
            let band = |right: Option<f32>, c: Color32| _ = p.rect_filled(Rect::from_min_max(r.left_top() + vec2(-2.0, 1.0), pos2(right.map_or(r.right() + 2.0, |x| x - 2.0), r.bottom() - 1.0)), if right.is_some() { 0 } else { 3 }, c);
            if on {
                band(joined(&|k| sel.as_ref().is_some_and(|s| s.contains(&k))), Color32::from_rgb(0x4A, 0x50, 0x22));
            } else if lit.as_ref().is_some_and(|l| l.contains(&i)) {
                band(joined(&|k| lit.as_ref().is_some_and(|l| l.contains(&k))), HOVER);
            } else if now == Some(i) && b.kind == Kind::Word {
                band(None, Color32::from_rgb(0x3A, 0x3A, 0x44));
            }
            let c = match () {
                _ if red => RED,
                _ if !heard => GONE,
                _ if now == Some(i) => LIME,
                _ if b.kind == Kind::Word => TEXT,
                _ => WEAK,
            };
            if b.kind == Kind::Word {
                p.text(r.left_center(), Align2::LEFT_CENTER, &b.text, font.clone(), c);
            } else {
                let q = r.shrink2(vec2(0.0, 4.0));
                if red {
                    p.rect_filled(q, 8, RED.gamma_multiply(0.22));
                }
                p.rect_stroke(q, 8, Stroke::new(1.0, if red { RED } else if over == Some(i) { WEAK } else { LINE }), StrokeKind::Inside);
                p.text(q.center(), Align2::CENTER_CENTER, chip(b.kind, b.len()), FontId::proportional(SIZE - 2.5), c);
            }
            if !heard {
                let right = joined(&|k| !page.heard(k)).unwrap_or(r.right());
                p.hline(Rangef::new(r.left(), right), r.center().y + 1.0, Stroke::new(1.2, GONE));
            }
        }
        touch(app, ui, page, &lay, &resp, off, over);
        let tip = over.and_then(|i| match page.script.bits[i].kind {
            _ if lit.is_some() => Some("Clique pour remettre ce passage"),
            Kind::Hush if doomed.contains(&i) => Some("Clique pour garder ce silence"),
            Kind::Hush => Some("Un silence"),
            Kind::Noise => Some("On entend quelque chose ici, mais aucun mot n'a été reconnu"),
            Kind::Word => None,
        });
        if over.is_some() {
            ui.ctx().set_cursor_icon(if lit.is_some() || !doomed.is_empty() { CursorIcon::PointingHand } else { CursorIcon::Text });
        }
        if let Some(t) = tip.filter(|_| !resp.dragged()) {
            resp.on_hover_text_at_pointer(t);
        }
    });
    app.words.lay = Some(lay);
}

/// Les gestes : glisser choisit, un clic y va, un double-clic prend la phrase, un clic sur du barré le remet.
fn touch(app: &mut App, ui: &Ui, page: &Page, lay: &Lay, resp: &Response, off: Vec2, over: Option<usize>) {
    if let Some(least) = app.words.hush {
        if let Some(i) = over.filter(|_| resp.clicked()) {
            let spared = &mut app.words.spared;
            if let Some(k) = spared.iter().position(|s| *s == i) {
                spared.remove(k);
            } else if blanks(app, page, least).contains(&i) {
                app.words.spared.push(i);
            } else if let Some(t) = page.times[i] {
                app.seek(t);
            }
        }
        return;
    }
    if resp.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin()).and_then(|m| lay.at(m - off));
        app.words.sel = from.map(|i| (i, i));
        app.doc.sel = None;
    }
    if resp.dragged()
        && let (Some(m), Some(s)) = (resp.interact_pointer_pos(), &mut app.words.sel)
    {
        s.1 = lay.at(m - off).unwrap_or(s.1);
        // Au bord de la page, elle défile.
        let clip = ui.clip_rect();
        let push = (clip.top() + 24.0 - m.y).max(0.0) - (m.y - clip.bottom() + 24.0).max(0.0);
        if push != 0.0 {
            ui.scroll_with_delta(vec2(0.0, push * 0.4));
            ui.ctx().request_repaint();
        }
    }
    if resp.double_clicked() {
        app.words.sel = over.map(|i| page.sentence(i)).map(|r| (*r.start(), *r.end()));
    } else if resp.clicked() {
        app.doc.sel = None;
        let Some(i) = over else { return app.words.sel = None };
        if let Some(s) = app.words.sel.filter(|_| ui.input(|i| i.modifiers.shift)) {
            app.words.sel = Some((s.0, i));
        } else if let Some(t) = page.times[i] {
            app.words.sel = Some((i, i));
            app.seek(t + app.frame_len());
        } else {
            app.restore_page(page, &page.gap(i).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::script::Bit;

    #[test]
    fn words_wrap_in_paragraphs_and_are_found_under_the_pointer() {
        let word = |i: usize| {
            let (kind, text) = if i % 20 == 19 { (Kind::Hush, "") } else { (Kind::Word, if i % 20 == 18 { "fin." } else { "mot" }) };
            let from = i as f64;
            Bit { kind, text: text.into(), from, to: from + 1.0 + 1e-3, said: [from, from + 1.0] }
        };
        let s = Arc::new(Script { span: [0.0, 100.0], bits: (0..100).map(word).collect() });
        let l = Lay::new(&s, 200.0, &mut |s| s.len() as f32 * 8.0);
        assert_eq!((l.spots.len(), l.heads.len()), (100, 5));
        assert!(l.spots.iter().all(|r| r.right() <= 200.0) && l.spots.windows(2).all(|w| w[0].top() <= w[1].top()));
        for i in [0, 7, 19, 20, 63, 99] {
            assert_eq!(l.at(l.spots[i].center()), Some(i));
        }
        // Dans la marge, le dernier de la ligne ; sous la page, le dernier de tous.
        assert_eq!((l.at(pos2(900.0, 5000.0)), l.at(pos2(-5.0, 0.0))), (Some(99), Some(0)));
        assert!(Lay::new(&Arc::new(Script::default()), 200.0, &mut |_| 8.0).at(pos2(0.0, 0.0)).is_none());
    }
}
