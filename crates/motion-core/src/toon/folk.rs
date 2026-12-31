//! Des gens tout prêts, pour ne pas partir de rien. Tout s'y change ensuite.

use super::{Eyes, Hair, Held, Looks, Outfit};
use crate::model::Color;

const fn hex(v: u32) -> Color {
    Color::hex(v)
}

/// Des couleurs de peau, de la plus claire à la plus foncée.
pub const SKINS: [Color; 10] =
    [hex(0xFBE0CC), hex(0xF6CDB0), hex(0xF3CFA0), hex(0xE3B183), hex(0xC98A5B), hex(0xA9683C), hex(0x8A4F2B), hex(0x6E3D22), hex(0x57301C), hex(0x3E2214)];

/// Des couleurs de cheveux, du noir au blanc.
pub const HAIRS: [Color; 8] =
    [hex(0x15131A), hex(0x2A1B14), hex(0x4B2E1E), hex(0x7A4A2A), hex(0xB5622D), hex(0xD9A441), hex(0x8E8C8E), hex(0xDEDAD5)];

fn plain() -> Looks {
    Looks {
        skin: SKINS[6],
        eyes: Eyes::Round,
        iris: hex(0x4A2A17),
        hair: Hair::Short,
        hair_color: HAIRS[1],
        outfit: Outfit::Shirt,
        low: hex(0x27375C),
        shoes: hex(0xF7F7F7),
        glasses: false,
        cap: false,
        lashes: false,
        earrings: false,
        beard: false,
        held: Held::Nothing,
        head: 1.0,
        legs: 1.0,
        build: 1.0,
    }
}

/// Nom, allure et couleur du haut.
pub fn people() -> Vec<(&'static str, Looks, Color)> {
    let p = plain;
    vec![
        ("Hery", p(), hex(0x1F6FD6)),
        ("Soa", Looks { skin: SKINS[7], hair: Hair::Braids, outfit: Outfit::Dress, low: hex(0xE8553A), shoes: hex(0xE8553A), lashes: true, earrings: true, ..p() }, hex(0xF9B418)),
        ("Lucas", Looks { skin: SKINS[1], hair: Hair::Curly, hair_color: HAIRS[4], iris: hex(0x3E7FA8), low: hex(0x4B5A3A), ..p() }, hex(0xE2503F)),
        ("Mei", Looks { skin: SKINS[2], eyes: Eyes::Almond, hair: Hair::Bob, hair_color: HAIRS[0], outfit: Outfit::Dress, low: Color::WHITE, lashes: true, ..p() }, hex(0x2FA58A)),
        ("Wei", Looks { skin: SKINS[2], eyes: Eyes::Almond, hair_color: HAIRS[0], glasses: true, low: hex(0x5B4636), ..p() }, hex(0x3AA0A8)),
        ("Fara", Looks { skin: SKINS[4], hair: Hair::Long, outfit: Outfit::Gown, cap: true, lashes: true, low: hex(0xF4C542), held: Held::Diploma, ..p() }, hex(0x1B3F8B)),
        ("Pasteur", Looks { skin: SKINS[8], outfit: Outfit::Suit, low: hex(0x2B3040), shoes: hex(0x2A211C), held: Held::Book, ..p() }, hex(0x39415A)),
        ("Rivo", Looks { skin: SKINS[8], hair: Hair::Bald, beard: true, glasses: true, build: 1.35, low: hex(0x3A3A44), shoes: hex(0x3A2A22), ..p() }, hex(0x7E57C2)),
        ("Emma", Looks { skin: SKINS[0], hair: Hair::Tail, hair_color: HAIRS[5], iris: hex(0x4C8A5A), lashes: true, held: Held::Mic, low: hex(0x31476E), ..p() }, hex(0xE9678F)),
        ("Toky", Looks { skin: SKINS[5], hair: Hair::Afro, head: 1.05, legs: 0.62, build: 0.85, low: hex(0x2C7A5B), ..p() }, hex(0xFF8A3D)),
        ("Lalaina", Looks { skin: SKINS[4], eyes: Eyes::Almond, hair: Hair::Tail, hair_color: HAIRS[0], head: 1.05, legs: 0.68, build: 0.85, outfit: Outfit::Dress, low: Color::WHITE, lashes: true, ..p() }, hex(0xD94F70)),
        ("Nenibe", Looks { skin: SKINS[4], hair: Hair::Bun, hair_color: HAIRS[7], glasses: true, legs: 0.85, build: 1.1, outfit: Outfit::Dress, low: hex(0xD8B4E2), ..p() }, hex(0x8C5AA8)),
    ]
}

/// Quelqu'un au hasard, toujours le même pour un même nombre.
pub fn random(seed: u32) -> (Looks, Color) {
    let mut s = seed.wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
    let mut pick = |n: usize| {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s as usize % n
    };
    let tops = [0x1F6FD6, 0xF9B418, 0xE2503F, 0x2FA58A, 0x7E57C2, 0xFF8A3D, 0xE9678F, 0x3AA0A8, 0x5C8F3A, 0x39415A];
    let lows = [0x27375C, 0x4B5A3A, 0x3A3A44, 0x5B4636, 0x7A2E3A, 0xE9E4D8];
    let hairs = [Hair::Short, Hair::Afro, Hair::Braids, Hair::Bun, Hair::Long, Hair::Bob, Hair::Curly, Hair::Tail, Hair::Bald];
    // Trois adultes pour un enfant, et une carrure sur trois un peu forte.
    let (child, wide) = (pick(4) == 0, pick(3) == 0);
    let hair = hairs[pick(if child { 8 } else { 9 })];
    let l = Looks {
        skin: SKINS[pick(10)],
        eyes: [Eyes::Round, Eyes::Almond, Eyes::Small][pick(3)],
        iris: hex([0x4A2A17, 0x33201A, 0x3E7FA8, 0x4C8A5A][pick(4)]),
        hair,
        hair_color: HAIRS[pick(if child { 6 } else { 8 })],
        outfit: [Outfit::Shirt, Outfit::Shirt, Outfit::Dress, Outfit::Suit][pick(4)],
        low: hex(lows[pick(6)]),
        shoes: hex([0xF7F7F7, 0x2A211C, 0xE8553A][pick(3)]),
        glasses: pick(4) == 0,
        beard: !child && matches!(hair, Hair::Short | Hair::Bald | Hair::Curly) && pick(3) == 0,
        head: if child { 1.05 } else { 1.0 },
        legs: if child { 0.66 } else { 0.92 + pick(5) as f32 * 0.05 },
        build: if child { 0.85 } else if wide { 1.3 } else { 1.0 },
        ..plain()
    };
    (l, hex(tops[pick(10)]))
}
