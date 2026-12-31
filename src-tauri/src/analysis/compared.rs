//! For which cracks J, the stress intensity factors and the T-stress of Studio have been compared with
//! solver runs whose solutions are known. All others stay on trial. Who compares a further kind of run
//! changes only this file and its texts in the documentation.
//!
//! The runs were a plate with a crack in its middle, one with a crack at its edge, a compact specimen and a
//! round crack, each with a sharp crack without special elements at its front.
//!
//! [`Afar`] is the same for J of a crack without sharp faces. These runs were centre cracks and compact specimens
//! with a row of elements that have almost no stiffness, and phase fields in compact and bend specimens.

use super::cracks::Damage;
use super::inputs::{Inputs, Measure};
use crate::view::facts::{Analysis, Deformation, Law, Toughness};
use std::collections::BTreeSet;

/// VTK's number of an element, and its integration points.
const ELEMENTS: [(u8, usize); 3] = [(12, 8), (24, 4), (25, 8)];
/// KII and KIII may be this part of KI. In tetrahedra they are up to 1 % of it without any shear.
const MOST_SHEAR: f64 = 0.05;
/// A step with less than this part of the largest KI says nothing about the mode.
const LEAST_LOAD: f64 = 0.01;

/// The elements of the runs with a crack that has no sharp faces.
const AFAR: (u8, usize) = (12, 8);
/// The phase fields of these runs, by the names that the case gives their models.
const MODELS: [&str; 3] = ["AT1", "AT2", "AT2 (Miehe)"];
/// Elements over the length of a phase field. The runs had 3 and 6. More are better, and fewer follow the field too
/// badly. An edge may be 1 % longer, because places are rounded and a side is cut into whole elements.
const LEAST_OVER_LENGTH: f64 = 0.99 * 3.;
/// The sides of such a crack may slide by this part of their opening. KII is then a tenth of KI and has 1 % of J,
/// and a growth that is 2 degrees off changes J by 0.7 %.
const MOST_SLIDE: f64 = 0.1;
/// The stress along the front may be off by this part from that in plane strain, which all of these runs had.
const OFF_PLANE_STRAIN: f64 = 0.1;

/// This kind of element was among the runs.
pub fn is_element(vtk_type: u8, points: usize) -> bool {
    ELEMENTS.contains(&(vtk_type, points))
}

pub struct Sort<'a> {
    pub inputs: &'a Inputs<'a>,
    pub regions: &'a BTreeSet<i64>,
    pub measure: Measure,
    pub points: usize,
    /// The energy is that of the run, and not that of an elastic stress.
    pub has_own_energy: bool,
    /// `None` without stress intensity factors.
    pub is_plane_stress: Option<bool>,
    /// KI, and the largest of KII and KIII along the front, for each step that has them.
    pub modes: &'a [[f64; 2]],
    /// What is special about the elements at the front.
    pub special: Option<&'static str>,
}

impl Sort<'_> {
    /// How it differs from all runs that were compared. Empty when it does not.
    pub fn differs(&self) -> Vec<&'static str> {
        let most = self
            .modes
            .iter()
            .fold(0_f64, |most, [k, shear]| most.max(k.abs()).max(*shear));
        let is_loaded = |[k, shear]: &&[f64; 2]| k.abs().max(*shear) > LEAST_LOAD * most;
        let is_mixed = |[k, shear]: &[f64; 2]| *shear > MOST_SHEAR * k;
        let cells = &self.inputs.mesh.cells;
        let laws = self.regions.iter().map(|region| self.inputs.law(*region));
        let is_elastic = laws.into_iter().all(|law| law == Some(&Law::Elastic));
        let all = [
            (
                self.inputs.analysis() != Ok(Analysis::Static),
                "it is not static",
            ),
            (
                self.measure != Measure::SmallStrain,
                "its stress is not that of small strain",
            ),
            (!is_elastic, "its material is not named as linear elastic"),
            (
                self.has_own_energy,
                "J takes the work of the stress from the run",
            ),
            (
                !cells
                    .iter()
                    .all(|cells| is_element(cells.vtk_type, self.points)),
                "it has other elements",
            ),
            (
                self.is_plane_stress == Some(true),
                "it is taken as plane stress",
            ),
            (
                self.is_plane_stress.is_none(),
                "it has no stress intensity factors that could tell the mode",
            ),
            (
                self.modes.iter().filter(is_loaded).any(is_mixed),
                "its crack is sheared, or pressed shut (KII or KIII is more than 5 % of KI)",
            ),
        ];
        let all = all.into_iter().filter(|(differs, _)| *differs);
        all.map(|(_, words)| words).chain(self.special).collect()
    }
}

/// The reason why a table is on trial.
pub fn on_trial(differs: &[&str]) -> String {
    format!(
        "J and K of Studio have been compared with solver runs of known solutions only for cracks that \
         open (mode I) in plane strain, in static runs of a linear elastic material with small strain, with \
         hexahedra of 8 or 20 nodes with 8 points, or tetrahedra of 10 nodes and 4 \
         points, and without special elements at the front. This run is another one: {}. Do not decide from these numbers alone.",
        differs.join("; ")
    )
}

/// What the case says about a field in a region, when its model is one of those that were compared.
fn phase_field<'a>(inputs: &'a Inputs, region: i64, name: &str) -> Option<&'a Toughness> {
    let mut all = inputs.toughness(region).iter();
    all.find(|own| {
        let model = own.model.as_deref();
        own.field == name && model.is_some_and(|model| MODELS.contains(&model))
    })
}

/// The lengths of the phase field in these regions. None for other damage, and where no region names one.
pub fn lengths_of(inputs: &Inputs, regions: &BTreeSet<i64>, damage: &Damage) -> Vec<f64> {
    let Damage::Value { field, .. } = damage else {
        return Vec::new();
    };
    let all = regions.iter();
    all.filter_map(|region| phase_field(inputs, *region, field)?.length)
        .collect()
}

/// What a run says about the kind of a crack without sharp faces.
pub struct Afar<'a> {
    pub inputs: &'a Inputs<'a>,
    /// Those that J was taken from.
    pub regions: &'a BTreeSet<i64>,
    pub measure: Measure,
    pub points: usize,
    pub has_own_energy: bool,
    /// `None` without elastic constants.
    pub is_plane_stress: Option<bool>,
    pub is_half: bool,
    pub damage: &'a Damage,
}

impl Afar<'_> {
    /// How it differs from all runs that were compared, in what is the same in all steps.
    pub fn differs(&self) -> Vec<&'static str> {
        let Self {
            inputs, regions, ..
        } = self;
        let is_elastic = |region: &i64| {
            matches!(
                inputs.law(*region),
                Some(Law::Elastic | Law::ElasticWithDamage)
            )
        };
        let is_damaged = |region: &i64| {
            inputs.has_damage(*region) || inputs.law(*region) == Some(&Law::ElasticWithDamage)
        };
        let is_large = self.measure != Measure::SmallStrain
            || inputs.results.deformation == Some(Deformation::Large);
        let mut cells = inputs.mesh.cells.iter();
        let of_damage = match self.damage {
            Damage::Eroded => (
                regions.iter().any(is_damaged),
                "its material can also be damaged where it is not eroded",
            ),
            Damage::Value { field, .. } => {
                let all: Option<Vec<_>> = (regions.iter())
                    .map(|region| phase_field(inputs, *region, field))
                    .collect();
                let has_length = |all: &Vec<&Toughness>| all.iter().all(|own| own.length.is_some());
                match all.as_ref().map(has_length) {
                    None => (
                        true,
                        "its crack is neither eroded nor a phase field that the case names as AT1 or AT2",
                    ),
                    Some(has_length) => (
                        !has_length,
                        "the case does not name the length of its phase field",
                    ),
                }
            }
        };
        let all = [
            (
                inputs.analysis() != Ok(Analysis::Static),
                "it is not static",
            ),
            (is_large, "its strain is not taken as small"),
            (
                !regions.iter().all(is_elastic),
                "its material is not named as linear elastic",
            ),
            (self.has_own_energy, "J takes the work density of the run"),
            (
                self.is_plane_stress.is_none(),
                "its elastic constants are not known",
            ),
            (
                self.is_plane_stress == Some(true),
                "it is taken as plane stress",
            ),
            (
                !cells.all(|cells| (cells.vtk_type, self.points) == AFAR),
                "it has other elements",
            ),
            (self.is_half, "it is a half model"),
            of_damage,
        ];
        let all = all.into_iter().filter(|(differs, _)| *differs);
        all.map(|(_, words)| words).collect()
    }
}

/// What a step shows of such a crack.
pub struct Shown {
    /// Something flows, at the distances of J or nearer.
    pub flows: bool,
    pub is_half: bool,
    /// How the sides have moved apart: along the growth, across the crack, along the front. A half model has one.
    pub apart: Option<[f64; 3]>,
    /// By how much the stress along the front is off from that in plane strain, as a part of it.
    pub off_plane_strain: Option<f64>,
    /// A crack of eroded elements is more than one element wide, or nobody knows.
    pub is_wide: bool,
    /// The length of the phase field, by the longest edge of the elements near the end of the crack.
    pub over_length: Option<f64>,
    /// Elements of the crack are eroded, though it was found with a field.
    pub is_mixed: bool,
    /// Other damage lies within the smallest distance.
    pub has_more: bool,
}

/// In what a step is another one than the runs that were compared.
#[derive(Debug, Clone, Copy)]
pub struct Other {
    pub words: &'static str,
    /// It shows in the stress and the displacement, so a step with nearly no load says nothing about it.
    pub needs_load: bool,
}

impl Shown {
    pub fn differs(&self) -> Vec<Other> {
        // The change of J with the growth cannot tell the mode: it is zero for shear alone too, and for any mode III.
        let slides = self.apart.is_some_and(|[along, across, front]| {
            !(across > 0. && along.hypot(front) <= MOST_SLIDE * across)
        });
        let is_plain = self
            .off_plane_strain
            .is_some_and(|off| off <= OFF_PLANE_STRAIN);
        let by_load = [
            (
                slides,
                "the sides of the crack slide by more than 10 % of their opening, or do not open",
            ),
            (
                self.apart.is_none() && !self.is_half,
                "nobody can see whether the crack is sheared",
            ),
            (
                !is_plain,
                "the stress along the front is not that of plane strain, or not known",
            ),
        ];
        let always = [
            (self.flows, "the material flows"),
            (self.is_wide, "the crack is more than one element wide"),
            (
                (self.over_length).is_some_and(|count| count < LEAST_OVER_LENGTH),
                "the elements near the end of the crack are larger than a third of the length of the phase field",
            ),
            (self.is_mixed, "elements of the crack are eroded too"),
            (self.has_more, "other damage is near the end of the crack"),
        ];
        let all = always.into_iter().map(|own| (own, false));
        let all = all.chain(by_load.into_iter().map(|own| (own, true)));
        let all = all.filter(|((differs, _), _)| *differs);
        all.map(|((_, words), needs_load)| Other { words, needs_load })
            .collect()
    }
}

/// The first sentence about J of a crack without sharp faces.
pub fn from_afar(differs: &[String]) -> String {
    if differs.is_empty() {
        return "This J is an estimate. In 12 solver runs of this kind it was within 2 % of the known energy release. \
             Studio cannot see whether a crack grows steadily, and a crack of eroded elements is a slot, not a sharp \
             crack."
            .into();
    }
    format!(
        "This J is on trial. It has been compared with solver runs only for cracks that open in plane strain, one \
         eroded element wide or of a phase field, in static runs of a linear elastic material with small strain and \
         hexahedra of 8 nodes with 8 points. This run is another one: {}. Do not decide from it alone.",
        differs.join("; ")
    )
}
