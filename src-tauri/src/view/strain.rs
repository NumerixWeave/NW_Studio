//! Whether a stored strain follows from the displacements beside it, in some elements of a mesh.
//!
//! The means over the points of an element are compared, so the order of the points does not matter.

/// Elements that are compared, from all parts of the mesh.
const COMPARED: usize = 100;
/// The two may differ by this part. An explicit run can store the displacements of one small step
/// later. Sums over steps are wrong by half and more.
const MOST_ERROR: f64 = 0.05;
/// Elements with less than this part of the largest strain do not count.
const STRAINED: f64 = 0.01;
/// The part of the elements that must agree. Eroded ones may not.
const ENOUGH: f64 = 0.8;

/// xx, yy, zz, xy, xz, yz. The shear is half the change of the angle.
pub type Six = [f64; 6];

const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];

/// Places of some of `count` things, spread over all of them.
pub fn spread(count: usize) -> impl Iterator<Item = usize> {
    let some = COMPARED.min(count);
    (0..some).map(move |n| n * count / some)
}

/// As a tensor, where each shear counts twice.
pub fn length(six: &Six) -> f64 {
    dot(six, six).sqrt()
}

pub fn dot(a: &Six, b: &Six) -> f64 {
    let of = |n: usize| if n < 3 { 1. } else { 2. } * a[n] * b[n];
    (0..6).map(of).sum()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Small,
    /// After Green and Lagrange.
    Green,
}

/// The means over an element.
#[derive(Debug, Clone, Copy)]
pub struct Pair {
    pub stored: Six,
    /// Of the displacement: the small strain, and what that of Green and Lagrange has in addition.
    small: Six,
    square: Six,
}

type Matrix = [[f64; 3]; 3];

/// Row by row, `None` for a matrix that has no inverse.
fn inverse(m: &Matrix) -> Option<Matrix> {
    let minor = |i: usize, j: usize| {
        let ([a, b], [c, d]) = ([(i + 1) % 3, (i + 2) % 3], [(j + 1) % 3, (j + 2) % 3]);
        m[a][c] * m[b][d] - m[a][d] * m[b][c]
    };
    let size: f64 = (0..3).map(|j| m[0][j] * minor(0, j)).sum();
    let is_usable = size.is_finite() && size != 0.0;
    is_usable.then(|| [0, 1, 2].map(|i| [0, 1, 2].map(|j| minor(j, i) / size)))
}

/// See [`Pair`].
fn strains(slopes: &[[f64; 3]], places: &[[f64; 3]], moved: &[[f64; 3]]) -> Option<[Six; 2]> {
    let by_reference = |rows: &[[f64; 3]]| -> Matrix {
        let sum = |i: usize, j: usize| {
            rows.iter()
                .zip(slopes)
                .map(|(row, by)| row[i] * by[j])
                .sum()
        };
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| sum(i, j)))
    };
    let (by, back) = (by_reference(moved), inverse(&by_reference(places))?);
    let gradient =
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| by[i][k] * back[k][j]).sum::<f64>()));
    let small = PAIRS.map(|(i, j)| 0.5 * (gradient[i][j] + gradient[j][i]));
    let square =
        PAIRS.map(|(i, j)| 0.5 * (0..3).map(|k| gradient[k][i] * gradient[k][j]).sum::<f64>());
    Some([small, square])
}

impl Pair {
    /// `slopes` are those of the shape functions at each point, `places` and `moved` the nodes and
    /// their displacements. `None` for an element without a volume.
    pub fn of(
        slopes: &[Vec<[f64; 3]>],
        places: &[[f64; 3]],
        moved: &[[f64; 3]],
        stored: impl Iterator<Item = Six>,
    ) -> Option<Self> {
        let mut pair = Self {
            stored: [0.; 6],
            small: [0.; 6],
            square: [0.; 6],
        };
        for (slopes, stored) in slopes.iter().zip(stored) {
            let [small, square] = strains(slopes, places, moved)?;
            for n in 0..6 {
                pair.stored[n] += stored[n];
                pair.small[n] += small[n];
                pair.square[n] += square[n];
            }
        }
        let count = slopes.len() as f64;
        for six in [&mut pair.stored, &mut pair.small, &mut pair.square] {
            six.iter_mut().for_each(|x| *x /= count);
        }
        Some(pair)
    }

    /// The square of the strain of Green and Lagrange, and its size times that of the part that is not
    /// linear in the displacement. That part is large where a body turns or deforms a lot.
    pub fn bent(&self) -> [f64; 2] {
        let green = length(&self.wanted(Kind::Green, 1.));
        [green * green, green * length(&self.square)]
    }

    /// The strain when the displacement is `factor` times as large.
    fn wanted(&self, kind: Kind, factor: f64) -> Six {
        let more = match kind {
            Kind::Small => 0.,
            Kind::Green => factor * factor,
        };
        [0, 1, 2, 3, 4, 5].map(|n| factor * self.small[n] + more * self.square[n])
    }
}

/// The pairs that count.
fn strained(pairs: &[Pair]) -> Vec<(&Pair, f64)> {
    let sizes = pairs.iter().map(|pair| (pair, length(&pair.stored)));
    let largest = sizes
        .clone()
        .fold(0.0, |most: f64, (_, size)| most.max(size));
    sizes
        .filter(|(_, size)| *size > STRAINED * largest)
        .collect()
}

fn are_enough(pairs: &[Pair], is_it: impl Fn(&Pair, f64) -> bool) -> bool {
    let all = strained(pairs);
    let good = all.iter().filter(|(pair, size)| is_it(pair, *size)).count();
    !all.is_empty() && good as f64 >= ENOUGH * all.len() as f64
}

/// The stored strain is that of the displacement, when this is `factor` times as large.
pub fn follows(pairs: &[Pair], kind: Kind, factor: f64) -> bool {
    are_enough(pairs, |pair, size| {
        let wanted = pair.wanted(kind, factor);
        let off = [0, 1, 2, 3, 4, 5].map(|n| wanted[n] - pair.stored[n]);
        length(&off) <= MOST_ERROR * size
    })
}

/// The stored strain is not nearly as large as that of the displacement. Another measure of the strain,
/// or one that has turned with the body, is.
pub fn is_far(pairs: &[Pair], factor: f64) -> bool {
    are_enough(pairs, |pair, size| {
        let ratio = length(&pair.wanted(Kind::Green, factor)) / size;
        !(0.8..=1.25).contains(&ratio)
    })
}
