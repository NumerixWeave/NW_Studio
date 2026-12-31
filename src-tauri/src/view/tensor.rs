//! Numbers that do not depend on the axes: invariants and principal values of stresses and strains.
//!
//! Tension is positive. They are offered only where the index says that a field is a stress or a
//! strain, because the formulas differ, and for a strain only where it names the kind of its shear
//! components, because a wrong guess doubles or halves them.

use super::field::Reduce;
use super::index::Field;
use super::recovery::axes_of;

/// An equivalent stress below this part of the largest component is rounding, and a ratio with it
/// would be noise. Arrays of 32 bits have seven digits.
const NOTHING: f64 = 1e-6;

/// A tensor counts as symmetric when xy and yx, and the other two pairs, differ by no more than this
/// part of its largest component.
const UNEVEN: f64 = 1e-4;

/// xx, yy, zz, xy, yz and xz, with half the change of the angle as the shear of a strain.
type Six = [f64; 6];

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Invariant {
    LargestPrincipal,
    MiddlePrincipal,
    SmallestPrincipal,
    Tresca,
    LargestShear,
    MeanStress,
    Pressure,
    SignedMises,
    Triaxiality,
    LodeParameter,
    OctahedralShear,
    J2,
    J3,
    EquivalentStrain,
    /// As the change of an angle.
    LargestShearStrain,
    /// Of a small strain.
    Trace,
    /// From the strain after Green and Lagrange, whose trace is not the change of volume.
    VolumeChange,
}

const OF_STRESS: [Invariant; 13] = [
    Invariant::LargestPrincipal,
    Invariant::MiddlePrincipal,
    Invariant::SmallestPrincipal,
    Invariant::Tresca,
    Invariant::LargestShear,
    Invariant::MeanStress,
    Invariant::Pressure,
    Invariant::SignedMises,
    Invariant::Triaxiality,
    Invariant::LodeParameter,
    Invariant::OctahedralShear,
    Invariant::J2,
    Invariant::J3,
];

/// Where the components of a tensor are in a row, and what makes its shear half an angle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Places {
    /// Of xx, yy, zz, xy, yz and xz.
    of: [usize; 6],
    /// See [`mirrored`].
    mirrored: Option<[usize; 3]>,
    shear: f64,
}

impl Places {
    /// By name, because the order of the last three differs between programs. `None` for a field
    /// that is not named a stress or a strain with a known shear.
    pub(super) fn of(field: &Field) -> Option<Self> {
        let shear = match (field.quantity.as_deref(), field.shear.as_deref()) {
            (Some("stress"), _) | (Some("strain"), Some("tensor")) => 1.0,
            (Some("strain"), Some("engineering")) => 0.5,
            _ => return None,
        };
        if !is_symmetric(field) {
            return None;
        }
        Some(Self {
            of: named(field)?,
            mirrored: mirrored(field),
            shear,
        })
    }

    /// The components that count, and the same for a row that has only these.
    pub(super) fn narrow(self) -> (Vec<usize>, Self) {
        let columns = self
            .of
            .into_iter()
            .chain(self.mirrored.into_iter().flatten());
        let narrow = Self {
            of: [0, 1, 2, 3, 4, 5],
            mirrored: self.mirrored.map(|_| [6, 7, 8]),
            ..self
        };
        (columns.collect(), narrow)
    }

    /// No numbers for a tensor that is not symmetric: half of it would be left out without a word.
    pub(super) fn six(self, row: &[f64]) -> Six {
        let six = self.of.map(|place| row[place]);
        if let Some(mirrored) = self.mirrored {
            let largest = six.iter().fold(0.0, |most: f64, x| most.max(x.abs()));
            let mut pairs = six[3..].iter().zip(mirrored);
            if !pairs.all(|(x, other)| (x - row[other]).abs() <= UNEVEN * largest) {
                return [f64::NAN; 6];
            }
        }
        let [xx, yy, zz, xy, yz, xz] = six;
        [
            xx,
            yy,
            zz,
            xy * self.shear,
            yz * self.shear,
            xz * self.shear,
        ]
    }
}

/// The places of xx, yy, zz, xy, yz and xz.
pub(crate) fn named(field: &Field) -> Option<[usize; 6]> {
    let names = &field.components;
    let place = |a: &str, b: &str| names.iter().position(|name| name == a || name == b);
    Some([
        place("xx", "xx")?,
        place("yy", "yy")?,
        place("zz", "zz")?,
        place("xy", "yx")?,
        place("yz", "zy")?,
        place("xz", "zx")?,
    ])
}

/// The other places of xy, yz and xz, where a field has one of them twice, as xy and yx.
fn mirrored(field: &Field) -> Option<[usize; 3]> {
    let names = &field.components;
    let last = |a: &str, b: &str| names.iter().rposition(|name| name == a || name == b);
    let last = [last("xy", "yx")?, last("yz", "zy")?, last("xz", "zx")?];
    (named(field)?[3..] != last).then_some(last)
}

fn is_measure(field: &Field, name: &str) -> bool {
    let measure = field.measure.as_deref().unwrap_or_default();
    measure.eq_ignore_ascii_case(name)
}

/// The first stress of Piola and Kirchhoff and the deformation gradient have nine numbers that count.
fn is_symmetric(field: &Field) -> bool {
    !is_measure(field, "first Piola-Kirchhoff") && !is_measure(field, "deformation gradient")
}

/// Lengths by lengths, and not percent or another part of it.
pub(crate) fn is_without_unit(field: &Field) -> bool {
    let unit = field.unit.as_deref().unwrap_or_default().trim();
    matches!(unit, "" | "1" | "-") || unit.split_once('/').is_some_and(|(a, b)| a == b)
}

/// What can be shown of a field beside its components and the equivalent stress.
pub(super) fn invariants(field: &Field) -> Vec<Invariant> {
    if Places::of(field).is_none() {
        return Vec::new();
    }
    if field.quantity.as_deref() == Some("stress") {
        return OF_STRESS.to_vec();
    }
    let mut all = vec![
        Invariant::EquivalentStrain,
        Invariant::LargestPrincipal,
        Invariant::MiddlePrincipal,
        Invariant::SmallestPrincipal,
        Invariant::LargestShearStrain,
    ];
    if is_measure(field, "small strain") {
        all.push(Invariant::Trace);
    } else if is_measure(field, "Green-Lagrange") && is_without_unit(field) {
        all.push(Invariant::VolumeChange);
    }
    all
}

/// Why a field that looks like a tensor offers less than it could.
pub(super) fn what_is_missing(field: &Field) -> Option<String> {
    named(field)?;
    let has_volume =
        |which: &Invariant| matches!(which, Invariant::Trace | Invariant::VolumeChange);
    let text = match field.quantity.as_deref() {
        _ if !is_symmetric(field) => {
            "There are no principal or equivalent values: this tensor is not symmetric."
        }
        Some("stress") => return None,
        Some("strain") if Places::of(field).is_none() => {
            "There are no principal or equivalent strains: the index of this run does not say \
             whether the shear strains are tensor or engineering ones."
        }
        Some("strain") if is_measure(field, "Green-Lagrange") && !is_without_unit(field) => {
            "There is no change of volume: for this strain it needs numbers without a unit."
        }
        Some("strain") if !invariants(field).iter().any(has_volume) => {
            "There is no change of volume: the index of this run does not say whether this is a \
             small strain or that of Green-Lagrange."
        }
        Some("strain") => return None,
        _ => {
            "There are no principal or equivalent values: the index of this run does not say \
             whether this field is a stress or a strain."
        }
    };
    Some(text.into())
}

/// The largest first. One component that is not a number leaves none of the three.
fn principal(six: Six) -> [f64; 3] {
    if !six.iter().all(|x| x.is_finite()) {
        return [f64::NAN; 3];
    }
    let [xx, yy, zz, xy, yz, xz] = six;
    let (mut values, _) = axes_of([[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]]);
    values.sort_unstable_by(|a, b| b.total_cmp(a));
    values
}

fn mean(six: Six) -> f64 {
    (six[0] + six[1] + six[2]) / 3.0
}

/// Without its mean.
fn deviator(six: Six) -> Six {
    let mean = mean(six);
    let [xx, yy, zz, xy, yz, xz] = six;
    [xx - mean, yy - mean, zz - mean, xy, yz, xz]
}

fn determinant([xx, yy, zz, xy, yz, xz]: Six) -> f64 {
    xx * (yy * zz - yz * yz) - xy * (xy * zz - yz * xz) + xz * (xy * yz - yy * xz)
}

/// Equivalent stress after von Mises.
pub(super) fn mises([xx, yy, zz, xy, yz, xz]: Six) -> f64 {
    let normal = (xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2);
    (0.5 * normal + 3.0 * (xy * xy + yz * yz + xz * xz)).sqrt()
}

/// The equivalent stress, when it is more than rounding.
fn sure_mises(six: Six) -> Option<f64> {
    let largest = six.iter().fold(0.0, |most: f64, x| most.max(x.abs()));
    Some(mises(six)).filter(|q| *q > NOTHING * largest)
}

impl Invariant {
    /// Not a number where it is not defined.
    pub(super) fn of(self, six: Six) -> f64 {
        match self {
            Self::LargestPrincipal => principal(six)[0],
            Self::MiddlePrincipal => principal(six)[1],
            Self::SmallestPrincipal => principal(six)[2],
            Self::Tresca | Self::LargestShearStrain => {
                let [most, _, least] = principal(six);
                most - least
            }
            Self::LargestShear => Self::Tresca.of(six) / 2.0,
            Self::MeanStress => mean(six),
            Self::Pressure => -mean(six),
            Self::SignedMises => mises(six) * if mean(six) < 0.0 { -1.0 } else { 1.0 },
            Self::Triaxiality => sure_mises(six).map_or(f64::NAN, |q| mean(six) / q),
            Self::LodeParameter => sure_mises(six).map_or(f64::NAN, |q| {
                let cosine = 27.0 * determinant(deviator(six)) / (2.0 * q.powi(3));
                1.0 - cosine.clamp(-1.0, 1.0).acos() * std::f64::consts::FRAC_2_PI
            }),
            Self::OctahedralShear => mises(six) * 2_f64.sqrt() / 3.0,
            Self::J2 => mises(six).powi(2) / 3.0,
            Self::J3 => determinant(deviator(six)),
            // The formula of von Mises gives the root of 3/2 s:s.
            Self::EquivalentStrain => mises(six) * 2.0 / 3.0,
            Self::Trace => 3.0 * mean(six),
            Self::VolumeChange => {
                let [xx, yy, zz, xy, yz, xz] = six.map(|e| 2.0 * e);
                determinant([xx + 1.0, yy + 1.0, zz + 1.0, xy, yz, xz]).sqrt() - 1.0
            }
        }
    }

    /// How often the unit of the tensor is in it.
    pub(crate) fn power(self) -> i32 {
        match self {
            Self::Triaxiality | Self::LodeParameter | Self::VolumeChange => 0,
            Self::J2 => 2,
            Self::J3 => 3,
            _ => 1,
        }
    }

    /// It jumps from plus to minus where nothing else does, so a mean of several is meaningless.
    pub fn jumps(self) -> bool {
        self == Self::SignedMises
    }

    /// Short, because the title of a picture has little room; then what one has to know about it.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::LargestPrincipal => ("largest principal", ""),
            Self::MiddlePrincipal => ("middle principal", ""),
            Self::SmallestPrincipal => ("smallest principal", ""),
            Self::Tresca => (
                "Tresca",
                "The largest minus the smallest principal stress. Ansys calls it stress \
                 intensity, which is not the factor K of a crack.",
            ),
            Self::LargestShear => ("largest shear", "Half of the Tresca stress."),
            Self::MeanStress => ("mean stress, tension +", ""),
            Self::Pressure => ("pressure, compression +", ""),
            Self::SignedMises => (
                "signed von Mises",
                "The equivalent stress with the sign of the mean stress.",
            ),
            Self::Triaxiality => (
                "triaxiality",
                "The mean stress divided by the equivalent stress: 1/3 in uniaxial tension. It has \
                 no number where the equivalent stress is zero.",
            ),
            Self::LodeParameter => (
                "Lode parameter",
                "1 - 2/π acos(27 J3 / 2q³): 1 in uniaxial tension, 0 in pure shear, -1 in uniaxial \
                 compression. It has no number where the equivalent stress q is zero.",
            ),
            Self::OctahedralShear => ("octahedral shear", ""),
            Self::J2 => ("J2", "Second invariant of the deviator, q²/3."),
            Self::J3 => ("J3", "Third invariant, the determinant of the deviator."),
            Self::EquivalentStrain => (
                "equivalent strain",
                "√(2/3 e:e) with the deviator e of the strain. It is not the equivalent plastic \
                 strain.",
            ),
            Self::LargestShearStrain => (
                "largest shear strain",
                "As the change of an angle: the largest minus the smallest principal strain.",
            ),
            Self::Trace => ("change of volume", "xx + yy + zz, for small strain."),
            Self::VolumeChange => (
                "change of volume",
                "√det(1 + 2E) - 1 with the strain E after Green and Lagrange.",
            ),
        }
    }
}

/// A number that can be shown of a field, with the words for it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Choice {
    pub reduce: Reduce,
    /// Empty for a field with one number at a place.
    pub name: String,
    /// Empty for a number without a unit, `None` where the run names none.
    pub unit: Option<String>,
    /// What one has to know to read it, or empty.
    pub about: String,
    /// It can be made of values at nodes that are recovered from those at the integration points.
    pub can_recover: bool,
}

impl Choice {
    pub fn new(reduce: Reduce, field: &Field) -> Self {
        let is_strain = field.quantity.as_deref() == Some("strain");
        let of_field = field.unit.clone().or(is_strain.then(String::new));
        let (name, about) = match reduce {
            Reduce::Component(_) if field.width() < 2 => (String::new(), ""),
            Reduce::Component(place) => (
                (field.components.get(place).cloned())
                    .unwrap_or_else(|| format!("number {}", place + 1)),
                "",
            ),
            Reduce::Length => ("length".into(), ""),
            Reduce::Mises => ("equivalent (von Mises)".into(), ""),
            Reduce::Invariant(which) => {
                let (name, about) = which.words();
                (name.into(), about)
            }
        };
        let unit = match reduce {
            Reduce::Invariant(
                Invariant::Triaxiality | Invariant::LodeParameter | Invariant::VolumeChange,
            ) => Some(String::new()),
            Reduce::Invariant(Invariant::J2) => of_field.map(|unit| power(&unit, '²')),
            Reduce::Invariant(Invariant::J3) => of_field.map(|unit| power(&unit, '³')),
            _ => of_field,
        };
        let is_whole_tensor = matches!(reduce, Reduce::Mises | Reduce::Invariant(_));
        let mut about = String::from(about);
        if is_whole_tensor && mirrored(field).is_some() {
            about.push_str(if about.is_empty() { "" } else { " " });
            about.push_str("It has no number where the tensor is not symmetric.");
        }
        Self {
            reduce,
            name,
            unit,
            about,
            can_recover: !matches!(reduce, Reduce::Invariant(which) if which.jumps()),
        }
    }
}

fn power(unit: &str, sign: char) -> String {
    match unit.chars().all(char::is_alphanumeric) {
        true if unit.is_empty() => String::new(),
        true => format!("{unit}{sign}"),
        false => format!("({unit}){sign}"),
    }
}
