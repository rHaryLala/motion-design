//! Couleurs, polices et petits composants communs à toute l'interface.

use eframe::egui::{self, *};
use motion_core::{Color, Kind};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1E);
pub const CARD: Color32 = Color32::from_rgb(0x25, 0x25, 0x2B);
pub const HOVER: Color32 = Color32::from_rgb(0x31, 0x31, 0x39);
pub const LINE: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x33);
pub const TEXT: Color32 = Color32::from_rgb(0xEE, 0xEE, 0xF1);
pub const WEAK: Color32 = Color32::from_rgb(0xA0, 0xA0, 0xAC);
pub const LIME: Color32 = Color32::from_rgb(0xD8, 0xF2, 0x0A);
pub const DARK: Color32 = Color32::from_rgb(0x14, 0x16, 0x06);
pub const PINK: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x9D);
pub const REC: Color32 = Color32::from_rgb(0xFF, 0x4A, 0x3D);

pub fn setup(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, data: &'static [u8], family: FontFamily| {
        f.font_data.insert(name.into(), FontData::from_static(data).into());
        let fallback = f.families[&FontFamily::Proportional].clone();
        let list = f.families.entry(family).or_insert(fallback);
        list.retain(|n| n != "ui");
        list.insert(0, name.into());
    };
    add("ui", motion_core::text::ui_font(), FontFamily::Proportional);
    add("ui-bold", motion_core::text::ui_font_bold(), FontFamily::Name("bold".into()));
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, bold())),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 7.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size = vec2(36.0, 26.0);
        s.spacing.slider_width = 100.0;
        s.spacing.combo_width = 90.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_rgb(0x20, 0x20, 0x25);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(9);
        v.extreme_bg_color = Color32::from_rgb(0x10, 0x10, 0x12);
        v.faint_bg_color = CARD;
        v.override_text_color = None;
        v.weak_text_color = Some(WEAK);
        v.selection.bg_fill = Color32::from_rgb(0x56, 0x60, 0x0C);
        v.selection.stroke = Stroke::new(1.0, LIME);
        v.slider_trailing_fill = true;
        v.handle_shape = style::HandleShape::Circle;
        v.hyperlink_color = LIME;
        let r = CornerRadius::same(7);
        let set = |w: &mut style::WidgetVisuals, bg: Color32, fg: Color32| {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0, fg);
            w.corner_radius = r;
            w.expansion = 0.0;
        };
        set(&mut v.widgets.noninteractive, PANEL, TEXT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        set(&mut v.widgets.inactive, CARD, TEXT);
        set(&mut v.widgets.hovered, HOVER, Color32::WHITE);
        set(&mut v.widgets.active, Color32::from_rgb(0x3B, 0x3B, 0x45), Color32::WHITE);
        set(&mut v.widgets.open, HOVER, Color32::WHITE);
    });
}

/// `s`, abrégé par « … » s'il dépasse la largeur `w`.
pub fn shorten(p: &Painter, s: &str, f: &FontId, w: f32) -> String {
    let fits = |s: &str| p.layout_no_wrap(s.into(), f.clone(), TEXT).size().x <= w;
    if fits(s) {
        return s.into();
    }
    let mut short = s.to_string();
    while !short.is_empty() && !fits(&format!("{short}…")) {
        short.pop();
    }
    format!("{}…", short.trim_end_matches([' ', ',', ':']))
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn strong(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(FontId::new(size, bold())).color(TEXT)
}

pub fn weak(s: impl Into<String>) -> RichText {
    RichText::new(s).color(WEAK)
}

pub fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Couleur des sons dans la timeline.
pub const CAPTION: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x3C);
/// La caméra : sa ligne, et ce qui la montre sur l'image.
pub const CAMERA: Color32 = Color32::from_rgb(0x2C, 0x8F, 0xA8);
pub const CAMERA_LIGHT: Color32 = Color32::from_rgb(0x4C, 0xC3, 0xE0);
/// Des calques fusionnés.
pub const BLOCK: Color32 = Color32::from_rgb(0x3E, 0x9C, 0x5E);
pub const SOUND: Color32 = Color32::from_rgb(0xE8, 0x5D, 0x9E);

/// Couleur d'un type de calque dans la timeline.
pub fn kind_color(k: &Kind) -> Color32 {
    match k {
        Kind::Text(_) => Color32::from_rgb(0x8B, 0x6C, 0xFF),
        Kind::Shape(_) => Color32::from_rgb(0xFF, 0x7E, 0x45),
        Kind::Image(_) => Color32::from_rgb(0x2D, 0xBC, 0xA6),
        Kind::Globe(_) => Color32::from_rgb(0x4C, 0x92, 0xFF),
        Kind::Decor(_) => Color32::from_rgb(0xE3, 0xB3, 0x35),
        Kind::Label(_) => Color32::from_rgb(0xF0, 0x5A, 0x5A),
        Kind::Banner(_) => Color32::from_rgb(0x7F, 0xC2, 0x5A),
        Kind::Toon(_) => Color32::from_rgb(0xF2, 0x9A, 0x4A),
        Kind::Pass(_) => Color32::from_rgb(0xC0, 0x62, 0xD8),
        Kind::Block(_) => BLOCK,
        Kind::Camera(_) => CAMERA,
        Kind::Adjust(_) => Color32::from_rgb(0xE8, 0x7F, 0xB0),
        Kind::Ground => Color32::from_rgb(0x8A, 0x8F, 0xA0),
    }
}

pub fn kind_icon(k: &Kind) -> Icon {
    match k {
        Kind::Text(_) => Icon::Text,
        Kind::Shape(_) => Icon::Shape,
        Kind::Image(i) if i.video.is_some() => Icon::Film,
        Kind::Image(_) => Icon::Image,
        Kind::Globe(_) => Icon::Globe,
        Kind::Decor(_) => Icon::Spark,
        Kind::Label(_) => Icon::Tag,
        Kind::Banner(_) => Icon::Badge,
        Kind::Toon(_) => Icon::Person,
        Kind::Pass(_) => Icon::Swap,
        Kind::Block(_) => Icon::Block,
        Kind::Camera(_) => Icon::Film,
        Kind::Adjust(_) => Icon::Wheel,
        Kind::Ground => Icon::Shape,
    }
}

// ---------------------------------------------------------------- icônes

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Start,
    End,
    Plus,
    Close,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Undo,
    Redo,
    Trash,
    Copy,
    Repeat,
    Home,
    Text,
    Shape,
    Image,
    Film,
    Globe,
    Spark,
    Person,
    Diamond,
    DiamondFull,
    Swap,
    Note,
    Speaker,
    SpeakerOff,
    /// Un titre relié à un point.
    Tag,
    Badge,
    /// Deux lignes de texte dans un cadre.
    Caption,
    ZoomIn,
    ZoomOut,
    /// Lame de rasoir.
    Blade,
    // Mouvements de caméra.
    Forward,
    Back,
    Slide,
    Rise,
    Orbit,
    Dive,
    Hand,
    Free,
    /// Quatre flèches : déplacer.
    Move,
    /// Deux maillons.
    Link,
    Block,
    /// Tout ce qui suit.
    After,
    /// Trois ronds de couleur : l'étalonnage.
    Wheel,
    /// Un rond visé : une zone.
    Target,
    Up,
    Down,
}

/// Dessine une icône, décrite sur une grille de 24.
pub fn icon(p: &Painter, r: Rect, i: Icon, c: Color32) {
    let k = r.width().min(r.height()) / 24.0;
    let o = r.center() - vec2(12.0, 12.0) * k;
    let at = |x: f32, y: f32| o + vec2(x, y) * k;
    let st = Stroke::new((1.9 * k).max(1.2), c);
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(pts.iter().map(|q| at(q.0, q.1)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::closed_line(pts.iter().map(|q| at(q.0, q.1)).collect(), st));
    };
    let full = |pts: &[(f32, f32)]| {
        let v = pts.iter().map(|q| at(q.0, q.1)).collect();
        p.add(egui::Shape::convex_polygon(v, c, Stroke::NONE));
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
        let v = (0..=20)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / 20.0).to_radians();
                at(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        p.add(egui::Shape::line(v, st));
    };
    match i {
        Icon::Link => {
            arc(8.0, 12.0, 4.6, 60.0, 300.0);
            arc(16.0, 12.0, 4.6, -120.0, 120.0);
            line(&[(8.5, 12.0), (15.5, 12.0)]);
        }
        // Des calques empilés dans un cadre.
        Icon::Block => {
            closed(&[(4.0, 4.5), (20.0, 4.5), (20.0, 19.5), (4.0, 19.5)]);
            line(&[(7.5, 9.0), (16.5, 9.0)]);
            line(&[(7.5, 12.0), (16.5, 12.0)]);
            line(&[(7.5, 15.0), (16.5, 15.0)]);
        }
        Icon::After => {
            line(&[(4.5, 4.5), (4.5, 19.5)]);
            line(&[(8.0, 12.0), (20.5, 12.0)]);
            line(&[(15.0, 6.5), (20.5, 12.0), (15.0, 17.5)]);
        }
        Icon::Wheel => {
            arc(12.0, 8.6, 4.8, 0.0, 360.0);
            arc(8.4, 14.8, 4.8, 0.0, 360.0);
            arc(15.6, 14.8, 4.8, 0.0, 360.0);
        }
        Icon::Target => {
            arc(12.0, 12.0, 7.5, 0.0, 360.0);
            p.circle_filled(at(12.0, 12.0), 2.8 * k, c);
        }
        Icon::Up => line(&[(6.0, 14.5), (12.0, 8.5), (18.0, 14.5)]),
        Icon::Down => line(&[(6.0, 9.5), (12.0, 15.5), (18.0, 9.5)]),
        Icon::Badge => {
            full(&[(3.0, 6.0), (5.6, 6.0), (5.6, 18.0), (3.0, 18.0)]);
            line(&[(9.0, 8.6), (21.0, 8.6)]);
            closed(&[(8.6, 12.8), (17.5, 12.8), (17.5, 17.4), (8.6, 17.4)]);
        }
        Icon::Tag => {
            arc(6.0, 18.0, 2.6, 0.0, 360.0);
            line(&[(8.0, 16.0), (13.0, 11.0), (21.5, 11.0)]);
            full(&[(12.5, 3.5), (21.5, 3.5), (21.5, 8.5), (12.5, 8.5)]);
        }
        Icon::Caption => {
            closed(&[(4.0, 5.0), (20.0, 5.0), (21.0, 6.0), (21.0, 18.0), (20.0, 19.0), (4.0, 19.0), (3.0, 18.0), (3.0, 6.0)]);
            line(&[(6.5, 11.5), (11.0, 11.5)]);
            line(&[(14.0, 11.5), (17.5, 11.5)]);
            line(&[(6.5, 15.2), (9.0, 15.2)]);
            line(&[(12.0, 15.2), (17.5, 15.2)]);
        }
        Icon::Blade => {
            closed(&[(3.0, 9.0), (15.5, 3.0), (21.0, 13.5), (8.5, 19.5)]);
            line(&[(8.6, 12.2), (15.4, 9.0)]);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            arc(10.5, 10.5, 6.5, 0.0, 360.0);
            line(&[(15.5, 15.5), (20.5, 20.5)]);
            line(&[(7.5, 10.5), (13.5, 10.5)]);
            if i == Icon::ZoomIn {
                line(&[(10.5, 7.5), (10.5, 13.5)]);
            }
        }
        Icon::Forward => {
            line(&[(12.0, 20.0), (12.0, 4.5)]);
            line(&[(6.0, 10.5), (12.0, 4.5), (18.0, 10.5)]);
        }
        Icon::Back => {
            line(&[(12.0, 4.0), (12.0, 19.5)]);
            line(&[(6.0, 13.5), (12.0, 19.5), (18.0, 13.5)]);
        }
        Icon::Slide => {
            line(&[(4.0, 12.0), (19.5, 12.0)]);
            line(&[(13.5, 6.0), (19.5, 12.0), (13.5, 18.0)]);
        }
        Icon::Rise => {
            line(&[(12.0, 16.0), (12.0, 3.5)]);
            line(&[(6.5, 9.0), (12.0, 3.5), (17.5, 9.0)]);
            line(&[(5.0, 20.5), (19.0, 20.5)]);
        }
        Icon::Orbit => {
            arc(12.0, 9.0, 2.6, 0.0, 360.0);
            line(&[(3.0, 11.0), (4.5, 14.5), (8.0, 17.0), (12.0, 17.8), (16.0, 17.0), (20.0, 13.5)]);
            line(&[(15.6, 12.6), (20.3, 13.2), (20.0, 18.0)]);
        }
        Icon::Dive => {
            line(&[(5.0, 4.0), (16.0, 15.0)]);
            line(&[(8.0, 15.0), (16.0, 15.0), (16.0, 7.0)]);
            line(&[(4.0, 20.5), (20.0, 20.5)]);
        }
        Icon::Move => {
            line(&[(12.0, 3.5), (12.0, 20.5)]);
            line(&[(3.5, 12.0), (20.5, 12.0)]);
            line(&[(9.0, 6.5), (12.0, 3.5), (15.0, 6.5)]);
            line(&[(9.0, 17.5), (12.0, 20.5), (15.0, 17.5)]);
            line(&[(6.5, 9.0), (3.5, 12.0), (6.5, 15.0)]);
            line(&[(17.5, 9.0), (20.5, 12.0), (17.5, 15.0)]);
        }
        Icon::Hand => line(&[(2.5, 13.0), (5.0, 9.0), (8.0, 14.5), (11.5, 8.0), (14.5, 15.0), (17.5, 10.0), (21.5, 12.5)]),
        Icon::Free => {
            line(&[(5.0, 18.5), (8.0, 13.0), (12.5, 12.5), (15.5, 10.5), (18.5, 5.5)]);
            p.circle_filled(at(5.0, 18.5), 2.6 * k, c);
            p.circle_filled(at(18.5, 5.5), 2.6 * k, c);
        }
        Icon::Play => full(&[(7.0, 4.5), (20.0, 12.0), (7.0, 19.5)]),
        Icon::Pause => {
            full(&[(6.5, 5.0), (10.0, 5.0), (10.0, 19.0), (6.5, 19.0)]);
            full(&[(14.0, 5.0), (17.5, 5.0), (17.5, 19.0), (14.0, 19.0)]);
        }
        Icon::Start => {
            full(&[(19.0, 5.0), (8.0, 12.0), (19.0, 19.0)]);
            line(&[(6.0, 5.0), (6.0, 19.0)]);
        }
        Icon::End => {
            full(&[(5.0, 5.0), (16.0, 12.0), (5.0, 19.0)]);
            line(&[(18.0, 5.0), (18.0, 19.0)]);
        }
        Icon::Plus => {
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Close => {
            line(&[(6.0, 6.0), (18.0, 18.0)]);
            line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Eye | Icon::EyeOff => {
            arc(12.0, 18.5, 11.0, 216.0, 324.0);
            arc(12.0, 5.5, 11.0, 36.0, 144.0);
            p.circle_filled(at(12.0, 12.0), 3.0 * k, c);
            if i == Icon::EyeOff {
                line(&[(4.0, 20.0), (20.0, 4.0)]);
            }
        }
        Icon::Lock | Icon::Unlock => {
            closed(&[(6.0, 11.0), (18.0, 11.0), (18.0, 20.0), (6.0, 20.0)]);
            let dx = if i == Icon::Lock { 0.0 } else { 6.0 };
            line(&[(8.5 + dx, 11.0), (8.5 + dx, 8.0)]);
            arc(12.0 + dx, 8.0, 3.5, 180.0, 360.0);
            if i == Icon::Lock {
                line(&[(15.5, 11.0), (15.5, 8.0)]);
            }
        }
        Icon::Undo | Icon::Redo => {
            let m = |x: f32| if i == Icon::Undo { x } else { 24.0 - x };
            line(&[(m(9.0), 4.5), (m(4.5), 9.0), (m(9.0), 13.5)]);
            line(&[(m(4.5), 9.0), (m(14.5), 9.0)]);
            if i == Icon::Undo {
                arc(14.5, 14.0, 5.0, 270.0, 450.0);
            } else {
                arc(9.5, 14.0, 5.0, 90.0, 270.0);
            }
            line(&[(m(14.5), 19.0), (m(9.0), 19.0)]);
        }
        Icon::Trash => {
            line(&[(4.5, 7.0), (19.5, 7.0)]);
            line(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]);
            line(&[(6.5, 7.0), (7.5, 20.0), (16.5, 20.0), (17.5, 7.0)]);
        }
        Icon::Copy => {
            closed(&[(9.0, 9.0), (20.0, 9.0), (20.0, 20.0), (9.0, 20.0)]);
            line(&[(15.0, 5.5), (15.0, 4.0), (4.0, 4.0), (4.0, 15.0), (5.5, 15.0)]);
        }
        Icon::Repeat => {
            line(&[(6.0, 12.0), (6.0, 7.5), (18.0, 7.5)]);
            line(&[(15.0, 4.0), (18.5, 7.5), (15.0, 11.0)]);
            line(&[(18.0, 12.0), (18.0, 16.5), (6.0, 16.5)]);
            line(&[(9.0, 13.0), (5.5, 16.5), (9.0, 20.0)]);
        }
        Icon::Home => {
            line(&[(3.5, 12.0), (12.0, 4.0), (20.5, 12.0)]);
            line(&[(6.0, 10.5), (6.0, 20.0), (18.0, 20.0), (18.0, 10.5)]);
        }
        Icon::Text => {
            line(&[(5.0, 7.5), (5.0, 5.0), (19.0, 5.0), (19.0, 7.5)]);
            line(&[(12.0, 5.0), (12.0, 19.0)]);
            line(&[(9.0, 19.0), (15.0, 19.0)]);
        }
        Icon::Shape => {
            closed(&[(4.0, 10.0), (14.0, 10.0), (14.0, 20.0), (4.0, 20.0)]);
            arc(15.0, 9.0, 5.5, 180.0, 450.0);
        }
        Icon::Image => {
            closed(&[(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0)]);
            line(&[(4.0, 16.5), (9.0, 11.0), (13.0, 15.5), (16.0, 12.5), (20.0, 16.5)]);
            p.circle_filled(at(15.5, 8.8), 1.5 * k, c);
        }
        Icon::Film => {
            closed(&[(3.5, 6.0), (15.5, 6.0), (15.5, 18.0), (3.5, 18.0)]);
            closed(&[(15.5, 12.0), (20.5, 8.0), (20.5, 16.0)]);
        }
        Icon::Globe => {
            p.circle_stroke(at(12.0, 12.0), 8.5 * k, st);
            line(&[(3.5, 12.0), (20.5, 12.0)]);
            arc(6.0, 12.0, 10.4, -55.0, 55.0);
            arc(18.0, 12.0, 10.4, 125.0, 235.0);
        }
        Icon::Person => {
            p.circle_stroke(at(12.0, 7.5), 4.6 * k, st);
            arc(12.0, 22.5, 8.6, -160.0, -20.0);
            p.circle_filled(at(10.3, 7.2), 1.0 * k, c);
            p.circle_filled(at(13.7, 7.2), 1.0 * k, c);
        }
        Icon::Spark => {
            for (x, y, r) in [(10.0, 13.0, 7.5), (18.5, 6.0, 3.8)] {
                let q = r * 0.24;
                closed(&[
                    (x, y - r),
                    (x + q, y - q),
                    (x + r, y),
                    (x + q, y + q),
                    (x, y + r),
                    (x - q, y + q),
                    (x - r, y),
                    (x - q, y - q),
                ]);
            }
        }
        Icon::Diamond => closed(&[(12.0, 5.0), (19.0, 12.0), (12.0, 19.0), (5.0, 12.0)]),
        Icon::DiamondFull => full(&[(12.0, 4.0), (20.0, 12.0), (12.0, 20.0), (4.0, 12.0)]),
        Icon::Swap => {
            line(&[(4.0, 9.0), (19.0, 9.0), (15.0, 5.0)]);
            line(&[(20.0, 15.0), (5.0, 15.0), (9.0, 19.0)]);
        }
        Icon::Note => {
            line(&[(9.0, 17.5), (9.0, 5.5), (19.0, 3.5), (19.0, 15.5)]);
            line(&[(9.0, 9.0), (19.0, 7.0)]);
            p.circle_filled(at(6.6, 17.6), 2.9 * k, c);
            p.circle_filled(at(16.6, 15.6), 2.9 * k, c);
        }
        Icon::Speaker | Icon::SpeakerOff => {
            full(&[(3.5, 9.0), (7.0, 9.0), (12.0, 4.5), (12.0, 19.5), (7.0, 15.0), (3.5, 15.0)]);
            if i == Icon::Speaker {
                arc(12.0, 12.0, 4.5, -50.0, 50.0);
                arc(12.0, 12.0, 8.5, -50.0, 50.0);
            } else {
                line(&[(15.5, 9.0), (21.0, 15.0)]);
                line(&[(21.0, 9.0), (15.5, 15.0)]);
            }
        }
    }
}

pub fn icon_button(ui: &mut Ui, i: Icon, tip: &str) -> Response {
    icon_toggle(ui, i, tip, false)
}

/// Bouton carré ; `on` le montre actif.
pub fn icon_toggle(ui: &mut Ui, i: Icon, tip: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let en = ui.is_enabled();
    if resp.hovered() && en {
        ui.painter().rect_filled(r, 7, HOVER);
    }
    let c = match (en, on) {
        (false, _) => Color32::from_gray(80),
        (_, true) => LIME,
        _ if resp.hovered() => Color32::WHITE,
        _ => Color32::from_rgb(0xC8, 0xC8, 0xD2),
    };
    icon(ui.painter(), r.shrink(6.0), i, c);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, en, tip));
    resp.on_hover_text(tip)
}

/// Une case à cocher sur une carte : vide, son bord se voit.
pub fn tick(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = HOVER;
        w.inactive.bg_stroke = Stroke::new(1.0, WEAK);
        ui.checkbox(on, name)
    })
    .inner
}

/// Bouton principal, vert citron.
pub fn primary(ui: &mut Ui, s: &str, height: f32) -> Response {
    let g = ui.painter().layout_no_wrap(s.into(), FontId::new(13.5, bold()), DARK);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 32.0, height), Sense::click());
    let en = ui.is_enabled();
    let c = match (en, resp.hovered()) {
        (false, _) => Color32::from_rgb(0x5C, 0x64, 0x24),
        (_, true) => Color32::from_rgb(0xE8, 0xFF, 0x3A),
        _ => LIME,
    };
    ui.painter().rect_filled(r, 8, c);
    ui.painter().galley(r.center() - g.size() / 2.0, g, DARK);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, en, s));
    resp
}

/// Choix parmi quelques options, côte à côte. Renvoie vrai si le choix a changé.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    ui.painter().rect_filled(r, 7, ui.visuals().extreme_bg_color);
    let mut changed = false;
    let each = w / options.len() as f32;
    let need = |s: &str| ui.painter().layout_no_wrap(s.into(), FontId::new(12.0, bold()), TEXT).size().x + 8.0;
    let mut wide: Vec<f32> = options.iter().map(|o| need(o.1)).collect();
    // Parts égales, sauf si un mot n'y tient pas : chacun prend alors sa place, et le reste se partage.
    let spare = (w - wide.iter().sum::<f32>()) / options.len() as f32;
    let tight = wide.iter().any(|n| *n > each);
    wide.iter_mut().for_each(|n| *n = if tight { *n + spare } else { each });
    let mut x = r.left();
    for (i, (v, label)) in options.iter().enumerate() {
        let c = Rect::from_min_size(pos2(x, r.top()), vec2(wide[i], r.height())).shrink(2.0);
        x += wide[i];
        let resp = ui.interact(c, ui.scope_id().with((label, i, "seg")), Sense::click());
        let on = value == v;
        let font = FontId::new(12.0, if on { bold() } else { FontFamily::Proportional });
        if on {
            ui.painter().rect_filled(c, 6, Color32::from_rgb(0x3A, 0x3A, 0x44));
        } else if resp.hovered() {
            ui.painter().rect_filled(c, 6, CARD);
        }
        let col = if on || resp.hovered() { TEXT } else { WEAK };
        ui.painter().with_clip_rect(c).text(c.center(), Align2::CENTER_CENTER, label, font, col);
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Cadre des fenêtres posées au-dessus du reste.
pub fn modal() -> Frame {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(14).inner_margin(Margin::same(22))
}

/// Interrupteur avec son libellé à gauche.
pub fn switch(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let col = if resp.hovered() { Color32::WHITE } else { TEXT };
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(13.0), col);
    let k = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), vec2(32.0, 18.0));
    let a = ui.ctx().animate_bool_responsive(resp.id, *on);
    ui.painter().rect_filled(k, 9, CARD.lerp_to_gamma(LIME, a));
    let x = egui::lerp(k.left() + 9.0..=k.right() - 9.0, a);
    ui.painter().circle_filled(pos2(x, k.center().y), 6.5, WEAK.lerp_to_gamma(DARK, a));
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    if resp.clicked() {
        *on = !*on;
    }
    resp.clicked()
}

// ---------------------------------------------------------------- couleur

/// Couleurs toujours proposées dans la palette.
const READY: [(u32, &str); 9] = [
    (0x2246D2, "Bleu Zurcher"),
    (0x232E65, "Bleu du logo"),
    (0xC59A45, "Or Zurcher"),
    (0x0A7F56, "Émeraude"),
    (0xFF3A0A, "Orange vif"),
    (0xF6C52A, "Jaune"),
    (0xF1E3C6, "Papier"),
    (0x141414, "Noir"),
    (0xFFFFFF, "Blanc"),
];

/// Couleurs proposées pour un modèle entier. Un texte blanc s'y lit, et chacune se voit sur du noir.
pub const TINTS: [(u32, &str); 7] = [
    (0x2246D2, "Bleu Zurcher"),
    (0xD2222F, "Rouge"),
    (0xE8521A, "Orange"),
    (0xC59A45, "Or Zurcher"),
    (0x0F8A5F, "Émeraude"),
    (0x6B3FD4, "Violet"),
    (0xD13A86, "Rose"),
];

/// Pastille ronde d'une couleur à prendre en un clic. `on` : c'est celle en place.
pub fn color_dot(ui: &mut Ui, c: Color, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    ui.painter().circle(r.center(), 10.5, c32(c), Stroke::new(1.0, Color32::from_gray(90)));
    if on || resp.hovered() {
        ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(1.5, if on { LIME } else { WEAK }));
    }
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
    resp.on_hover_text(name).clicked()
}

/// Pastille de couleur ; un clic ouvre la palette. `swatches` : couleurs déjà dans le projet.
pub fn color_button(ui: &mut Ui, c: &mut Color, swatches: &[Color], size: Vec2) -> bool {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    checker(ui.painter(), r.shrink(1.0), 5.0);
    ui.painter().rect(r, 6, c32(*c), Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Inside);
    if resp.hovered() {
        ui.painter().rect_stroke(r, 6, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    let resp = resp.on_hover_text(c.to_hex());
    let before = *c;
    Popup::menu(&resp).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(236.0);
        ui.spacing_mut().slider_width = 220.0;
        let id = ui.scope_id().with("hsva");
        // La teinte est gardée à part : un gris ou un noir n'en a plus.
        let known = ui.data(|d| d.get_temp::<ecolor::Hsva>(id));
        let from = |c: Color| ecolor::Hsva::from_srgba_unmultiplied([c.r, c.g, c.b, c.a]);
        let to = |h: ecolor::Hsva| {
            let [r, g, b, a] = h.to_srgba_unmultiplied();
            Color { r, g, b, a }
        };
        let mut h = known.filter(|h| to(*h) == *c).unwrap_or_else(|| from(*c));
        if color_picker::color_picker_hsva_2d(ui, &mut h, color_picker::Alpha::OnlyBlend) {
            *c = to(h);
        }
        ui.data_mut(|d| d.insert_temp(id, h));
        let mut row = |ui: &mut Ui, title: &str, list: &mut dyn Iterator<Item = (Color, &str)>| {
            ui.label(weak(title).small());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                for (s, name) in list {
                    let (r, resp) = ui.allocate_exact_size(vec2(23.0, 23.0), Sense::click());
                    ui.painter().rect(r, 5, c32(s), Stroke::new(1.0, Color32::from_gray(90)), StrokeKind::Inside);
                    if !name.is_empty() {
                        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                    }
                    let resp = if name.is_empty() { resp } else { resp.on_hover_text(name) };
                    if resp.clicked() {
                        *c = s.alpha(c.a.max(1));
                    }
                }
            });
        };
        if !swatches.is_empty() {
            row(ui, "Couleurs du projet", &mut swatches.iter().map(|s| (*s, "")));
        }
        row(ui, "Couleurs prêtes", &mut READY.iter().map(|(h, n)| (Color::hex(*h), *n)));
        ui.horizontal(|ui| {
            ui.label("Code");
            let id = ui.scope_id().with("hex");
            let mut s = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| c.to_hex());
            let e = ui.add(TextEdit::singleline(&mut s).desired_width(110.0));
            if e.changed() && let Some(n) = Color::parse(&s) {
                *c = n;
            }
            if e.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, s));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
        });
    });
    *c != before
}

/// Damier gris : montre ce qui est transparent.
pub fn checker(p: &Painter, r: Rect, step: f32) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    p.rect_filled(r, 0, Color32::from_gray(58));
    let (nx, ny) = ((r.width() / step).ceil() as i32, (r.height() / step).ceil() as i32);
    for y in 0..ny {
        for x in (y % 2..nx).step_by(2) {
            let q = Rect::from_min_size(r.min + vec2(x as f32, y as f32) * step, Vec2::splat(step));
            p.rect_filled(q, 0, Color32::from_gray(76));
        }
    }
}

/// Le logo : un H dont la barre est une courbe d'animation. Mêmes proportions que `assets/logo.svg`.
pub fn logo(ui: &mut Ui, height: f32) {
    let k = height / 322.0;
    let (r, _) = ui.allocate_exact_size(vec2(290.0, 322.0) * k, Sense::hover());
    let p = ui.painter();
    let at = |x: f32, y: f32| r.center() + vec2(x - 256.0, y - 256.0) * k;
    let thick = 66.0 * k;
    for x in [144.0, 368.0] {
        let bar = Rect::from_two_pos(at(x, 128.0), at(x, 384.0)).expand(thick / 2.0);
        p.rect_filled(bar, thick / 2.0, Color32::from_rgb(0xF6, 0xF1, 0xE7));
    }
    let line = [at(144.0, 304.0), at(264.0, 304.0), at(248.0, 208.0), at(368.0, 208.0)];
    p.add(epaint::CubicBezierShape::from_points_stroke(line, false, Color32::TRANSPARENT, Stroke::new(thick, LIME)));
    [line[0], line[3]].into_iter().for_each(|c| _ = p.circle_filled(c, thick / 2.0, LIME));
}
