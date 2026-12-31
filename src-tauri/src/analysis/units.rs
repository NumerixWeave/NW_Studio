//! Units that the index of a run or the user names, in those of the SI.

use super::series::Notes;
use crate::view::facts;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Length,
    /// Fits the length of the mesh.
    Displacement,
    Stress,
    /// Fits the stress.
    Modulus,
    Density,
    Velocity,
    Acceleration,
    Mass,
    Force,
    /// Work for each volume. Fits the stress.
    WorkDensity,
    Energy,
    /// J: energy for each new area of a crack.
    Release,
}

impl Kind {
    const ALL: [Self; 12] = [
        Self::Length,
        Self::Displacement,
        Self::Stress,
        Self::Modulus,
        Self::Density,
        Self::Velocity,
        Self::Acceleration,
        Self::Mass,
        Self::Force,
        Self::WorkDensity,
        Self::Energy,
        Self::Release,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Displacement => "displacement",
            Self::Stress => "stress",
            Self::Modulus => "modulus",
            Self::Density => "density",
            Self::Velocity => "velocity",
            Self::Acceleration => "acceleration",
            Self::Mass => "mass",
            Self::Force => "force",
            Self::WorkDensity => "work density",
            Self::Energy => "energy",
            Self::Release => "J",
        }
    }
}

/// How much of the unit of the SI a unit is. `None` for one that Studio does not know.
pub fn in_si(kind: Kind, unit: &str) -> Option<f64> {
    let plain: String = unit
        .chars()
        .filter(|c| !matches!(c, ' ' | '^' | '*' | '·'))
        .map(|c| match c {
            '²' => '2',
            '³' => '3',
            'µ' | 'μ' => 'u',
            c => c,
        })
        .collect();
    let known = table(kind).iter().find(|(name, _)| *name == plain);
    known.map(|(_, factor)| *factor)
}

fn table(kind: Kind) -> &'static [(&'static str, f64)] {
    match kind {
        Kind::Length | Kind::Displacement => &[
            ("m", 1.),
            ("cm", 1e-2),
            ("mm", 1e-3),
            ("um", 1e-6),
            ("nm", 1e-9),
        ],
        Kind::Stress | Kind::Modulus => &[
            ("Pa", 1.),
            ("N/m2", 1.),
            ("kPa", 1e3),
            ("MPa", 1e6),
            ("N/mm2", 1e6),
            ("GPa", 1e9),
        ],
        Kind::Density => &[
            ("kg/m3", 1.),
            ("g/cm3", 1e3),
            ("g/mm3", 1e6),
            ("kg/mm3", 1e9),
            ("t/mm3", 1e12),
            ("tonne/mm3", 1e12),
        ],
        Kind::Velocity => &[("m/s", 1.), ("mm/s", 1e-3), ("mm/ms", 1.), ("km/s", 1e3)],
        Kind::Acceleration => &[("m/s2", 1.), ("mm/s2", 1e-3), ("mm/ms2", 1e3)],
        Kind::Mass => &[("kg", 1.), ("g", 1e-3), ("t", 1e3), ("tonne", 1e3)],
        Kind::Force => &[("N", 1.), ("mN", 1e-3), ("kN", 1e3), ("MN", 1e6)],
        Kind::WorkDensity => &[
            ("J/m3", 1.),
            ("Pa", 1.),
            ("N/m2", 1.),
            ("kJ/m3", 1e3),
            ("MJ/m3", 1e6),
            ("MPa", 1e6),
            ("N/mm2", 1e6),
            ("mJ/mm3", 1e6),
            ("GPa", 1e9),
            ("J/mm3", 1e9),
        ],
        Kind::Energy => &[
            ("J", 1.),
            ("mJ", 1e-3),
            ("uJ", 1e-6),
            ("kJ", 1e3),
            ("MJ", 1e6),
        ],
        Kind::Release => &[
            ("J/m2", 1.),
            ("N/m", 1.),
            ("kJ/m2", 1e3),
            ("N/mm", 1e3),
            ("mJ/mm2", 1e3),
            ("kN/m", 1e3),
            ("MPamm", 1e3),
            ("MPam", 1e6),
            ("MJ/m2", 1e6),
        ],
    }
}

/// The names that Studio knows, for a choice. The first is that of the SI.
pub fn names(kind: Kind) -> impl Iterator<Item = &'static str> {
    table(kind).iter().map(|(name, _)| *name)
}

pub fn is_known(kind: Kind, unit: Option<&str>) -> bool {
    unit.is_some_and(|unit| in_si(kind, unit).is_some())
}

/// How much of the unit `to` one of the unit `from` is, whatever they measure. `None` when they do not
/// belong together, or Studio does not know them.
pub fn between(from: &str, to: &str) -> Option<f64> {
    if from.trim() == to.trim() {
        return Some(1.);
    }
    let mut kinds = Kind::ALL.into_iter();
    kinds.find_map(|kind| Some(in_si(kind, from)? / in_si(kind, to)?))
}

pub fn length_in_si(unit: &str) -> Option<f64> {
    in_si(Kind::Length, unit)
}

/// The unit of length that is so many metres.
pub fn length_named(size: f64) -> Option<&'static str> {
    let mut all = table(Kind::Length).iter();
    let found = all.find(|(_, factor)| (size / factor - 1.).abs() < 1e-6);
    found.map(|(name, _)| *name)
}

/// Units of length, mass and time that programs use together: m, kg, s; mm, t, s; mm, kg, ms;
/// mm, g, ms; and cm, g, s.
const SYSTEMS: [[f64; 3]; 5] = [
    [1., 1., 1.],
    [1e-3, 1e3, 1.],
    [1e-3, 1., 1e-3],
    [1e-3, 1e-3, 1e-3],
    [1e-2, 1e-3, 1.],
];

/// The answer of a user whose units are not one of the systems below.
pub const EACH: &str = "each";

/// Those of the systems whose units all have a name here, as answers for all units of a run at once.
pub fn systems() -> impl Iterator<Item = [String; 2]> {
    let all = [
        ("m, kg, s", 0),
        ("mm, t, s", 1),
        ("mm, kg, ms", 2),
        ("mm, g, ms", 3),
    ];
    all.into_iter().map(|(name, place)| {
        let unit = |kind| name_in(kind, SYSTEMS[place]).unwrap_or("?");
        let [stress, density] = [Kind::Stress, Kind::Density].map(unit);
        [
            name.to_string(),
            format!("{name}, so stress in {stress} and density in {density}"),
        ]
    })
}

/// The system that an answer names; `None` for [`EACH`].
pub fn system(name: &str) -> Result<Option<[f64; 3]>, String> {
    let mut all = systems().zip(SYSTEMS);
    match all.find(|([known, _], _)| known == name) {
        Some((_, system)) => Ok(Some(system)),
        None if name == EACH => Ok(None),
        None => Err(format!("Studio does not know the units {name:?}.")),
    }
}

/// A system with these units of length and stress. Others with the same two have the same units of force and
/// energy.
pub fn system_with(length: &str, stress: &str) -> Option<[f64; 3]> {
    let known = [
        (Kind::Length, in_si(Kind::Length, length)?),
        (Kind::Stress, in_si(Kind::Stress, stress)?),
    ];
    let is_near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b;
    let fits = |system: &[f64; 3]| {
        known
            .iter()
            .all(|(kind, own)| is_near(*own, in_system(*kind, *system)))
    };
    SYSTEMS.into_iter().find(fits)
}

/// The unit of time of a run by the units that it names, when all systems that have these agree.
pub fn time_with<'a>(named: impl Iterator<Item = (Kind, &'a str)>) -> Option<f64> {
    let named: Vec<_> = named
        .filter_map(|(kind, unit)| Some((kind, in_si(kind, unit)?)))
        .collect();
    let fits = |system: &&[f64; 3]| {
        let mut all = named.iter();
        all.all(|(kind, own)| (own / in_system(*kind, **system) - 1.).abs() < 1e-9)
    };
    let mut times = SYSTEMS.iter().filter(fits).map(|system| system[2]);
    let first = times.next()?;
    times.all(|time| time == first).then_some(first)
}

/// The name of the unit that a system has for something.
pub fn name_in(kind: Kind, system: [f64; 3]) -> Option<&'static str> {
    let wanted = in_system(kind, system);
    let mut all = table(kind).iter();
    let found = all.find(|(_, factor)| (factor / wanted - 1.).abs() < 1e-9);
    found.map(|(name, _)| *name)
}

/// The kind of the unit of a quantity in an index.
pub fn kind_of(quantity: &str) -> Option<Kind> {
    Some(match quantity {
        facts::STRESS => Kind::Stress,
        facts::DISPLACEMENT => Kind::Displacement,
        facts::VELOCITY => Kind::Velocity,
        facts::ACCELERATION => Kind::Acceleration,
        facts::INTERNAL_FORCE => Kind::Force,
        facts::NODAL_MASS => Kind::Mass,
        facts::WORK_DENSITY | facts::PLASTIC_WORK_DENSITY => Kind::WorkDensity,
        _ => return None,
    })
}

/// How much of the unit of the SI the unit of a system is.
fn in_system(kind: Kind, [length, mass, time]: [f64; 3]) -> f64 {
    match kind {
        Kind::Length | Kind::Displacement => length,
        Kind::Stress | Kind::Modulus | Kind::WorkDensity => mass / (length * time * time),
        Kind::Release => mass / (time * time),
        Kind::Density => mass / length.powi(3),
        Kind::Velocity => length / time,
        Kind::Acceleration => length / (time * time),
        Kind::Mass => mass,
        Kind::Force => mass * length / (time * time),
        Kind::Energy => mass * (length / time).powi(2),
    }
}

/// The units of all inputs of a number. When one is missing, the number stays in the units of the run,
/// which then have to fit together.
#[derive(Debug, Clone, Default)]
pub struct Units {
    known: Vec<(Kind, Option<f64>)>,
}

impl Units {
    pub fn add(&mut self, kind: Kind, unit: Option<&str>) -> usize {
        self.known
            .push((kind, unit.and_then(|unit| in_si(kind, unit))));
        self.known.len() - 1
    }

    pub fn are_known(&self) -> bool {
        self.known.iter().all(|(_, factor)| factor.is_some())
    }

    /// A number of the run then does not have the units of the run alone.
    pub fn are_mixed(&self) -> bool {
        !self.are_known() && self.known.iter().any(|(_, factor)| factor.is_some())
    }

    /// What the numbers of an input are multiplied by.
    pub fn factor(&self, input: usize) -> f64 {
        match self.are_known() {
            true => self.known[input].1.unwrap_or(1.),
            false => 1.,
        }
    }

    /// The same for an input that must fit another of the same kind, as a displacement the mesh.
    pub fn relative(&self, input: usize, to: usize) -> f64 {
        match (self.known[input].1, self.known[to].1) {
            (Some(input), Some(to)) => input / to,
            _ => 1.,
        }
    }

    /// Whether numbers in these units can be added: all are known, or those that are known fit
    /// together, so that the others can be taken to fit too.
    pub fn can_add(&self) -> Result<(), String> {
        // A displacement is brought to the unit of the mesh, and a modulus to that of the stress.
        let base = |kind: Kind| match kind {
            Kind::Displacement => Kind::Length,
            Kind::Modulus | Kind::WorkDensity => Kind::Stress,
            kind => kind,
        };
        let is_first = |place: usize| {
            let is_same = |(kind, factor): &(Kind, Option<f64>)| {
                factor.is_some() && base(*kind) == base(self.known[place].0)
            };
            !self.known[..place].iter().any(is_same)
        };
        let fits = |system: &[f64; 3]| {
            (self.known.iter().enumerate()).all(|(place, (kind, factor))| {
                let wanted = in_system(*kind, *system);
                factor.is_none_or(|own| !is_first(place) || (own - wanted).abs() <= 1e-9 * wanted)
            })
        };
        match self.are_known() || SYSTEMS.iter().any(fits) {
            true => Ok(()),
            false => Err(format!(
                "The units that are known do not fit together, and this one is not named, or not \
                 known: {}. Name it.",
                self.missing()
            )),
        }
    }

    /// The same for a sum of numbers that have their units already: all are converted, or none is.
    pub fn can_add_all(all: &[&Self]) -> Result<(), String> {
        let known = all.iter().flat_map(|one| one.known.iter().copied());
        let known = Self {
            known: known.collect(),
        };
        match all.iter().any(|one| one.are_known()) && !known.are_known() {
            true => Err(format!(
                "Its parts are in different units, because one is not named, or not known: {}.",
                known.missing()
            )),
            false => known.can_add(),
        }
    }

    pub fn name(&self, unit: &str) -> Option<String> {
        self.are_known().then(|| unit.to_string())
    }

    fn missing(&self) -> String {
        let mut missing: Vec<&str> = Vec::new();
        for (kind, _) in self.known.iter().filter(|(_, factor)| factor.is_none()) {
            if !missing.contains(&kind.words()) {
                missing.push(kind.words());
            }
        }
        missing.join(", ")
    }

    /// `of` names the numbers.
    pub fn note(&self, of: &str, notes: &mut Notes) {
        if !self.are_known() {
            notes.add(format!(
                "{of}: the unit is not named, or not known, for: {}. The numbers are in the units of the run and hold \
                 only if these fit together, for example N, mm, MPa, or m, kg, s, Pa.",
                self.missing()
            ));
        }
    }
}

/// For a table in which the units of a number are mixed.
pub const MIXED: &str =
    "Some units are named and others are not. A number without a unit can then be \
    wrong by a factor such as 1000. Name all units.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_converted_together_or_not_at_all() {
        let mut units = Units::default();
        let length = units.add(Kind::Length, Some("mm"));
        let stress = units.add(Kind::Stress, Some("N/mm²"));
        let other = units.add(Kind::Length, Some(" m "));
        assert_eq!((units.factor(length), units.factor(stress)), (1e-3, 1e6));
        assert_eq!(units.relative(other, length), 1e3);
        assert_eq!(units.name("N").as_deref(), Some("N"));
        let density = units.add(Kind::Density, Some("pounds"));
        assert_eq!((units.factor(length), units.factor(density)), (1., 1.));
        assert_eq!(units.relative(other, length), 1e3);
        assert_eq!(units.name("N"), None);
        let mut notes = Notes::default();
        units.note("Force", &mut notes);
        assert!(notes.0[0].contains("for: density."));
    }

    #[test]
    fn one_unit_becomes_another_of_the_same_kind_only() {
        assert_eq!(between("MPa", "Pa"), Some(1e6));
        assert_eq!(between("mm", "m"), Some(1e-3));
        assert_eq!(between(" K", "K "), Some(1.));
        assert_eq!(between("MPa", "mm"), None);
        assert_eq!(between("mJ", "J"), Some(1e-3));
        assert_eq!(between("K", "°C"), None);
    }

    #[test]
    fn a_sum_with_a_missing_unit_needs_others_that_fit() {
        let of = |all: &[(Kind, Option<&str>)]| {
            let mut units = Units::default();
            for (kind, unit) in all {
                units.add(*kind, *unit);
            }
            units
        };
        use Kind::*;
        let fits = |all: &[(Kind, Option<&str>)]| of(all).can_add().is_ok();
        let missing = (Acceleration, None);
        assert!(fits(&[
            (Length, Some("m")),
            (Stress, Some("Pa")),
            (Density, Some("kg/m3")),
            missing
        ]));
        assert!(fits(&[
            (Length, Some("mm")),
            (Stress, Some("MPa")),
            (Density, Some("t/mm3")),
            missing
        ]));
        assert!(fits(&[
            (Length, Some("mm")),
            (Stress, Some("GPa")),
            (Density, Some("kg/mm3")),
            missing
        ]));
        assert!(!fits(&[
            (Length, Some("mm")),
            (Stress, Some("MPa")),
            (Density, Some("kg/m3")),
            missing
        ]));
        assert!(!fits(&[
            (Length, Some("mm")),
            (Stress, Some("Pa")),
            missing
        ]));
        // These two are converted among themselves.
        assert!(fits(&[
            (Length, Some("mm")),
            (Displacement, Some("m")),
            (Stress, Some("MPa")),
            missing
        ]));
        assert!(fits(&[(Length, None), missing]));
        let known = of(&[(Length, Some("mm")), (Stress, Some("kPa"))]);
        let raw = of(&[(Length, Some("m")), missing]);
        assert!(known.can_add().is_ok());
        assert!(Units::can_add_all(&[&known, &known]).is_ok());
        assert!(Units::can_add_all(&[&raw, &raw]).is_ok());
        assert!(Units::can_add_all(&[&known, &raw])
            .unwrap_err()
            .contains("acceleration"));
    }
}
