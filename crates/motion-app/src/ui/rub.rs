//! La fenêtre du pinceau quand on efface : ce qui est demandé, ce qui est prêt, et ce qu'on en montre.

use super::reel;
use super::retouch::State;
use crate::theme::*;
use eframe::egui::*;
use motion_core::cut::{self, Mask, Paint};
use motion_core::tiny_skia::Pixmap;
use motion_core::video::For;
use motion_core::{Asset, Touch, Wipe, WipeKind};
use std::sync::Arc;

/// Le calcul part quand on n'a plus peint depuis ce temps : il recommence à chaque trait.
const PAUSE: f64 = 0.7;
/// Les couleurs posées sur l'image se contentent de moins de points.
const COARSE: u32 = 3;

pub struct Rub {
    /// La photo d'origine. Rien pour une vidéo.
    photo: Option<Arc<Asset>>,
    pub still: bool,
    pub kind: WipeKind,
    /// Voir ce que couvrent les taches, plutôt que le résultat.
    pub zone: bool,
    /// Heure du dernier changement.
    since: Option<f64>,
    /// Ce qui a été demandé, et le dernier réglage dont on a le résultat.
    sent: Option<Wipe>,
    pub best: Option<Wipe>,
    /// Vrai si l'image affichée montre tout ce que `best` efface, et ce qu'il y couvre.
    pub whole: bool,
    pub veil: Option<[Mask; 2]>,
    /// Les traits, puis les taches suivies, en couleurs.
    tints: [Option<TextureHandle>; 2],
    pub fresh: bool,
}

impl Rub {
    pub fn new(photo: Option<Arc<Asset>>, was: Option<&Wipe>) -> Rub {
        let (still, kind) = was.map_or_else(Default::default, |w| (w.still, w.kind));
        Rub { photo, still, kind, zone: false, since: Some(f64::MIN), sent: None, best: None, whole: true, veil: None, tints: [None, None], fresh: true }
    }

    /// Les traits ou leurs réglages ont changé.
    pub fn changed(&mut self) {
        (self.since, self.fresh) = (None, true);
    }
}

fn wipe(s: &State) -> Option<Wipe> {
    s.rub.as_ref().map(|r| Wipe { touches: s.touches.clone(), still: r.still, kind: r.kind })
}

impl State {
    /// Ce qu'on efface, tel que réglé dans la fenêtre. Rien si elle sert à découper.
    pub fn wipe(&self) -> Option<Wipe> {
        wipe(self)
    }

    /// Traits à montrer sur l'image affichée, et s'il faut aussi montrer les taches suivies.
    fn marked(&self) -> (Vec<&Touch>, bool) {
        let Some(r) = &self.rub else { return Default::default() };
        let now = r.best.is_some() && r.best == self.wipe();
        let see = r.zone || !r.whole;
        if now && see && r.veil.is_some() {
            return (Vec::new(), true);
        }
        // Un trait dont on voit déjà le résultat ne se montre plus.
        let done: &[Touch] = if see { &[] } else { r.best.as_ref().map_or(&[], |w| &w.touches) };
        let here = |t: &&Touch| self.reel.as_ref().is_none_or(|f| f.painted_here(t)) && !done.contains(t);
        (self.touches.iter().filter(here).collect(), false)
    }

    /// Couleurs à poser sur l'image : rouge où l'on efface, vert où l'on protège.
    pub fn tints(&mut self, ctx: &Context) -> Vec<TextureId> {
        let (list, tracked) = self.marked();
        let live = self.stroke.as_ref();
        let show = [!list.is_empty() || live.is_some(), tracked];
        if self.rub.as_ref().is_some_and(|r| r.fresh) {
            let of = |c: Color32| motion_core::Color { r: c.r(), g: c.g(), b: c.b(), a: 255 };
            let image = |p: Pixmap| ColorImage::from_rgba_premultiplied([p.width() as usize, p.height() as usize], p.data());
            let strokes = show[0].then(|| {
                let mut paint = Paint::new((self.photo.width() / COARSE).max(1) as usize, (self.photo.height() / COARSE).max(1) as usize);
                list.into_iter().chain(live).for_each(|t| paint.touch(t));
                image(paint.stain(of(REC), of(LIME), 0.5))
            });
            let Some(r) = &mut self.rub else { return Vec::new() };
            let veil = r.veil.as_ref().filter(|_| show[1]).map(|v| image(cut::veil(v, of(REC), of(LIME), 0.5)));
            for (t, img) in r.tints.iter_mut().zip([strokes, veil]) {
                if let Some(img) = img {
                    match t {
                        Some(t) => t.set(img, TextureOptions::LINEAR),
                        None => *t = Some(ctx.load_texture("effacer", img, TextureOptions::LINEAR)),
                    }
                }
            }
            r.fresh = false;
        }
        let all = self.rub.iter().flat_map(|r| r.tints.iter().zip(show));
        all.filter(|t| t.1).filter_map(|t| t.0.as_ref().map(TextureHandle::id)).collect()
    }

    /// Pourquoi rien ne s'efface.
    fn fault(&self) -> Option<String> {
        let w = self.wipe().filter(|w| !w.is_idle())?;
        match (&self.reel, &self.rub.as_ref()?.photo) {
            (Some(f), _) => f.video.wipe_error(),
            (None, Some(a)) => a.wipe_error(&w),
            _ => None,
        }
    }
}

/// Demande ce qui manque, et montre le résultat dès qu'il est prêt.
pub fn attend(ctx: &Context, s: &mut State) {
    let Some(w) = s.wipe() else { return };
    let (clock, down) = ctx.input(|i| (i.time, i.pointer.any_down()));
    let Some(r) = &mut s.rub else { return };
    if w.is_idle() {
        // Plus rien à effacer : l'image revient telle qu'elle était.
        if r.sent.take().is_some() || r.best.is_some() {
            (r.best, r.veil, r.whole, r.fresh) = (None, None, true, true);
            s.bare = s.photo.clone();
            s.stale = true;
            s.reel.iter().for_each(|f| f.video.find_wipes(For::Preview, Vec::new(), None, None));
        }
        return;
    }
    if r.sent.as_ref() != Some(&w) {
        let from = *r.since.get_or_insert(clock);
        if down || s.stroke.is_some() || clock < from + PAUSE {
            if down {
                r.since = None;
            }
            ctx.request_repaint_after_secs(0.1);
            return;
        }
        match (&s.reel, &r.photo) {
            (Some(f), _) => f.erase(&w),
            (None, Some(a)) => a.seek_wipe(&w),
            _ => {}
        }
        r.sent = Some(w.clone());
    }
    let now = r.best.as_ref() == Some(&w);
    if now && r.whole {
        return;
    }
    match (&s.reel, &r.photo) {
        (Some(f), _) => {
            if f.video.is_wiped(&w, f.time()) && f.video.wipe_error().is_none() && s.stroke.is_none() {
                // Le résultat arrive par le même chemin que les images.
                if !now {
                    (r.best, r.whole, r.fresh) = (Some(w), false, true);
                    reel::again(ctx, s);
                } else if f.waited(clock) {
                    reel::again(ctx, s);
                }
            }
        }
        (None, Some(a)) => {
            if let Some(a) = a.wiped(&w) {
                s.bare = a.level(s.photo.width() as f32 / a.image.width() as f32).clone();
                (r.best, r.whole, r.fresh) = (Some(w), true, true);
                s.stale = true;
            }
        }
        _ => {}
    }
    ctx.request_repaint_after_secs(0.12);
}

/// Réglages de ce qu'on efface, sous les outils du pinceau.
pub fn settings(ui: &mut Ui, s: &mut State) {
    let film = s.reel.is_some();
    let empty = s.touches.is_empty();
    let Some(r) = &mut s.rub else { return };
    let mut hit = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if film {
            ui.label("C'est");
            ui.scope(|ui| {
                ui.set_max_width(270.0);
                hit |= segmented(ui, &mut r.kind, &[(WipeKind::Auto, "À deviner"), (WipeKind::Shade, "Une ombre"), (WipeKind::Thing, "Un objet")]);
            });
            ui.add_space(12.0);
            ui.scope(|ui| {
                ui.set_max_width(272.0);
                hit |= switch(ui, "Fixe à l'écran : logo, date, poussière", &mut r.still);
            });
            ui.add_space(12.0);
        }
        ui.scope(|ui| {
            ui.set_max_width(150.0);
            ui.add_enabled_ui(!empty, |ui| {
                if switch(ui, "Voir la zone", &mut r.zone) {
                    (r.fresh, s.stale) = (true, true);
                }
            });
        });
    });
    if hit {
        r.changed();
        s.rev += 1;
    }
}

/// Où en est l'effacement.
pub fn status(ui: &mut Ui, s: &State) {
    let Some(r) = &s.rub else { return };
    if let Some(e) = s.fault() {
        ui.label(RichText::new(e).color(REC).size(12.0));
        return;
    }
    let Some(w) = s.wipe().filter(|w| !w.is_idle()) else { return };
    let done = r.best.as_ref() == Some(&w);
    let part = s.reel.as_ref().and_then(|f| f.video.wipe_progress(For::Preview)).filter(|_| r.sent.as_ref() == Some(&w));
    let text = match part {
        Some(p) => format!("Effacement… {:.0} %", p * 100.0),
        None if done => return,
        None => "Effacement…".into(),
    };
    ui.label(RichText::new(text).color(LIME).size(12.0));
    ui.ctx().request_repaint_after_secs(0.15);
}

#[cfg(test)]
mod tests {
    use super::super::reel::Reel;
    use super::*;
    use motion_core::video::Video;
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// Fait tourner la fenêtre jusqu'à ce que `end` soit vrai, à une horloge où une image dure un vingtième de seconde.
    fn spin(ctx: &Context, s: &mut State, clock: &mut f64, end: impl Fn(&State) -> bool) {
        let since = Instant::now();
        while !end(s) {
            // Large : seul un blocage doit l'arrêter, pas une machine occupée.
            assert!(since.elapsed().as_secs() < 240);
            *clock += 0.05;
            _ = ctx.run_ui(RawInput { time: Some(*clock), ..Default::default() }, |_| {});
            s.receive();
            attend(ctx, s);
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn done(s: &State) -> bool {
        let r = s.rub.as_ref().unwrap();
        r.whole && r.best == s.wipe()
    }

    fn at(s: &State, (x, y): (f32, f32)) -> i32 {
        let p = s.picture();
        p.pixel((x * p.width() as f32) as u32, (y * p.height() as f32) as u32).unwrap().green() as i32
    }

    /// Milieu de l'ombre, à l'image `n`.
    fn spot(n: usize) -> (f32, f32) {
        ((120.0 + 22.0 * (n as f32 / 11.0).sin()) / 240.0, (68.0 + 12.0 * (n as f32 / 8.0).cos()) / 136.0)
    }

    #[test]
    fn a_shadow_goes_from_the_whole_video_after_one_stroke() {
        let v = Path::new(env!("CARGO_MANIFEST_DIR")).join("../motion-core/tests/videos/ombre.mp4");
        let v = Arc::new(Video::open(&v).unwrap());
        let (ctx, mut clock) = (Context::default(), 1.0);
        let dir = std::env::temp_dir().join(format!("motion-gomme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (reel, r) = Reel::new(&v, None, (0.0, 1.9), 20.0 / 30.0, &dir, &ctx).unwrap();
        let mut s = State::of(1, r.photo, r.bare);
        (s.reel, s.rub) = (Some(reel), Some(Rub::new(None, None)));
        let before = at(&s, spot(20));
        for k in -1..=1 {
            let (x, y) = spot(20);
            s.draw(false, vec2(x + k as f32 * 0.035, y));
        }
        s.stroke.as_mut().unwrap().size = 40.0 / 240.0;
        assert_eq!(s.tints(&ctx).len(), 1, "le trait se voit pendant le geste");
        s.release();
        assert_eq!(s.tints(&ctx).len(), 1, "et reste visible en attendant le résultat");
        assert!(!done(&s));
        spin(&ctx, &mut s, &mut clock, done);
        assert!(at(&s, spot(20)) > before + 25, "{before} puis {}", at(&s, spot(20)));
        assert!(s.tints(&ctx).is_empty());
        // Sur une autre image, l'ombre est ailleurs, et partie aussi.
        reel::go(&ctx, &mut s, 45);
        spin(&ctx, &mut s, &mut clock, |s| s.reel.as_ref().unwrap().shown == 45);
        let p = |s: &State| s.photo.pixel((spot(45).0 * s.photo.width() as f32) as u32, (spot(45).1 * s.photo.height() as f32) as u32).unwrap().green() as i32;
        assert!(at(&s, spot(45)) > p(&s) + 25);
        // La zone suivie se montre sur demande, par-dessus l'image d'origine.
        s.rub.as_mut().unwrap().zone = true;
        s.rub.as_mut().unwrap().fresh = true;
        assert_eq!((s.tints(&ctx).len(), at(&s, spot(45))), (1, p(&s)));
        s.rub.as_mut().unwrap().zone = false;
        // Un second trait garde le premier résultat à l'écran, puis l'annuler le retrouve.
        s.draw(false, vec2(0.1, 0.1));
        s.release();
        assert!(at(&s, spot(45)) > p(&s) + 25 && s.tints(&ctx).len() == 1);
        s.undo();
        assert!(done(&s) && s.tints(&ctx).is_empty());
        s.undo();
        spin(&ctx, &mut s, &mut clock, |s| s.rub.as_ref().unwrap().best.is_none());
        assert_eq!(at(&s, spot(45)), p(&s));
        _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_blot_goes_from_a_photo() {
        let mut pm = Pixmap::new(300, 200).unwrap();
        for (i, d) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as i32 % 300, i as i32 / 300);
            let c = if (x - 150).pow(2) + (y - 100).pow(2) < 400 { 10 } else { (150 + (x * 7 + y * 13) % 40) as u8 };
            d.copy_from_slice(&[c, c, c, 255]);
        }
        let a = Arc::new(Asset::decode("tache", pm.encode_png().unwrap()).unwrap());
        let (ctx, mut clock) = (Context::default(), 1.0);
        let mut s = State::of(1, pm.clone(), pm);
        s.rub = Some(Rub::new(Some(a), None));
        s.draw(false, vec2(0.5, 0.5));
        s.stroke.as_mut().unwrap().size = 56.0 / 300.0;
        s.release();
        spin(&ctx, &mut s, &mut clock, done);
        assert!(at(&s, (0.5, 0.5)) > 120, "{}", at(&s, (0.5, 0.5)));
        // Tout effacer d'un coup rend la photo.
        s.change(Vec::new());
        spin(&ctx, &mut s, &mut clock, |s| s.rub.as_ref().unwrap().best.is_none());
        assert_eq!(at(&s, (0.5, 0.5)), 10);
    }
}
