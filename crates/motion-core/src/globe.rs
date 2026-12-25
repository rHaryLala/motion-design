//! Le globe terrestre : terres émergées de Natural Earth, dessinées en points ou en aplats.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use tiny_skia::{Path, PathBuilder};

type V3 = [f32; 3];

fn sphere(lon: f32, lat: f32) -> V3 {
    let (lo, la) = (lon.to_radians(), lat.to_radians());
    [la.cos() * lo.sin(), -la.sin(), la.cos() * lo.cos()]
}

fn rings_deg() -> &'static Vec<Vec<(f32, f32)>> {
    static R: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
    R.get_or_init(|| {
        let mut words = include_bytes!("../assets/land.bin")
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]));
        let n = words.next().unwrap_or(0) as usize;
        (0..n)
            .map(|_| {
                let k = words.next().unwrap_or(0) as usize;
                (0..k)
                    .filter_map(|_| Some((words.next()? as f32 / 100.0, words.next()? as f32 / 100.0)))
                    .collect()
            })
            .collect()
    })
}

fn on_land(lon: f32, lat: f32) -> bool {
    let mut inside = false;
    for r in rings_deg() {
        for w in r.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if (y0 > lat) != (y1 > lat) && lon < (x1 - x0) * (lat - y0) / (y1 - y0) + x0 {
                inside = !inside;
            }
        }
    }
    inside
}

/// Points régulièrement répartis sur les terres.
fn dots() -> &'static Vec<V3> {
    static D: OnceLock<Vec<V3>> = OnceLock::new();
    D.get_or_init(|| {
        let mut out = Vec::new();
        let step = 2.4f32;
        let mut lat = -84.0f32;
        while lat < 84.0 {
            // Rangées parallèles, avec autant de points que la circonférence le permet.
            let n = (360.0 / step * lat.to_radians().cos()).round().max(1.0);
            for i in 0..n as u32 {
                let lon = -180.0 + 360.0 * i as f32 / n;
                if on_land(lon, lat) {
                    out.push(sphere(lon, lat));
                }
            }
            lat += step;
        }
        out
    })
}

/// Contours des terres, avec des points assez serrés pour épouser la sphère.
fn rings() -> &'static Vec<Vec<V3>> {
    static R: OnceLock<Vec<Vec<V3>>> = OnceLock::new();
    R.get_or_init(|| {
        rings_deg()
            .iter()
            .map(|r| {
                let mut out = Vec::new();
                for w in r.windows(2) {
                    let ((x0, y0), (x1, y1)) = (w[0], w[1]);
                    let n = ((x1 - x0).abs().max((y1 - y0).abs()) / 3.0).ceil().max(1.0);
                    for i in 0..n as u32 {
                        let k = i as f32 / n;
                        out.push(sphere(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k));
                    }
                }
                out
            })
            .collect()
    })
}

/// Orientation du globe : longitude de face et inclinaison, en degrés.
#[derive(Clone, Copy)]
pub struct View {
    sl: f32,
    cl: f32,
    st: f32,
    ct: f32,
}

impl View {
    pub fn new(lon: f32, lat: f32) -> View {
        let (sl, cl) = lon.to_radians().sin_cos();
        let (st, ct) = lat.to_radians().sin_cos();
        View { sl, cl, st, ct }
    }
    fn turn(&self, p: V3) -> V3 {
        let x = p[0] * self.cl - p[2] * self.sl;
        let z = p[0] * self.sl + p[2] * self.cl;
        // y vers le bas : une latitude positive amène le nord vers nous.
        [x, p[1] * self.ct + z * self.st, z * self.ct - p[1] * self.st]
    }
}

pub fn land_dots(v: View, r: f32, dot: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    let base = r * 0.0135 * dot;
    for p in dots() {
        let [x, y, z] = v.turn(*p);
        if z > 0.04 {
            b.push_circle(x * r, y * r, base * (0.35 + 0.65 * z.sqrt()));
        }
    }
    b.finish()
}

pub fn land_shapes(v: View, r: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    for ring in rings() {
        let pts: Vec<V3> = ring.iter().map(|p| v.turn(*p)).collect();
        if pts.iter().all(|p| p[2] < 0.0) {
            continue;
        }
        let mut first = true;
        let mut limb: Option<f32> = None;
        for p in &pts {
            // Un point caché est ramené sur le bord du disque, en suivant le cercle.
            let (x, y) = if p[2] >= 0.0 {
                limb = None;
                (p[0], p[1])
            } else {
                let a = p[1].atan2(p[0]);
                if let Some(prev) = limb {
                    let mut d = (a - prev).rem_euclid(TAU);
                    if d > PI {
                        d -= TAU;
                    }
                    let n = (d.abs() / 0.1) as u32;
                    for i in 1..=n {
                        let q = prev + d * i as f32 / (n + 1) as f32;
                        b.line_to(q.cos() * r, q.sin() * r);
                    }
                }
                limb = Some(a);
                (a.cos(), a.sin())
            };
            if first {
                b.move_to(x * r, y * r);
                first = false;
            } else {
                b.line_to(x * r, y * r);
            }
        }
        b.close();
    }
    b.finish()
}

/// Méridiens et parallèles, partie visible.
pub fn grid(v: View, r: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut line = |pts: &mut dyn Iterator<Item = V3>| {
        let mut pen = false;
        for p in pts {
            let [x, y, z] = v.turn(p);
            if z < 0.0 {
                pen = false;
            } else if pen {
                b.line_to(x * r, y * r);
            } else {
                b.move_to(x * r, y * r);
                pen = true;
            }
        }
    };
    for m in 0..12 {
        line(&mut (-40..=40).map(|i| sphere(m as f32 * 30.0, i as f32 * 2.25)));
    }
    for p in -2..=2 {
        line(&mut (0..=120).map(|i| sphere(i as f32 * 3.0, p as f32 * 30.0)));
    }
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_land_from_sea() {
        assert!(on_land(47.0, -19.0), "Madagascar");
        assert!(on_land(2.3, 47.0), "France");
        assert!(!on_land(-30.0, 30.0), "Atlantique");
        assert!(!on_land(70.0, -20.0), "océan Indien");
    }

    #[test]
    fn everything_stays_inside_the_disc() {
        for lon in [0.0, 90.0, 200.0] {
            let v = View::new(lon, 20.0);
            for p in [land_dots(v, 100.0, 1.0), land_shapes(v, 100.0), grid(v, 100.0)] {
                let b = p.unwrap().bounds();
                assert!(b.left() > -103.0 && b.right() < 103.0 && b.top() > -103.0, "{b:?}");
            }
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let v = View::new(0.0, 0.0);
        assert!(v.turn(sphere(0.0, 60.0))[1] < 0.0);
        assert!(v.turn(sphere(40.0, 0.0))[0] > 0.0);
        assert!(v.turn(sphere(90.0, 0.0))[2].abs() < 1e-5);
    }
}
