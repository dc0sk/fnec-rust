// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! [`FactoredSquare`] on matrices made here; the antennas it solves are in
//! `hallen_linear_direct_tests.rs`.

use super::*;

/// A pseudo-random sequence (xorshift): each value in −1 to 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    fn value(&mut self) -> Complex64 {
        Complex64::new(self.next(), self.next())
    }

    fn vector(&mut self, n: usize) -> Vec<Complex64> {
        (0..n).map(|_| self.value()).collect()
    }

    fn matrix(&mut self, n: usize) -> Vec<Vec<Complex64>> {
        (0..n).map(|_| self.vector(n)).collect()
    }

    /// A power of ten between −`span` and `span`.
    fn grade(&mut self, span: f64) -> f64 {
        10f64.powf(span * self.next())
    }
}

fn times(m: &[Vec<Complex64>], x: &[Complex64]) -> Vec<Complex64> {
    m.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}

/// The largest error of an unknown, of the largest unknown.
fn off(got: &[Complex64], want: &[Complex64]) -> f64 {
    let size = want.iter().fold(0.0_f64, |t, v| t.max(v.norm()));
    let d = |(a, b): (&Complex64, &Complex64)| (a - b).norm();
    got.iter().zip(want).map(d).fold(0.0, f64::max) / size
}

/// The sizes at which a block begins, ends and is alone.
const SIZES: [usize; 8] = [
    1,
    2,
    BLOCK - 1,
    BLOCK,
    BLOCK + 1,
    2 * BLOCK,
    2 * BLOCK + 1,
    5 * BLOCK + 7,
];

/// The solution is the one the right side was made from, for a random matrix; for one whose
/// rows and columns are graded over eight decades; and for a dominant diagonal with its rows
/// in another order, which has no usable pivot on the diagonal (FND-254).
#[test]
fn a_known_solution_comes_back() {
    let mut noise = Noise(0x5eed);
    for n in SIZES {
        let x = noise.vector(n);
        let random = noise.matrix(n);
        let rows: Vec<f64> = (0..n).map(|_| noise.grade(4.0)).collect();
        let cols: Vec<f64> = (0..n).map(|_| noise.grade(4.0)).collect();
        let graded: Vec<Vec<Complex64>> = random
            .iter()
            .zip(&rows)
            .map(|(row, r)| row.iter().zip(&cols).map(|(v, c)| v * r * c).collect())
            .collect();
        // Row `i` is the diagonal's row `n − 1 − i` of a matrix that is 1 + 1e-14 noise.
        let permuted: Vec<Vec<Complex64>> = (0..n)
            .map(|i| {
                let mut row: Vec<Complex64> = noise.vector(n).iter().map(|v| v * 1e-14).collect();
                row[n - 1 - i] += 1.0;
                row
            })
            .collect();
        // The graded matrix's unknowns are graded against its columns, or the largest of
        // them would be all that is judged.
        let graded_x: Vec<Complex64> = x.iter().zip(&cols).map(|(v, c)| v / c).collect();
        for (name, m, x, unscale) in [
            ("random", random, &x, vec![1.0; n]),
            ("graded", graded, &graded_x, cols),
            ("permuted", permuted, &x, vec![1.0; n]),
        ] {
            let y = times(&m, x);
            let got = FactoredSquare::new(m)
                .and_then(|f| f.solve(&y))
                .expect("solves");
            let of = |v: &[Complex64]| -> Vec<Complex64> {
                v.iter().zip(&unscale).map(|(a, s)| a * s).collect()
            };
            let e = off(&of(&got), &of(x));
            println!("{name} {n}: {e:.1e}");
            assert!(e < 1e-10, "{name} {n}: {e:e}");
        }
    }
}

/// The blocks are the plain elimination, column by column, to the last bit: every entry has
/// the same terms taken off it in the same order. The smallest pivot is the whole matrix's,
/// wherever it stands.
#[test]
fn the_blocks_are_the_plain_elimination() {
    /// Doolittle's elimination of an equilibrated matrix: its rows, their order, and the
    /// smallest and largest pivot.
    fn plain(mut a: Vec<Vec<Complex64>>) -> (Vec<Complex64>, Vec<usize>, [f64; 2]) {
        let n = a.len();
        let mut order: Vec<usize> = (0..n).collect();
        let mut pivots = [f64::INFINITY, 0.0_f64];
        for c in 0..n {
            let size = (c..n).fold(0.0_f64, |t, r| t.max(a[r][c].norm()));
            let at = (c..n).find(|&r| a[r][c].norm() == size).expect("a pivot");
            pivots = [pivots[0].min(size), pivots[1].max(size)];
            a.swap(c, at);
            order.swap(c, at);
            let (above, below) = a.split_at_mut(c + 1);
            for r in below {
                let f = r[c] / above[c][c];
                r[c] = f;
                for j in c + 1..n {
                    r[j] -= f * above[c][j];
                }
            }
        }
        (a.concat(), order, pivots)
    }
    let mut noise = Noise(0xb10c);
    let mut smallest_in = Vec::new();
    for n in SIZES {
        // A weak column in the first block, the middle one or the last.
        for weak in [0, n / 2, n - 1] {
            let mut m = noise.matrix(n);
            if n > 2 {
                // Nearly the neighbour's: its pivot is what is left of it.
                let near = (weak + 1) % n;
                m.iter_mut()
                    .for_each(|r| r[weak] = r[near] + r[weak] * 1e-6);
            }
            let mut a = m.concat();
            let mut order: Vec<usize> = (0..n).collect();
            let pivots = eliminate(&mut a, n, &mut order).expect("factors");
            let (want, want_order, want_pivots) = plain(m);
            assert_eq!(order, want_order, "{n}");
            assert!(a == want, "{n}: the factors differ");
            assert_eq!(pivots, want_pivots, "{n}");
            let at = (0..n).find(|&c| a[c * n + c].norm() == pivots[0]);
            smallest_in.push(at.expect("a diagonal entry") / BLOCK);
        }
    }
    // Entries of ±1 tie at every first pivot: the row of lower index is taken.
    let n = BLOCK + 1;
    let signs: Vec<Vec<Complex64>> = noise
        .matrix(n)
        .iter()
        .map(|r| {
            let sign = |v: &Complex64| Complex64::new(v.re.signum(), 0.0);
            r.iter().map(sign).collect()
        })
        .collect();
    let mut a = signs.concat();
    let mut order: Vec<usize> = (0..n).collect();
    eliminate(&mut a, n, &mut order).expect("factors");
    let (want, want_order, _) = plain(signs);
    assert_eq!(order, want_order, "ties");
    assert!(a == want, "ties: the factors differ");
    println!("blocks of the smallest pivot: {smallest_in:?}");
    // The check of the smallest pivot is of something: it stands in a first block, in a last
    // one and between them.
    assert!([0, 1, 2, 5].iter().all(|b| smallest_in.contains(b)));
}

/// A column's scale is taken off before a row reads its largest entry (FND-519): columns
/// graded by powers of two, which round nothing, leave the pivots and the unknowns' digits
/// as they were. A row's scale is divided out of the right side.
#[test]
fn the_scale_of_a_column_changes_no_pivot() {
    let mut noise = Noise(0xc01);
    let n = 2 * BLOCK + 5;
    let (m, y) = (noise.matrix(n), noise.vector(n));
    let bare = FactoredSquare::new(m.clone()).expect("factors");
    let x = bare.solve(&y).expect("solves");
    // One column of 2⁴⁰, as a large load makes it, and the others over 2^±20.
    let grades: Vec<f64> = (0..n)
        .map(|c| match c {
            7 => 40.0,
            _ => (20.0 * noise.next()).round(),
        })
        .map(f64::exp2)
        .collect();
    let mut graded = m.clone();
    for row in &mut graded {
        row.iter_mut().zip(&grades).for_each(|(v, g)| *v *= g);
    }
    let f = FactoredSquare::new(graded).expect("factors");
    assert_eq!(f.pivot_ratio().to_bits(), bare.pivot_ratio().to_bits());
    let got = f.solve(&y).expect("solves");
    assert!(got
        .iter()
        .zip(&x)
        .zip(&grades)
        .all(|((a, b), g)| a * g == *b));
    assert!(bare.pivot_ratio() > 1e-6, "{:e}", bare.pivot_ratio());
}

/// A singular matrix is refused where elimination meets the zero, and a zero row or column
/// at once. A matrix that is no square, or a right side of another length, is refused.
#[test]
fn a_singular_matrix_is_refused() {
    let n = BLOCK + 3;
    let zero = Complex64::new(0.0, 0.0);
    let mut noise = Noise(0x51);
    let good = noise.matrix(n);
    let singular =
        |m: Vec<Vec<Complex64>>| matches!(FactoredSquare::new(m), Err(SolveError::Singular));
    let mut twice = good.clone();
    twice[n - 1] = twice[3].clone();
    assert!(singular(twice), "two rows the same");
    let mut row = good.clone();
    row[5].fill(zero);
    assert!(singular(row), "a zero row");
    let mut column = good.clone();
    column.iter_mut().for_each(|r| r[5] = zero);
    assert!(singular(column), "a zero column");
    let mut short = good.clone();
    short.pop();
    let short = FactoredSquare::new(short).err();
    assert!(matches!(short, Some(SolveError::DimensionMismatch { .. })));
    let f = FactoredSquare::new(good).expect("factors");
    let short = f.solve(&vec![zero; n - 1]).err();
    assert!(matches!(short, Some(SolveError::DimensionMismatch { .. })));
    // A value that is no number is none in the answer either.
    let mut nan = noise.matrix(n);
    nan[n - 2][1] = Complex64::new(f64::NAN, 0.0);
    let x = FactoredSquare::new(nan).and_then(|f| f.solve(&vec![Complex64::new(1.0, 0.0); n]));
    assert!(x.map_or(true, |x| x.iter().any(|v| v.re.is_nan())));
}

/// The factors, the ratio of the pivots and the solution are the same bits on 1, 4, 7 and 32
/// threads, on a matrix large enough for every parallel step.
#[test]
fn the_thread_count_changes_no_bit() {
    let mut noise = Noise(0x7ead);
    let n = 1021;
    let (m, y) = (noise.matrix(n), noise.vector(n));
    let on = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build();
        pool.expect("a pool").install(|| {
            assert_eq!(rayon::current_num_threads(), threads);
            let f = FactoredSquare::new(m.clone()).expect("factors");
            let x = f.solve(&y).expect("solves");
            let bits = |v: &[Complex64]| -> Vec<[u64; 2]> {
                v.iter().map(|c| [c.re.to_bits(), c.im.to_bits()]).collect()
            };
            (bits(&f.lu), f.pivot_ratio().to_bits(), bits(&x))
        })
    };
    let one = on(1);
    for threads in [4, 7, 32] {
        assert!(on(threads) == one, "{threads} threads");
    }
}

/// A column of entries too small to square is a column, not a zero: at 1e-200 MHz a Hallén
/// system has one, and it was called singular. A matrix that is not finite is not singular
/// either: its solution is not finite, which every reader of currents refuses by name.
#[test]
fn a_column_is_not_zero_for_being_tiny_and_not_singular_for_being_infinite() {
    let c = |re: f64| Complex64::new(re, 0.0);
    for size in [1e-206, 1e-160, 1e206] {
        let m = vec![vec![c(1.0), c(size)], vec![c(1.0), c(-size)]];
        let f = FactoredSquare::new(m).expect("two independent columns");
        let x = f.solve(&[c(3.0), c(1.0)]).expect("solves");
        let off = (x[0] - 2.0).norm().max((x[1] * size - 1.0).norm());
        assert!(off < 1e-14, "{size:e}: {x:?}");
        assert!(f.pivot_ratio() > 0.1, "{size:e}");
    }
    for bad in [f64::INFINITY, f64::NAN] {
        let m = vec![vec![c(bad), c(1.0)], vec![c(1.0), c(1.0)]];
        let f = FactoredSquare::new(m).expect("no verdict on it");
        let x = f.solve(&[c(1.0), c(1.0)]).expect("a solution");
        assert!(x.iter().any(|v| !v.is_finite()), "{bad}: {x:?}");
    }
}
