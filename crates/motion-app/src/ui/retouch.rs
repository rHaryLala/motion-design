//! Retoucher la découpe d'une photo ou d'une vidéo au pinceau, ou en effacer quelque chose, dans une grande fenêtre.

use super::reel::{self, Ready, Reel};
use super::rub::{self, Rub};
use crate::app::{App, Dialog, light_dir};
use crate::keys::say;
use crate::theme::*;
use eframe::egui::*;
use motion_core::cut::{self, Paint, When};
use motion_core::tiny_skia::Pixmap;
use motion_core::{Asset, Touch, vec2 as v2};

/// Plus grand côté de l'image de travail.
pub const SIDE: u32 = 1800;

pub struct State {
    layer: u64,
    /// Correction de l'étalonnage dont on peint la zone, plutôt que la découpe du calque.
    step: Option<usize>,
    /// Photo à la taille de travail, et sa découpe avant le pinceau.
    pub photo: Pixmap,
    pub bare: Pixmap,
    paint: Paint,
    pub touches: Vec<Touch>,
    /// Change avec les traits.
    pub rev: u64,
    pub past: Vec<Vec<Touch>>,
    pub future: Vec<Vec<Touch>>,
    pub stroke: Option<Touch>,
    keep: bool,
    /// Largeur du pinceau, en part du plus grand côté.
    size: f32,
    zoom: f32,
    pan: Vec2,
    ghost: Option<TextureHandle>,
    shown: Option<TextureHandle>,
    /// La photo, ou seulement sa découpe, a changé depuis le dernier affichage.
    fresh: bool,
    pub stale: bool,
    /// Pour une vidéo : ses images et le temps.
    pub reel: Option<Reel>,
    /// Quand le pinceau efface de l'image au lieu de retoucher sa découpe.
    pub rub: Option<Rub>,
}

impl State {
    /// Rien si le calque n'est pas une image découpée, prête à être retouchée.
    pub fn new(app: &App, layer: u64) -> Option<State> {
        let c = app.doc.picture(layer).map(|x| x.1).or(app.doc.footage(layer).map(|x| x.1))?.clone();
        State::cutting(app, layer, &c)
    }

    /// Pour peindre où agit une correction de l'étalonnage.
    pub fn zone(app: &App, layer: u64, step: usize) -> Result<State, &'static str> {
        const LATE: &str = "Le sujet n'est pas encore trouvé : attends un instant";
        let g = app.doc.grade_of(layer);
        let c = g.steps.get(step).and_then(|s| s.zone.who.as_ref()).ok_or("Cette correction agit partout")?;
        if app.doc.footage(layer).is_some_and(|f| f.0.is_lost()) {
            return Err("Retrouve d'abord le fichier de cette vidéo, dans le montage");
        }
        let mut s = State::cutting(app, layer, c).ok_or(LATE)?;
        s.step = Some(step);
        Ok(s)
    }

    fn cutting(app: &App, layer: u64, c: &motion_core::Cut) -> Option<State> {
        if let Some((v, _, passage)) = app.doc.footage(layer) {
            let t = app.doc.footage_at(layer, app.time)?;
            if c.mode == motion_core::CutMode::Keep {
                return None;
            }
            let (reel, r) = Reel::new(v, Some(c), passage, t, &light_dir(), &app.ctx)?;
            let mut s = State::of(layer, r.photo, r.bare);
            (s.paint, s.touches, s.reel) = (r.paint, c.touches.clone(), Some(reel));
            return Some(s);
        }
        let (a, _) = app.doc.picture(layer)?;
        let mask = match c.mode {
            motion_core::CutMode::Keep => return None,
            motion_core::CutMode::Key | motion_core::CutMode::Paint | motion_core::CutMode::Sky => None,
            motion_core::CutMode::Auto => Some(a.mask_ready()?),
        };
        let photo = small(a);
        let mut s = State::of(layer, photo.clone(), cut::bare(&photo, mask, c));
        s.set(c.touches.clone());
        Some(s)
    }

    /// Pour effacer quelque chose d'une photo ou d'une vidéo.
    pub fn erasing(app: &App, layer: u64) -> Result<State, &'static str> {
        const NONE: &str = "Cet effet s'applique à une photo ou à une vidéo";
        let doc = &app.doc;
        if doc.scene().layer(layer).ok_or(NONE)?.locked {
            return Err("Ce calque est verrouillé");
        }
        let was = doc.wipe_of(layer);
        let mut s = match doc.footage(layer) {
            Some((v, ..)) if v.is_lost() => return Err("Retrouve d'abord le fichier de cette vidéo, à droite"),
            Some((v, _, passage)) => {
                let t = doc.footage_at(layer, app.time).ok_or(NONE)?;
                let (reel, r) = Reel::new(v, None, passage, t, &light_dir(), &app.ctx).ok_or("Cette vidéo ne se lit pas")?;
                State { reel: Some(reel), rub: Some(Rub::new(None, was)), ..State::of(layer, r.photo, r.bare) }
            }
            None => {
                let a = doc.picture(layer).ok_or(NONE)?.0;
                let photo = small(a);
                State { rub: Some(Rub::new(Some(a.clone()), was)), ..State::of(layer, photo.clone(), photo) }
            }
        };
        (s.keep, s.size) = (false, 0.08);
        s.touches = was.map_or_else(Vec::new, |w| w.touches.clone());
        Ok(s)
    }

    pub fn of(layer: u64, photo: Pixmap, bare: Pixmap) -> State {
        State {
            layer,
            step: None,
            paint: Paint::new(photo.width() as usize, photo.height() as usize),
            photo,
            bare,
            touches: Vec::new(),
            rev: 0,
            past: Vec::new(),
            future: Vec::new(),
            stroke: None,
            keep: true,
            size: 0.06,
            zoom: 1.0,
            pan: Vec2::ZERO,
            ghost: None,
            shown: None,
            fresh: true,
            stale: true,
            reel: None,
            rub: None,
        }
    }

    pub fn set(&mut self, touches: Vec<Touch>) {
        self.touches = touches;
        self.rev += 1;
        self.lay();
    }

    /// Repose tous les traits sur l'image affichée.
    fn lay(&mut self) {
        if let Some(r) = &mut self.rub {
            return r.changed();
        }
        self.paint = Paint::new(self.photo.width() as usize, self.photo.height() as usize);
        match &self.reel {
            None => self.touches.iter().for_each(|t| self.paint.touch(t)),
            Some(f) => _ = f.video.lay(&mut self.paint, &self.touches, f.time()),
        }
        self.stale = true;
    }

    /// Une autre image de la vidéo est prête.
    pub fn receive(&mut self) {
        let painting = self.stroke.is_some();
        let Some(r) = self.reel.as_mut().and_then(|f| f.receive(painting)) else { return };
        let Ready { photo, bare, paint, rev, whole, veil, .. } = r;
        (self.photo, self.bare, self.paint) = (photo, bare, paint);
        (self.fresh, self.stale) = (true, true);
        if let Some(r) = &mut self.rub {
            // Un résultat plus ancien que ce qu'on montre peut encore arriver.
            (r.whole, r.veil, r.fresh) = (whole, veil, true);
            return;
        }
        if rev != self.rev {
            // Demandée avant le dernier trait.
            self.lay();
        }
    }

    pub fn change(&mut self, touches: Vec<Touch>) {
        self.past.push(self.touches.clone());
        self.future.clear();
        self.set(touches);
    }

    pub fn undo(&mut self) {
        if let Some(t) = self.past.pop() {
            self.future.push(self.touches.clone());
            self.set(t);
        }
    }

    pub fn redo(&mut self) {
        if let Some(t) = self.future.pop() {
            self.past.push(self.touches.clone());
            self.set(t);
        }
    }

    /// Pose un point du trait en cours. `p` : place dans la photo, de 0 à 1.
    pub fn draw(&mut self, keep: bool, p: Vec2) {
        let size = self.size;
        if let Some(f) = self.reel.as_mut().filter(|_| self.stroke.is_none()) {
            f.stop();
        }
        let when = self.reel.as_ref().map(|f| When::new(f.time()));
        let t = self.stroke.get_or_insert_with(|| Touch { keep, size, points: Vec::new(), when });
        let (w, h) = (self.photo.width() as f32, self.photo.height() as f32);
        let long = w.max(h);
        // Des points trop serrés n'ajoutent rien au trait.
        let far = |q: &motion_core::Vec2| ((p.x - q.x) * w).hypot((p.y - q.y) * h) > (size * long * 0.06).max(1.0);
        if t.points.last().is_none_or(far) {
            let round = |v: f32| (v * 1e4).round() / 1e4;
            t.points.push(v2(round(p.x), round(p.y)));
            match &mut self.rub {
                Some(r) => r.fresh = true,
                None => self.stale = true,
            }
        }
    }

    /// Fin du geste : le trait est posé.
    pub fn release(&mut self) {
        if let Some(t) = self.stroke.take() {
            self.past.push(self.touches.clone());
            self.future.clear();
            self.rev += 1;
            if let Some(r) = &mut self.rub {
                r.changed();
            } else {
                self.paint.touch(&t);
                self.stale = true;
            }
            self.touches.push(t);
        }
    }

    pub fn picture(&self) -> Pixmap {
        if let Some(r) = &self.rub {
            return if r.zone { self.photo.clone() } else { self.bare.clone() };
        }
        let mut out = self.bare.clone();
        match &self.stroke {
            None => self.paint.over(&mut out, &self.photo),
            Some(t) => {
                let mut live = self.paint.clone();
                live.touch(t);
                live.over(&mut out, &self.photo);
            }
        }
        out
    }

    fn textures(&mut self, ctx: &Context) -> (TextureId, TextureId) {
        let image = |p: &Pixmap| {
            ColorImage::from_rgba_premultiplied([p.width() as usize, p.height() as usize], p.data())
        };
        if std::mem::take(&mut self.fresh) || self.ghost.is_none() {
            let img = image(&self.photo);
            match &mut self.ghost {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.ghost = Some(ctx.load_texture("retouche-photo", img, TextureOptions::LINEAR)),
            }
        }
        if std::mem::take(&mut self.stale) || self.shown.is_none() {
            let img = image(&self.picture());
            match &mut self.shown {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.shown = Some(ctx.load_texture("retouche-decoupe", img, TextureOptions::LINEAR)),
            }
        }
        (self.ghost.as_ref().unwrap().id(), self.shown.as_ref().unwrap().id())
    }
}

/// La photo à la taille de travail.
fn small(a: &Asset) -> Pixmap {
    let mut k = 1;
    while a.image.width().max(a.image.height()) / k > SIDE {
        k *= 2;
    }
    a.level(1.0 / k as f32).clone()
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut s) = app.retouch.take() else {
        app.dialog = Dialog::None;
        return;
    };
    let rev = s.rev;
    s.receive();
    let film = if s.reel.is_some() { reel::HEIGHT } else { 0.0 };
    let screen = ctx.content_rect().size();
    let done = Modal::new(Id::unique("retouche")).frame(modal().inner_margin(Margin::same(16))).show(ctx, |ui| {
        ui.set_width((screen.x - 90.0).clamp(500.0, 1500.0));
        let done = tools(ui, &mut s);
        reel::keys(ui.ctx(), &mut s);
        reel::run(ui.ctx(), &mut s);
        rub::attend(ui.ctx(), &mut s);
        let more = if s.rub.is_some() { 34.0 } else { 0.0 };
        rub::settings(ui, &mut s);
        ui.add_space(4.0);
        let size = vec2(ui.available_width(), (screen.y - 190.0 - film - more).max(200.0));
        canvas(ui, &mut s, size);
        if s.reel.is_some() {
            ui.add_space(8.0);
            reel::show(app, ui, &mut s);
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let tip = "Clic droit : l'inverse  •  Molette : zoomer  •  Maj+molette : taille du pinceau  •  Espace tenu : déplacer la vue";
            ui.label(weak(tip).size(12.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if s.rub.is_some() { rub::status(ui, &s) } else { reel::status(ui, &s) });
        });
        done
    });
    if rev != s.rev {
        match s.wipe() {
            _ if s.step.is_some() => app.doc.set_zone_touches(s.layer, s.step.unwrap(), s.touches.clone()),
            Some(w) => app.doc.set_wipe(s.layer, w),
            None => app.doc.set_touches(s.layer, s.touches.clone()),
        }
    }
    if done.inner {
        app.dialog = Dialog::None;
    } else {
        app.retouch = Some(s);
    }
}

/// Barre d'outils. Renvoie vrai quand on a fini.
fn tools(ui: &mut Ui, s: &mut State) -> bool {
    let ctrl = Modifiers::COMMAND;
    let hit = |ui: &Ui, m, k| ui.input_mut(|i| i.consume_key(m, k));
    let redo = hit(ui, ctrl | Modifiers::SHIFT, Key::Z) || hit(ui, ctrl, Key::Y);
    let undo = hit(ui, ctrl, Key::Z);
    let mut done = hit(ui, Modifiers::NONE, Key::Escape);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let rub = s.rub.is_some();
        ui.label(strong(if rub { "Effacer au pinceau" } else if s.step.is_some() { "Peindre la zone" } else { "Retoucher la découpe" }, 17.0));
        ui.add_space(8.0);
        ui.scope(|ui| {
            ui.set_max_width(190.0);
            segmented(ui, &mut s.keep, if rub { &[(false, "Effacer"), (true, "Protéger")] } else { &[(true, "Garder"), (false, "Effacer")] });
        });
        ui.label("Pinceau");
        ui.spacing_mut().slider_width = 130.0;
        let slider = Slider::new(&mut s.size, 0.005..=0.4).logarithmic(true).show_value(false);
        ui.add(slider).widget_info(|| WidgetInfo::slider(true, 0.0, "Pinceau"));
        ui.spacing_mut().item_spacing.x = 4.0;
        let can = !s.past.is_empty();
        if ui.add_enabled_ui(can, |ui| icon_button(ui, Icon::Undo, &say("Annuler (Ctrl+Z)"))).inner.clicked() || undo {
            s.undo();
        }
        let can = !s.future.is_empty();
        if ui.add_enabled_ui(can, |ui| icon_button(ui, Icon::Redo, &say("Rétablir (Ctrl+Y)"))).inner.clicked() || redo {
            s.redo();
        }
        let all = Button::new("Tout recommencer");
        let tip = "Retire tous les coups de pinceau";
        if ui.add_enabled(!s.touches.is_empty(), all).on_hover_text(tip).clicked() {
            s.change(Vec::new());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| done |= primary(ui, "Terminé", 30.0).clicked());
    });
    done
}

fn canvas(ui: &mut Ui, s: &mut State, size: Vec2) {
    let (area, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let p = ui.painter_at(area);
    let photo = vec2(s.photo.width() as f32, s.photo.height() as f32);
    let base = ((area.width() - 24.0) / photo.x).min((area.height() - 24.0) / photo.y);
    let mouse = ui.ctx().pointer_latest_pos().filter(|m| area.contains(*m));

    if let Some(m) = mouse {
        let (scroll, pinch, shift) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.shift));
        // Avec Maj, le système tourne la molette de côté.
        let turn = scroll.x + scroll.y;
        if shift && turn != 0.0 {
            s.size = (s.size * (turn / 260.0).exp()).clamp(0.005, 0.4);
        } else if turn != 0.0 || pinch != 1.0 {
            let old = s.zoom;
            s.zoom = (old * pinch * (scroll.y / 260.0).exp()).clamp(1.0, 12.0);
            s.pan += (m - area.center() - s.pan) * (1.0 - s.zoom / old);
        }
    }
    let space = ui.input(|i| i.key_down(Key::Space));
    let moving = resp.dragged_by(PointerButton::Middle) || (space && resp.dragged_by(PointerButton::Primary));
    if moving && s.stroke.is_none() {
        s.pan += resp.drag_delta();
    }
    let k = base * s.zoom;
    let limit = ((photo * k - area.size()) / 2.0 + Vec2::splat(12.0)).max(Vec2::ZERO);
    s.pan = s.pan.min(limit).max(-limit);
    let img = Rect::from_center_size(area.center() + s.pan, photo * k);
    let place = |m: Pos2| ((m - img.min) / img.size()).clamp(Vec2::splat(-0.5), Vec2::splat(1.5));

    // Le trait suit tous les passages de la souris, même entre deux images.
    let (left, right) = ui.input(|i| (i.pointer.primary_down(), i.pointer.secondary_down()));
    if resp.is_pointer_button_down_on() && !space && (left || right) {
        let start = s.stroke.is_none().then(|| ui.input(|i| i.pointer.press_origin())).flatten();
        let keep = s.keep != right;
        let path = ui.input(|i| {
            let moves = i.events.iter().filter_map(|e| if let Event::PointerMoved(q) = e { Some(*q) } else { None });
            start.into_iter().chain(moves).collect::<Vec<_>>()
        });
        path.into_iter().for_each(|m| s.draw(keep, place(m)));
    } else {
        s.release();
    }

    p.rect_filled(area, 8, Color32::from_rgb(0x12, 0x12, 0x16));
    let (ghost, shown) = s.textures(ui.ctx());
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    // Ce qui est retiré reste visible, très atténué : on voit où peindre.
    if s.rub.is_none() {
        p.image(ghost, img, uv, Color32::from_white_alpha(58));
    }
    p.image(shown, img, uv, Color32::WHITE);
    s.tints(ui.ctx()).into_iter().for_each(|t| _ = p.image(t, img, uv, Color32::WHITE));
    let size = (s.photo.width(), s.photo.height());
    if let Some(glow) = s.reel.as_mut().and_then(|f| f.glow(ui.ctx(), &s.touches, s.rev, size)) {
        p.image(glow, img, uv, Color32::WHITE);
    }
    p.rect_stroke(img, 0, Stroke::new(1.0, LINE), StrokeKind::Outside);

    if let Some(m) = mouse {
        if space || moving {
            ui.ctx().set_cursor_icon(if moving { CursorIcon::Grabbing } else { CursorIcon::Grab });
            return;
        }
        ui.ctx().set_cursor_icon(CursorIcon::None);
        let keep = s.stroke.as_ref().map_or(s.keep != right, |t| t.keep);
        let r = (s.size * photo.max_elem() * k / 2.0).max(1.5);
        p.circle_stroke(m, r + 1.0, Stroke::new(3.0, Color32::from_black_alpha(120)));
        p.circle_stroke(m, r, Stroke::new(1.6, if keep { LIME } else { REC }));
        // Un + ou un − au centre rappelle ce que fait le pinceau.
        let c = Stroke::new(1.6, if keep { LIME } else { REC });
        p.line_segment([m - vec2(4.0, 0.0), m + vec2(4.0, 0.0)], c);
        if keep {
            p.line_segment([m - vec2(0.0, 4.0), m + vec2(0.0, 4.0)], c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion_core::{Color, Cut, CutMode};

    /// Une image à moitié rouge, dont le rouge est retiré.
    fn state() -> State {
        let mut photo = Pixmap::new(200, 100).unwrap();
        for (i, d) in photo.data_mut().chunks_exact_mut(4).enumerate() {
            d.copy_from_slice(if i % 200 < 100 { &[200, 30, 30, 255] } else { &[20, 40, 220, 255] });
        }
        let c = Cut { mode: CutMode::Key, key: Color::hex(0xC81E1E), ..Cut::default() };
        let bare = cut::bare(&photo, None, &c);
        State { size: 0.1, ..State::of(1, photo, bare) }
    }

    #[test]
    fn a_stroke_shows_at_once_and_can_be_undone() {
        let mut s = state();
        let at = |s: &State, x: u32| s.picture().pixel(x, 50).unwrap().alpha();
        assert_eq!((at(&s, 40), at(&s, 150)), (0, 255));
        s.draw(true, vec2(0.2, 0.5));
        assert_eq!(at(&s, 40), 255, "visible pendant le geste");
        s.release();
        s.draw(false, vec2(0.7, 0.5));
        s.draw(false, vec2(0.8, 0.5));
        s.release();
        assert_eq!((at(&s, 40), at(&s, 150), at(&s, 190), s.touches.len()), (255, 0, 255, 2));
        s.undo();
        assert_eq!((at(&s, 40), at(&s, 150)), (255, 255));
        s.redo();
        assert_eq!(at(&s, 150), 0);
        s.change(Vec::new());
        assert_eq!((at(&s, 40), at(&s, 150), s.touches.len()), (0, 255, 0));
        s.undo();
        assert_eq!((at(&s, 40), s.touches.len()), (255, 2));
        // Relâcher sans avoir peint n'ajoute rien.
        s.release();
        assert_eq!(s.past.len(), 2);
    }

    #[test]
    fn close_points_are_dropped() {
        let mut s = state();
        (0..500).for_each(|i| s.draw(true, vec2(0.1 + i as f32 * 0.001, 0.5)));
        let n = s.stroke.as_ref().unwrap().points.len();
        assert!(n > 20 && n < 90, "{n}");
    }
}
