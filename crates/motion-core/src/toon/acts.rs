//! Les actions prêtes faites de poses : les mêmes que celles qu'on fait à la main.

use super::pose::Pose;
use super::{Act, Stance};
use std::sync::LazyLock;

/// Mains et pieds en miroir : ce que la droite fait, la gauche le fait aussi.
fn both(x: f32, y: f32) -> [[f32; 2]; 2] {
    [[-x, y], [x, y]]
}

fn stand() -> Pose {
    Pose { stretch: 1.0, crouch: 4.0, hands: both(58.0, 226.0), elbows: [-0.55, 0.55], feet: both(42.0, 0.0), ..Pose::default() }
}

fn list(all: &[(f32, Pose)]) -> Vec<Stance> {
    all.iter().map(|(at, pose)| Stance { at: *at, pose: *pose }).collect()
}

/// La même pose, vue dans un miroir.
pub fn mirrored(p: &Pose) -> Pose {
    let flip = |v: [[f32; 2]; 2]| [[-v[1][0], v[1][1]], [-v[0][0], v[0][1]]];
    Pose {
        x: -p.x,
        lean: -p.lean,
        head: -p.head,
        turn: -p.turn,
        roll: -p.roll,
        hands: flip(p.hands),
        elbows: [-p.elbows[1], -p.elbows[0]],
        wrists: [-p.wrists[1], -p.wrists[0]],
        fingers: [p.fingers[1], p.fingers[0]],
        feet: flip(p.feet),
        toes: [p.toes[1], p.toes[0]],
        ..*p
    }
}

/// Les poses d'une action, et l'instant où elle recommence. Rien si elle s'arrête sur la dernière.
type Ready = (Vec<Stance>, Option<f32>);

fn make(a: Act) -> Ready {
    let s = stand();
    match a {
        Act::Clap => {
            let open = Pose { crouch: 6.0, hands: [[-40.0, 96.0], [40.0, 96.0]], elbows: [-1.0, 1.0], fingers: [0.4, 0.4], wrists: [-18.0, 18.0], nod: -2.0, ..s };
            let shut = Pose { crouch: 11.0, hands: [[28.0, 84.0], [-28.0, 84.0]], nod: 3.0, ..open };
            (list(&[(0.0, open), (0.13, shut), (0.3, open)]), Some(0.0))
        }
        Act::Cheer => {
            let low = Pose { crouch: 26.0, hands: both(120.0, -60.0), elbows: [0.9, -0.9], fingers: [0.0, 0.0], nod: 5.0, ..s };
            let high = Pose { crouch: 0.0, y: -16.0, stretch: 1.05, hands: both(150.0, -196.0), elbows: [0.35, -0.35], nod: -10.0, toes: [-16.0, -16.0], ..low };
            (list(&[(0.0, low), (0.26, high), (0.52, low)]), Some(0.0))
        }
        Act::Dance => {
            let up = Pose { crouch: 0.0, stretch: 1.03, y: -8.0, hands: both(128.0, 60.0), elbows: [-0.9, 0.9], ..s };
            let one = Pose { crouch: 30.0, lean: 5.0, head: -9.0, turn: 0.25, hands: [[-70.0, 150.0], [190.0, -150.0]], elbows: [-1.0, -0.5], fingers: [0.0, 2.0], feet: [[-70.0, 0.0], [48.0, 0.0]], ..s };
            (list(&[(0.0, up), (0.25, one), (0.5, up), (0.75, mirrored(&one)), (1.0, up)]), Some(0.0))
        }
        Act::Explain => {
            let a = Pose { turn: 0.15, lean: 1.5, hands: [[-58.0, 210.0], [150.0, 60.0]], elbows: [-0.6, 0.9], fingers: [0.0, 0.8], wrists: [0.0, -20.0], head: 3.0, ..s };
            let b = Pose { turn: -0.12, hands: [[-140.0, 70.0], [140.0, 70.0]], elbows: [-0.9, 0.9], fingers: [0.8, 0.8], wrists: [20.0, -20.0], head: -3.0, nod: 3.0, crouch: 9.0, ..s };
            let c = Pose { turn: 0.1, hands: [[-96.0, 120.0], [118.0, -20.0]], elbows: [-0.9, 0.9], fingers: [0.3, 2.0], head: 2.0, nod: -4.0, ..s };
            (list(&[(0.0, a), (0.45, a), (0.85, b), (1.35, b), (1.7, c), (2.2, c), (2.7, a)]), Some(0.0))
        }
        Act::Think => {
            let a = Pose { head: 6.0, turn: 0.25, lean: 1.0, hands: [[70.0, 118.0], [18.0, 6.0]], elbows: [-0.95, -1.0], fingers: [0.0, 2.0], wrists: [0.0, 10.0], nod: -3.0, ..s };
            let b = Pose { head: 9.0, nod: 1.0, crouch: 7.0, ..a };
            (list(&[(0.0, a), (1.1, b), (2.2, a)]), Some(0.0))
        }
        Act::Shrug => {
            let up = Pose { crouch: 0.0, stretch: 1.03, head: 9.0, nod: 8.0, hands: both(172.0, 26.0), elbows: [-1.0, 1.0], fingers: [1.0, 1.0], wrists: [26.0, -26.0], ..s };
            (list(&[(0.0, s), (0.22, up), (1.1, Pose { head: 7.0, ..up }), (1.45, s), (2.1, s)]), None)
        }
        Act::Yes => {
            let down = Pose { nod: 20.0, crouch: 8.0, ..s };
            let up = Pose { nod: -9.0, ..s };
            (list(&[(0.0, up), (0.2, down), (0.42, up)]), Some(0.0))
        }
        Act::No => {
            let a = Pose { turn: 0.42, nod: 5.0, ..s };
            (list(&[(0.0, a), (0.26, Pose { turn: -0.42, ..a }), (0.52, a)]), Some(0.0))
        }
        Act::Pray => {
            let a = Pose { nod: 17.0, crouch: 6.0, hands: [[36.0, 92.0], [-36.0, 92.0]], elbows: [-1.0, 1.0], wrists: [-34.0, 34.0], ..s };
            (list(&[(0.0, a), (1.7, Pose { nod: 20.0, crouch: 10.0, ..a }), (3.4, a)]), Some(0.0))
        }
        Act::Sit => {
            // Par terre, les jambes devant lui.
            let down = Pose { crouch: 60.0, turn: 0.55, lean: -8.0, hands: [[-70.0, 170.0], [80.0, 130.0]], ..s };
            let on = Pose { crouch: 171.0, turn: 0.9, lean: -9.0, nod: 5.0, hands: [[-92.0, 198.0], [96.0, 168.0]], elbows: [-0.4, 0.5], feet: [[196.0, 0.0], [178.0, 0.0]], toes: [62.0, 62.0], ..s };
            let rest = Pose { nod: 0.0, lean: -6.0, ..on };
            (list(&[(0.0, s), (0.3, down), (0.72, on), (1.0, rest), (2.4, Pose { lean: -7.5, nod: 2.0, ..rest }), (3.8, rest)]), Some(1.0))
        }
        Act::Fall => {
            let lost = Pose { roll: 9.0, lean: -10.0, head: -12.0, hands: both(200.0, -90.0), elbows: [0.4, -0.4], fingers: [1.0, 1.0], feet: [[-42.0, 0.0], [90.0, -64.0]], ..s };
            let flat = Pose { roll: -88.0, y: -92.0, crouch: 0.0, hands: [[-140.0, 120.0], [150.0, 96.0]], elbows: [-0.3, 0.3], fingers: [1.0, 1.0], feet: both(56.0, 0.0), toes: [-20.0, -20.0], ..s };
            let up = Pose { roll: -80.0, y: -118.0, ..flat };
            (list(&[(0.0, s), (0.24, lost), (0.42, Pose { roll: -14.0, ..lost }), (0.72, flat), (0.84, up), (0.97, flat), (4.0, flat)]), None)
        }
        Act::Bow => {
            let low = Pose { nod: 34.0, crouch: 14.0, stretch: 0.96, hands: [[64.0, 128.0], [58.0, 224.0]], elbows: [-0.95, 0.55], ..s };
            (list(&[(0.0, s), (0.5, low), (1.1, low), (1.6, s), (2.2, s)]), None)
        }
        _ => (Vec::new(), None),
    }
}

const POSED: [Act; 12] = [Act::Clap, Act::Cheer, Act::Dance, Act::Explain, Act::Think, Act::Shrug, Act::Yes, Act::No, Act::Pray, Act::Sit, Act::Fall, Act::Bow];
static READY: LazyLock<Vec<Ready>> = LazyLock::new(|| POSED.iter().map(|a| make(*a)).collect());

/// Les poses de cette action prête, si elle en est faite.
pub(super) fn ready(a: Act) -> Option<&'static Ready> {
    READY.get(POSED.iter().position(|x| *x == a)?)
}
