// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! What a finite ground adds to the near field of given currents: the exact field it
//! reflects, surface wave included (FND-562).
//!
//! As in the Z fill ([`crate::sommerfeld`]), it is `K ×` the perfect ground's image, whose
//! field is closed however near the point ([`crate::farfield`]), plus a remainder that varies
//! on the scale of the distance to the image and is summed over a few points a segment.

use num_complex::Complex64;
use rayon::prelude::*;

use crate::constants::{C0, ETA0};
use crate::farfield::{sum_field, NearFieldPoint, Stretch};
use crate::sommerfeld::{
    complex_permittivity, ground_image_factor, remainder_resolves, ReflectedRemainder,
    RemainderField,
};
use crate::{GroundModel, Segment};

/// The points whose field over a finite ground is the wires' own alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WithoutReflection {
    /// Below the ground, where the field is the one that enters it.
    pub below: usize,
    /// Nearer a wire's image than the wire's radius: at the foot of a wire on the ground.
    pub at_foot: usize,
    /// Where the reflection's integrals are not resolved: far out, or nearer over a ground
    /// that conducts well with wire and point close to it.
    pub far: usize,
}

/// How many of `points` have no reflected field in what [`crate::near_e_field`] and
/// [`crate::near_h_field`] give.
pub fn points_without_reflection(
    segs: &[Segment],
    points: &[NearFieldPoint],
    freq_hz: f64,
    ground: &GroundModel,
) -> WithoutReflection {
    let mut n = WithoutReflection::default();
    let GroundModel::SimpleFiniteGround { eps_r, sigma } = *ground else {
        return n;
    };
    let zero = Complex64::new(0.0, 0.0);
    let whole: Vec<Stretch> = segs
        .iter()
        .map(|s| Stretch {
            from: s.start,
            u: s.direction,
            length: s.length,
            radius: s.radius,
            node: zero,
            slope: zero,
        })
        .collect();
    let over = Over::new(freq_hz, eps_r, sigma);
    for p in points {
        match over.reach(&whole, p) {
            Reach::Reflected => {}
            Reach::Below => n.below += 1,
            Reach::AtFoot => n.at_foot += 1,
            Reach::Far => n.far += 1,
        }
    }
    n
}

enum Reach {
    Reflected,
    Below,
    AtFoot,
    Far,
}

/// A ground at a frequency.
struct Over {
    ground: (f64, f64, f64),
    k0: f64,
    eps_c: Complex64,
}

/// One point of a stretch's current as a point `p` sees it: the level offset, the height sum
/// and the moment.
struct Seen {
    dx: f64,
    dy: f64,
    d: f64,
    u: [f64; 3],
    moment: Complex64,
}

impl Over {
    fn new(freq_hz: f64, eps_r: f64, sigma: f64) -> Self {
        Self {
            ground: (freq_hz, eps_r, sigma),
            k0: 2.0 * std::f64::consts::PI * freq_hz / C0,
            eps_c: complex_permittivity(freq_hz, eps_r, sigma),
        }
    }

    fn reach(&self, sts: &[Stretch], p: &NearFieldPoint) -> Reach {
        if p.z.is_nan() || p.z < 0.0 {
            return Reach::Below;
        }
        if sts.iter().any(|s| to_image(s, p) < s.radius) {
            return Reach::AtFoot;
        }
        let resolved = |s: &Stretch| {
            [0.0, s.length].iter().all(|&t| {
                let at = along(s, t);
                let rho = (p.x - at[0]).hypot(p.y - at[1]);
                remainder_resolves(rho, (p.z + at[2]).max(s.radius), self.k0, self.eps_c)
            })
        };
        if sts.iter().all(resolved) {
            Reach::Reflected
        } else {
            Reach::Far
        }
    }

    /// The points the remainder is summed over for one point: three a piece, the pieces no
    /// longer than half the way to the image.
    fn seen(&self, sts: &[Stretch], p: &NearFieldPoint) -> Vec<Seen> {
        const GAUSS: [(f64, f64); 3] = [
            (-0.774_596_669_241_483_4, 5.0 / 18.0),
            (0.0, 8.0 / 18.0),
            (0.774_596_669_241_483_4, 5.0 / 18.0),
        ];
        let mut all = Vec::with_capacity(3 * sts.len());
        for s in sts {
            let pieces = (2.0 * s.length / to_image(s, p)).ceil().clamp(1.0, 256.0);
            let step = s.length / pieces;
            for i in 0..pieces as usize {
                for (x, w) in GAUSS {
                    let t = (i as f64 + 0.5 + 0.5 * x) * step;
                    let at = along(s, t);
                    let (sin, cos) = (self.k0 * t).sin_cos();
                    all.push(Seen {
                        dx: p.x - at[0],
                        dy: p.y - at[1],
                        d: p.z + at[2],
                        u: s.u,
                        moment: (s.node * cos + s.slope * sin) * (w * step),
                    });
                }
            }
        }
        all
    }

    /// The remainder's field, from a table of its integrals where that takes fewer of them
    /// than the points themselves do.
    fn remainder(&self, seen: &[Vec<Seen>], field: RemainderField) -> Vec<[Complex64; 3]> {
        let all = || seen.iter().flatten();
        let pairs = all().count();
        let (lo, hi, rho) = all().fold((f64::INFINITY, 0.0_f64, 0.0_f64), |(lo, hi, rho), s| {
            (lo.min(s.d), hi.max(s.d), rho.max(s.dx.hypot(s.dy)))
        });
        let table = (pairs > 0 && ReflectedRemainder::node_count(self.k0, lo, hi, rho) < pairs)
            .then(|| ReflectedRemainder::of(field, self.ground, lo, hi, rho));
        let six = |s: &Seen| {
            let rho = s.dx.hypot(s.dy);
            match &table {
                Some(t) => t.six(rho, s.d),
                None => field.six(rho, s.d, self.k0, self.eps_c),
            }
        };
        seen.par_iter()
            .map(|of_point| {
                let parts: Vec<[Complex64; 3]> = of_point
                    .par_iter()
                    .with_min_len(if table.is_some() { usize::MAX } else { 1 })
                    .map(|s| {
                        let six = six(s);
                        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|o| {
                            // The kernels carry the impedance's sign, the field's negative.
                            -field.project(s.u, o, s.dx, s.dy, &six, self.k0) * s.moment
                        })
                    })
                    .collect();
                // In order, so that the sum does not depend on the threads.
                parts.iter().fold([Complex64::new(0.0, 0.0); 3], |a, b| {
                    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
                })
            })
            .collect()
    }
}

fn along(s: &Stretch, t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| s.from[i] + t * s.u[i])
}

/// How far `p` is from the image of `s` in the ground.
fn to_image(s: &Stretch, p: &NearFieldPoint) -> f64 {
    let seen = [p.x, p.y, -p.z];
    let t = [0, 1, 2].map(|i| (seen[i] - s.from[i]) * s.u[i]);
    let at = along(s, t.iter().sum::<f64>().clamp(0.0, s.length));
    [0, 1, 2]
        .map(|i| (seen[i] - at[i]).powi(2))
        .iter()
        .sum::<f64>()
        .sqrt()
}

/// The field a finite ground reflects of the currents `sts` at each of `points`; zero over
/// any other ground and where [`points_without_reflection`] counts one.
pub(crate) fn reflected(
    sts: &[Stretch],
    points: &[NearFieldPoint],
    freq_hz: f64,
    ground: &GroundModel,
    field: RemainderField,
) -> Vec<[Complex64; 3]> {
    let zero = [Complex64::new(0.0, 0.0); 3];
    let GroundModel::SimpleFiniteGround { eps_r, sigma } = *ground else {
        return vec![zero; points.len()];
    };
    let over = Over::new(freq_hz, eps_r, sigma);
    // Mirrored, the current runs the other way but for its upright part, which the mirror
    // turned already.
    let images: Vec<Stretch> = sts
        .iter()
        .map(|s| Stretch {
            from: [s.from[0], s.from[1], -s.from[2]],
            u: [s.u[0], s.u[1], -s.u[2]],
            node: -s.node,
            slope: -s.slope,
            ..*s
        })
        .collect();
    let seen: Vec<Vec<Seen>> = points
        .par_iter()
        .map(|p| match over.reach(sts, p) {
            Reach::Reflected => over.seen(sts, p),
            _ => Vec::new(),
        })
        .collect();
    let remainder = over.remainder(&seen, field);
    let factor = ground_image_factor(freq_hz, eps_r, sigma);
    let scale = 1.0 / (4.0 * std::f64::consts::PI);
    points
        .par_iter()
        .zip(&seen)
        .zip(remainder)
        .map(|((p, seen), rest)| {
            if seen.is_empty() {
                return zero;
            }
            let image = match field {
                RemainderField::Electric => sum_field(&images, p, over.k0, scale * ETA0, |f| f.0),
                RemainderField::Magnetic => sum_field(&images, p, over.k0, scale, |f| f.1),
            };
            [0, 1, 2].map(|i| factor * image[i] + rest[i])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A current cut in eight reflects the field it does whole, at points on the ground right
    /// under it and a few of its heights away: the points it is summed over follow the
    /// distance to its image, not its length.
    #[test]
    fn a_stretch_near_its_image_reflects_what_its_parts_do() {
        let c = Complex64::new;
        let k0 = 2.0 * std::f64::consts::PI * 29.9e6 / C0;
        let (node, slope) = (c(1.0, 0.2), c(-0.3, 0.5));
        let whole = Stretch {
            from: [0.0, 0.0, 0.02],
            u: [0.6, 0.0, 0.8],
            length: 0.5,
            radius: 1e-3,
            node,
            slope,
        };
        let parts: Vec<Stretch> = (0..8)
            .map(|i| {
                let at = i as f64 * whole.length / 8.0;
                let (sin, cos) = (k0 * at).sin_cos();
                Stretch {
                    from: along(&whole, at),
                    length: whole.length / 8.0,
                    node: node * cos + slope * sin,
                    slope: slope * cos - node * sin,
                    ..whole
                }
            })
            .collect();
        let points = [[0.0, 0.0, 0.0], [0.02, 0.01, 0.0], [0.1, 0.0, 0.03]]
            .map(|[x, y, z]| NearFieldPoint { x, y, z });
        let ground = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };
        for field in [RemainderField::Electric, RemainderField::Magnetic] {
            let of = |sts: &[Stretch]| reflected(sts, &points, 29.9e6, &ground, field);
            for (a, b) in of(std::slice::from_ref(&whole)).iter().zip(of(&parts)) {
                let size = |v: [Complex64; 3]| v.iter().map(|x| x.norm()).sum::<f64>();
                let off = size([0, 1, 2].map(|i| a[i] - b[i])) / size(b);
                eprintln!("{field:?}: {off:.1e}");
                // Right under a wire this low most of H's is the table's; summed over the
                // integrals themselves it is 1.4e-5.
                let most = match field {
                    RemainderField::Electric => 1e-5,
                    RemainderField::Magnetic => 3e-3,
                };
                assert!(off < most, "{field:?}: {off:.1e}");
            }
        }
    }

    /// The table of the magnetic integrals gives the integrals themselves, down to an offset
    /// of a hundredth of the height sum, where it leans on the parity of `J1`.
    #[test]
    fn the_magnetic_table_reproduces_its_integrals() {
        let (f, eps_r, sigma) = (29.9e6, 13.0, 0.005);
        let over = Over::new(f, eps_r, sigma);
        let field = RemainderField::Magnetic;
        let table = ReflectedRemainder::of(field, over.ground, 0.05, 10.0, 30.0);
        for d in [0.05, 0.13, 0.9, 4.0, 10.0] {
            for rho in [0.01 * d, 0.2 * d, d, 1.7, 9.0, 30.0] {
                let (got, want) = (table.six(rho, d), field.six(rho, d, over.k0, over.eps_c));
                let largest = want.iter().map(|v| v.norm()).fold(0.0, f64::max);
                for i in 0..6 {
                    let off = (got[i] - want[i]).norm() / largest;
                    eprintln!("table ρ {rho} d {d} six[{i}]: {off:.1e}");
                    assert!(off < 2e-3, "ρ {rho} d {d} six[{i}]: {off:.1e}");
                }
            }
        }
    }
}
