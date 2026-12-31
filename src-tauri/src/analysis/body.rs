//! Elements of a mesh with their integration points.

use crate::elements::{Element, Point, Rule};

pub type Vector = [f64; 3];

/// xx, yy, zz, xy, xz, yz. A shear strain is half the change of the angle.
pub type Symmetric = [f64; 6];

/// Elements of one kind with the same integration points.
pub struct Group {
    pub element: &'static Element,
    pub rule: Rule,
    /// Their numbers in the run.
    pub numbers: Vec<u32>,
    /// The nodes of one element after the other, in the order of [`Element::nodes`].
    pub nodes: Vec<u32>,
}

/// Values at integration points are kept group by group, element by element, point by point.
pub struct Body {
    /// Of all nodes of the run, before any displacement or after it.
    pub places: Vec<Vector>,
    pub groups: Vec<Group>,
}

/// An integration point in the body.
pub struct AtPoint {
    /// The volume that it stands for. Negative in an element that is turned inside out, and for
    /// wedges with the older order of nodes of VTK.
    pub volume: f64,
    /// The shape function of each node of the element.
    pub shape: Vec<f64>,
    /// Their slopes along x, y and z.
    pub slopes: Vec<Vector>,
}

/// A point of the reference element, which is the same for all elements of a kind.
pub struct Inner {
    /// The shape function of each node.
    pub shape: Vec<f64>,
    /// Their slopes along the axes of the reference element.
    slopes: Vec<Vector>,
    weight: f64,
}

impl Inner {
    pub fn new(element: &Element, point: &Point) -> Self {
        Self {
            shape: element.shape(point.at),
            slopes: element.slopes(point.at),
            weight: point.weight,
        }
    }

    /// The volume of the point in an element with its nodes at `places`, and in `slopes` those of the
    /// shape functions along x, y and z. See [`AtPoint`].
    pub fn place(&self, places: &[Vector], slopes: &mut Vec<Vector>) -> Option<f64> {
        // Rows: x, y, z. Columns: the axes of the reference element.
        let mut jacobian = [[0.; 3]; 3];
        for (place, slope) in places.iter().zip(&self.slopes) {
            for (row, x) in jacobian.iter_mut().zip(place) {
                for (sum, s) in row.iter_mut().zip(slope) {
                    *sum += x * s;
                }
            }
        }
        let [a, b, c] = jacobian;
        // The rows of the inverse, transposed, times the determinant.
        let turned = [cross(b, c), cross(c, a), cross(a, b)];
        let determinant = dot(a, turned[0]);
        let size = [a, b, c].map(|row| dot(row, row).sqrt());
        if !determinant.is_finite() || determinant.abs() <= 1e-12 * size.iter().product::<f64>() {
            return None;
        }
        slopes.clear();
        let along = |s: &Vector| turned.map(|row| dot(row, *s) / determinant);
        slopes.extend(self.slopes.iter().map(along));
        Some(determinant * self.weight)
    }
}

impl AtPoint {
    /// `None` where the element has no volume, so that nothing can be said about slopes.
    pub fn new(element: &Element, point: &Point, places: &[Vector]) -> Option<Self> {
        let inner = Inner::new(element, point);
        let mut slopes = Vec::new();
        Some(Self {
            volume: inner.place(places, &mut slopes)?,
            shape: inner.shape,
            slopes,
        })
    }

    /// The change of a field along x, y and z, from its values at the nodes of the element.
    pub fn gradient(&self, values: impl IntoIterator<Item = f64>) -> Vector {
        let mut sum = [0.; 3];
        for (value, slope) in values.into_iter().zip(&self.slopes) {
            for (sum, s) in sum.iter_mut().zip(slope) {
                *sum += value * s;
            }
        }
        sum
    }
}

pub fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// With less strain than this the energies of all elastic laws are the same but for 0.3 %.
pub const SMALL_STRAIN: f64 = 1e-3;

/// The inverse of a matrix, transposed, times its determinant, and the determinant.
pub fn cofactors_of(f: &[Vector; 3]) -> ([Vector; 3], f64) {
    let turned = [cross(f[1], f[2]), cross(f[2], f[0]), cross(f[0], f[1])];
    (turned, dot(f[0], turned[0]))
}

pub fn plus(a: Vector, b: Vector) -> Vector {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `a + factor * b`.
pub fn plus_times(a: Vector, factor: f64, b: Vector) -> Vector {
    plus(a, times(factor, b))
}

pub fn minus(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn times(factor: f64, a: Vector) -> Vector {
    a.map(|x| factor * x)
}

pub fn length(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

pub fn mean(places: impl Iterator<Item = Vector>) -> Vector {
    let (mut sum, mut count) = ([0.0; 3], 0.0);
    for place in places {
        count += 1.0;
        sum = plus(sum, place);
    }
    sum.map(|x| x / count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not along the axes, and not the same for x, y and z.
    fn moved([x, y, z]: Vector) -> Vector {
        [
            3. + 2. * x + 0.3 * y,
            1. + y - 0.2 * z + 0.1 * x,
            0.5 * z + 0.4 * x,
        ]
    }

    #[test]
    fn volumes_and_slopes_are_those_of_the_body() {
        // The determinant of the matrix in `moved`.
        let growth = 2. * (0.5 - 0.) - 0.3 * (0.1 * 0.5 + 0.2 * 0.4);
        for (kind, count) in [
            (10, 1),
            (12, 1),
            (12, 8),
            (13, 6),
            (24, 4),
            (25, 8),
            (25, 27),
        ] {
            let element = Element::of(kind).unwrap();
            let places: Vec<Vector> = element.nodes.iter().map(|x| moved(*x)).collect();
            let mut volume = 0.;
            for point in &Rule::of_shape(kind, count).unwrap().points {
                let here = AtPoint::new(element, point, &places).unwrap();
                volume += here.volume;
                let field = places.iter().map(|x| 4. - x[0] + 5. * x[1] + 0.25 * x[2]);
                for (found, truth) in here.gradient(field).into_iter().zip([-1., 5., 0.25]) {
                    assert!((found - truth).abs() < 1e-12);
                }
                assert!((here.shape.iter().sum::<f64>() - 1.).abs() < 1e-12);
            }
            assert!((volume - growth * element.volume).abs() < 1e-12);
        }
    }

    #[test]
    fn a_flat_element_has_no_slopes_and_a_turned_one_a_negative_volume() {
        let element = Element::of(12).unwrap();
        let point = &Rule::of(12, 1, None).unwrap().points[0];
        let at = |change: fn(Vector) -> Vector| {
            let places: Vec<Vector> = element.nodes.iter().map(|x| change(*x)).collect();
            AtPoint::new(element, point, &places)
        };
        assert!(at(|[x, y, _]| [x, y, 1.]).is_none());
        assert!(at(|_| [2.; 3]).is_none());
        assert!((at(|[x, y, z]| [x, y, -z]).unwrap().volume + 8.).abs() < 1e-12);
        // The size of the body does not matter.
        assert!(at(|x| x.map(|x| 1e-9 * x)).is_some());
    }
}
