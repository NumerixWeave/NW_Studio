//! Known fields around the tip of a straight crack in an isotropic linear elastic body.
//!
//! Axes: 1 is the direction of growth, 2 the normal of the crack plane, 3 runs along the front.
//! The angle goes from -pi to pi, and the crack lies at both ends.
//! Modes I to III: M. L. Williams, J. Appl. Mech. 24 (1957), as in T. L. Anderson, Fracture
//! Mechanics, table 2.2. The line force: Nakamura and Parks, Int. J. Solids Struct. 29 (1992).

use std::f64::consts::PI;

/// Rows: the component. Columns: the direction of the derivative, or of the face for a stress.
pub type Matrix = [[f64; 3]; 3];

/// Isotropic and linear elastic.
#[derive(Debug, Clone, Copy)]
pub struct Material {
    /// Young's modulus.
    pub young: f64,
    /// Poisson's ratio.
    pub poisson: f64,
    /// For a thin sheet that is free to change its thickness. Otherwise the strain along the front
    /// is taken as zero in the relation between J and K, as inside a thick part.
    pub is_plane_stress: bool,
}

impl Material {
    pub fn shear(&self) -> f64 {
        self.young / (2. * (1. + self.poisson))
    }

    /// `E'` in `J = (KI² + KII²) / E' + KIII² / 2G`.
    pub fn plane(&self) -> f64 {
        match self.is_plane_stress {
            true => self.young,
            false => self.young / (1. - self.poisson * self.poisson),
        }
    }

    /// Kolosov's constant.
    pub fn kappa(&self) -> f64 {
        match self.is_plane_stress {
            true => (3. - self.poisson) / (1. + self.poisson),
            false => 3. - 4. * self.poisson,
        }
    }

    pub fn j_of(&self, k: [f64; 3]) -> f64 {
        (k[0] * k[0] + k[1] * k[1]) / self.plane() + k[2] * k[2] / (2. * self.shear())
    }

    /// Half of stress times strain, for the strain that belongs to the stress.
    pub fn energy(&self, stress: &Matrix) -> f64 {
        let trace = stress[0][0] + stress[1][1] + stress[2][2];
        let square: f64 = stress.iter().flatten().map(|s| s * s).sum();
        ((1. + self.poisson) * square - self.poisson * trace * trace) / (2. * self.young)
    }

    /// The stress for a gradient of the displacement.
    pub fn stress(&self, gradient: &Matrix) -> Matrix {
        let trace = gradient[0][0] + gradient[1][1] + gradient[2][2];
        let pressure = 2. * self.shear() * self.poisson / (1. - 2. * self.poisson) * trace;
        [0, 1, 2].map(|i| {
            [0, 1, 2].map(|j| {
                let both = self.shear() * (gradient[i][j] + gradient[j][i]);
                both + if i == j { pressure } else { 0. }
            })
        })
    }
}

/// A field that satisfies equilibrium, with free crack faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Field {
    /// Opening, sliding or tearing (0, 1, 2) with a stress intensity factor of one.
    Mode(usize),
    /// A force of one per length of the front, at the front, in the direction of growth.
    LineForce,
}

/// The four fields that stand for KI, KII, KIII and the T-stress.
pub const FIELDS: [Field; 4] = [
    Field::Mode(0),
    Field::Mode(1),
    Field::Mode(2),
    Field::LineForce,
];

impl Field {
    /// The displacement gradient and the stress at a place.
    pub fn at(self, material: &Material, x: f64, y: f64) -> (Matrix, Matrix) {
        let (r, angle) = (x.hypot(y), y.atan2(x));
        let (sin, cos) = angle.sin_cos();
        // The displacement, by the distance and by the angle divided by the distance.
        let (by_r, by_angle) = match self {
            Self::Mode(mode) => {
                let (shape, slope) = mode_shape(mode, material.kappa(), angle);
                let size = 1. / (2. * material.shear() * (2. * PI * r).sqrt());
                (shape.map(|u| 0.5 * size * u), slope.map(|u| size * u))
            }
            Self::LineForce => {
                let (kappa, size) = (material.kappa(), 1. / (8. * PI * material.shear() * r));
                let double = (2. * angle).sin_cos();
                (
                    [-(kappa + 1.) * size, 0., 0.],
                    [
                        -2. * double.0 * size,
                        (2. * double.1 - (kappa - 1.)) * size,
                        0.,
                    ],
                )
            }
        };
        let mut gradient = [0, 1, 2].map(|i| {
            [
                cos * by_r[i] - sin * by_angle[i],
                sin * by_r[i] + cos * by_angle[i],
                0.,
            ]
        });
        // In a thin sheet the thickness follows from no stress across it.
        if material.is_plane_stress {
            let ratio = material.poisson / (1. - material.poisson);
            gradient[2][2] = -ratio * (gradient[0][0] + gradient[1][1]);
        }
        (gradient, material.stress(&gradient))
    }
}

/// The displacement of a mode is `K / 2G * sqrt(r / 2 pi)` times this. Also its derivative by the
/// angle.
fn mode_shape(mode: usize, kappa: f64, angle: f64) -> ([f64; 3], [f64; 3]) {
    let ((s, c), (sin, cos)) = ((0.5 * angle).sin_cos(), angle.sin_cos());
    match mode {
        0 => (
            [c * (kappa - cos), s * (kappa - cos), 0.],
            [
                c * sin - 0.5 * s * (kappa - cos),
                s * sin + 0.5 * c * (kappa - cos),
                0.,
            ],
        ),
        1 => (
            [s * (kappa + 2. + cos), -c * (kappa - 2. + cos), 0.],
            [
                0.5 * c * (kappa + 2. + cos) - s * sin,
                0.5 * s * (kappa - 2. + cos) + c * sin,
                0.,
            ],
        ),
        _ => ([0., 0., 4. * s], [0., 0., 2. * c]),
    }
}

/// The displacement of a mode for a stress intensity factor of one.
#[cfg(test)]
pub fn displacement(mode: usize, material: &Material, x: f64, y: f64) -> [f64; 3] {
    let size = (x.hypot(y) / (2. * PI)).sqrt() / (2. * material.shear());
    mode_shape(mode, material.kappa(), y.atan2(x))
        .0
        .map(|u| size * u)
}

/// The stress intensity factors for a jump of the displacement between the crack faces, the side
/// of the normal minus the other, at a distance behind the front.
pub fn from_opening(material: &Material, jump: [f64; 3], distance: f64) -> [f64; 3] {
    let factor = material.shear() * (2. * PI / distance).sqrt();
    let plane = factor / (material.kappa() + 1.);
    // Mode I opens along the normal, mode II slides along the growth.
    [plane * jump[1], plane * jump[0], 0.25 * factor * jump[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f64 = 1e-5;

    fn materials() -> [Material; 2] {
        [false, true].map(|is_plane_stress| Material {
            young: 200.,
            poisson: 0.3,
            is_plane_stress,
        })
    }

    #[test]
    fn gradients_are_those_of_the_displacement() {
        for material in materials() {
            for mode in 0..3 {
                for (x, y) in [(0.3, 0.4), (-0.6, 0.2), (-0.5, -0.7)] {
                    let (gradient, _) = Field::Mode(mode).at(&material, x, y);
                    let at = |x, y| displacement(mode, &material, x, y);
                    for (i, row) in gradient.iter().enumerate() {
                        let by_x = (at(x + STEP, y)[i] - at(x - STEP, y)[i]) / (2. * STEP);
                        let by_y = (at(x, y + STEP)[i] - at(x, y - STEP)[i]) / (2. * STEP);
                        assert!((row[0] - by_x).abs() < 1e-9);
                        assert!((row[1] - by_y).abs() < 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn fields_are_in_equilibrium_and_leave_the_crack_faces_free() {
        for material in materials() {
            for field in FIELDS {
                let stress = |x, y| field.at(&material, x, y).1;
                for (x, y) in [(0.3, 0.4), (-0.6, 0.2), (-0.5, -0.7)] {
                    for i in 0..3 {
                        let by_x = stress(x + STEP, y)[i][0] - stress(x - STEP, y)[i][0];
                        let by_y = stress(x, y + STEP)[i][1] - stress(x, y - STEP)[i][1];
                        assert!(((by_x + by_y) / (2. * STEP)).abs() < 1e-7);
                    }
                }
                for side in [1e-14, -1e-14] {
                    let on_face = stress(-0.5, side);
                    assert!((0..3).all(|i| on_face[i][1].abs() < 1e-10));
                }
            }
        }
    }

    /// The definition of the factors: the stress ahead of the front is `K / sqrt(2 pi r)`.
    #[test]
    fn a_factor_of_one_gives_the_stress_ahead_and_the_opening_behind() {
        for material in materials() {
            for (mode, row) in [(0, 1), (1, 0), (2, 2)] {
                let (_, stress) = Field::Mode(mode).at(&material, 0.2, 0.);
                assert!((stress[row][1] * (2. * PI * 0.2).sqrt() - 1.).abs() < 1e-12);
                let above = displacement(mode, &material, -0.2, 0.);
                let below = displacement(mode, &material, -0.2, -0.);
                let jump = [0, 1, 2].map(|i| above[i] - below[i]);
                let found = from_opening(&material, jump, 0.2);
                for (other, k) in found.into_iter().enumerate() {
                    assert!((k - f64::from(u8::from(other == mode))).abs() < 1e-12);
                }
            }
        }
    }

    /// The force on a circle around the front holds the line force in balance.
    #[test]
    fn the_line_force_is_one() {
        for material in materials() {
            let count = 2000;
            let mut sum = [0.; 2];
            for i in 0..count {
                let angle = -PI + (f64::from(i) + 0.5) * 2. * PI / f64::from(count);
                let (sin, cos) = angle.sin_cos();
                let (_, stress) = Field::LineForce.at(&material, 0.7 * cos, 0.7 * sin);
                for (sum, row) in sum.iter_mut().zip(stress) {
                    *sum += (row[0] * cos + row[1] * sin) * 0.7 * 2. * PI / f64::from(count);
                }
            }
            assert!((sum[0] + 1.).abs() < 1e-6 && sum[1].abs() < 1e-9);
        }
    }
}
