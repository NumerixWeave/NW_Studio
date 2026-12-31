//! What an analysis needs from a run: from its index, or from the user where that says nothing. Each
//! answer is the input or a sentence that names what is missing. Nothing is guessed.

use std::collections::{BTreeMap, BTreeSet};

use super::question::Given;
use super::units::{self, Kind};
use crate::elements::{is_own_order, Rule};
use crate::view::facts::{
    self, check_quantity, Analysis, Deformation, Formulation, Integration, Law, Material,
    Toughness, ACCELERATION, DISPLACEMENT, QUANTITIES, STRESS,
};
use crate::view::index::{At, Cells, Field, Mesh, Results, Shape};
use crate::view::open::Opened;

/// A field of the run, with what the user has added to it.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub name: &'a str,
    /// In one of the steps. It is alike in all.
    pub field: &'a Field,
    pub unit: Option<&'a str>,
    measure: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure {
    SmallStrain,
    Cauchy,
    /// The first letter of a component is the direction of the force, the second that of the
    /// normal before the displacement.
    FirstPiola,
}

#[derive(Clone, Copy)]
pub struct Stress<'a> {
    pub known: Known<'a>,
    pub measure: Measure,
    /// The places of xx, xy, xz, yx, and so on in a row.
    pub places: [usize; 9],
    pub points: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Constant<'a> {
    pub value: f64,
    pub unit: Option<&'a str>,
}

/// Young's modulus and Poisson's ratio.
pub type Elastic<'a> = (Constant<'a>, f64);

impl Measure {
    pub fn words(self) -> &'static str {
        match self {
            Self::SmallStrain => "small strain stress on the undeformed body",
            Self::Cauchy => "Cauchy stress on the deformed body",
            Self::FirstPiola => "first Piola-Kirchhoff stress on the undeformed body",
        }
    }

    /// `None` for one that Studio cannot compute with.
    pub fn read(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        let is = |start: &str| name.starts_with(start);
        match () {
            () if is("cauchy") => Some(Self::Cauchy),
            () if is("small strain") => Some(Self::SmallStrain),
            () if is("first piola") => Some(Self::FirstPiola),
            () => None,
        }
    }
}

pub struct Inputs<'a> {
    pub(crate) run: &'a Opened,
    pub results: &'a Results,
    pub mesh: &'a Mesh,
    given: &'a Given,
    /// Those of the index. None of them when they do not say clearly which region each is for.
    own: Vec<&'a Material>,
    /// Why there is none then.
    unclear: Option<String>,
    /// Those of the index, with what the user says about them.
    materials: Vec<Material>,
    /// The units of length, mass and time that the user has named for the whole run.
    system: Option<[f64; 3]>,
}

impl<'a> Inputs<'a> {
    pub(crate) fn new(run: &'a Opened, given: &'a Given) -> Result<Self, String> {
        let results = &run.results;
        let Shape::Mesh(mesh) = &results.shape else {
            return Err("This analysis needs a mesh of elements. This run has a grid.".into());
        };
        Material::check_regions(&given.materials.iter().collect::<Vec<_>>())?;
        if let Some(name) = (given.fields.keys()).find(|name| !QUANTITIES.contains(&&***name)) {
            return Err(format!(
                "Studio does not know the quantity {name:?}. It knows: {}.",
                QUANTITIES.join(", ")
            ));
        }
        for order in [&given.point_order, &given.corrected_order]
            .into_iter()
            .flatten()
        {
            let is_for = |cells: &Cells| Rule::points_named(cells.vtk_type, order).is_some();
            if !mesh.cells.iter().any(is_for) {
                let kinds: BTreeSet<u8> = mesh.cells.iter().map(|cells| cells.vtk_type).collect();
                let known: Vec<_> = kinds.into_iter().flat_map(Rule::all_names).collect();
                return Err(format!(
                    "Studio does not know the order {order:?} of integration points for the elements of \
                     this mesh. It knows: {}.",
                    known.join(", ")
                ));
            }
        }
        let mut own: Vec<&Material> = mesh.materials.iter().flatten().collect();
        let unclear = Material::check_regions(&own).err();
        if unclear.is_some() {
            own.clear();
        }
        let system = system_of(results, given)?;
        let mut materials = joined(own.iter().copied(), &given.materials);
        if let Some(system) = system {
            for material in &mut materials {
                let of = [
                    (Kind::Density, material.density, &mut material.density_unit),
                    (
                        Kind::Modulus,
                        material.youngs_modulus,
                        &mut material.modulus_unit,
                    ),
                ];
                for (kind, value, unit) in of {
                    if value.is_some() && unit.is_none() {
                        *unit = units::name_in(kind, system).map(String::from);
                    }
                }
            }
        }
        Ok(Self {
            run,
            results,
            mesh,
            given,
            materials,
            own,
            unclear,
            system,
        })
    }

    /// The unit that the user has named with those of the whole run.
    fn unit_in_system(&self, kind: Kind) -> Option<&'static str> {
        units::name_in(kind, self.system?)
    }

    /// The unit of a number for which no index names one: a force, an energy or a displacement in the tables
    /// of the solver, or Gc. The units of length and stress of the run tell it, when both go together.
    pub fn unit_of_table(&self, kind: Kind) -> Option<&'static str> {
        self.unit_in_system(kind).or_else(|| {
            let stress = self.field(STRESS).ok()?.unit?;
            let moved = self.field(DISPLACEMENT).ok().and_then(|known| known.unit);
            let length = self.length_unit()?;
            let is_one = moved.is_none_or(|moved| units::between(moved, length) == Some(1.));
            let system = units::system_with(length, stress).filter(|_| is_one)?;
            units::name_in(kind, system)
        })
    }

    pub fn given(&self) -> &Given {
        self.given
    }

    /// What the user has said, see [`Given::stated`].
    pub fn stated(&self, is_used: impl Fn(&str) -> bool) -> Option<String> {
        self.given.stated(self.run, is_used)
    }

    pub fn length_unit(&self) -> Option<&'a str> {
        let given = self.given.length_unit.as_deref();
        let named = given.or(self.mesh.length_unit.as_deref());
        named.or_else(|| self.unit_in_system(Kind::Length))
    }

    /// The length unit of the mesh is from the user.
    pub fn has_given_length(&self) -> bool {
        let is_named = self.mesh.length_unit.is_some();
        self.given.length_unit.is_some() || (self.system.is_some() && !is_named)
    }

    /// The fields that can be a quantity by their numbers, when the run does not name them as another.
    pub fn candidates(&self, quantity: &str) -> Vec<&'a str> {
        let is_free = |field: &Field| {
            let named = field.quantity.as_deref();
            named.is_none_or(|named| named == quantity || !QUANTITIES.contains(&named))
        };
        let is_it = |(name, field): &(&str, &Field)| match quantity {
            STRESS => {
                field.at == At::Point
                    && matches!(field.width(), 6 | 9)
                    && !field.values.dtype.is_whole()
            }
            _ => check_quantity(quantity, name, field).is_ok(),
        };
        let fields = self.all_fields().filter(|(_, field)| is_free(field));
        let names: BTreeSet<&str> = fields.filter(is_it).map(|(name, _)| name).collect();
        names.into_iter().collect()
    }

    fn all_fields(&self) -> impl Iterator<Item = (&'a str, &'a Field)> {
        let steps = self.results.steps.iter();
        steps.flat_map(|step| step.fields.iter().map(|(name, field)| (&**name, field)))
    }

    pub fn field(&self, quantity: &'static str) -> Result<Known<'a>, String> {
        let given = self.given.fields.get(quantity);
        let is_it = |(name, field): &(&str, &Field)| match given {
            Some(given) => *name == given.name,
            None => field.quantity.as_deref() == Some(quantity),
        };
        let mut found: Vec<_> = self.all_fields().filter(is_it).collect();
        found.sort_unstable_by_key(|(name, _)| *name);
        found.dedup_by_key(|(name, _)| *name);
        let words = quantity.replace('_', " ");
        let (name, field) = match (&found[..], given) {
            ([found], _) => *found,
            ([], Some(given)) => return Err(format!("This run has no field {:?}.", given.name)),
            ([], None) if self.candidates(quantity).is_empty() => {
                return Err(format!(
                    "This run has no field that can be the {words}: {}.",
                    facts::wanted(quantity).2
                ))
            }
            ([], None) => {
                return Err(format!(
                    "The run does not name a field as {words}. If it has one, say which."
                ))
            }
            _ => {
                return Err(format!(
                    "The run has several fields that are named as {words}. Say which one."
                ))
            }
        };
        check_quantity(quantity, name, field)?;
        let unit = given.and_then(|given| given.unit.as_deref());
        let measure = given.and_then(|given| given.measure.as_deref());
        Ok(Known {
            name,
            field,
            unit: unit
                .or(field.unit.as_deref())
                .or_else(|| self.unit_in_system(units::kind_of(quantity)?)),
            measure: measure.or(field.measure.as_deref()),
        })
    }

    pub fn stress(&self) -> Result<Stress<'a>, String> {
        let known = self.field(STRESS)?;
        let (field, name) = (known.field, known.name);
        if field.at != At::Point || field.values.dtype.is_whole() {
            return Err(format!(
                "The stress {name:?} is not at the integration points. A mean of an element or a \
                 value at a node gives wrong forces and energies."
            ));
        }
        let named = known.measure.unwrap_or_default().trim().to_lowercase();
        let measure = Measure::read(&named).ok_or_else(|| match named.is_empty() {
            true => format!(
                "The run does not say which stress {name:?} is: \"small strain\", \"Cauchy\" for \
                 large deformation, or \"first Piola-Kirchhoff\"."
            ),
            false => format!(
                "Studio computes with a small strain, Cauchy or first Piola-Kirchhoff stress. The \
                 stress {name:?} is named {named:?}."
            ),
        })?;
        if measure == Measure::Cauchy && field.frame.as_deref() == Some("undeformed") {
            return Err(format!(
                "The components of the stress {name:?} are along axes of the undeformed body. Studio \
                 computes with a Cauchy stress along x, y and z."
            ));
        }
        let place = |a: char, b: char| {
            let named = |a: char, b: char| {
                let wanted = [a, b];
                let mut names = field.components.iter();
                names.position(|name| name.chars().eq(wanted))
            };
            // Of six components each stands for two. Of nine each stands for itself.
            named(a, b).or_else(|| named(b, a).filter(|_| field.width() == 6))
        };
        let mut places = [0; 9];
        for (number, found) in places.iter_mut().enumerate() {
            let [a, b] = [number / 3, number % 3].map(|n| ['x', 'y', 'z'][n]);
            *found = place(a, b).ok_or_else(|| {
                format!("The stress {name:?} does not name all of its components, as xx or xy.")
            })?;
        }
        if measure == Measure::FirstPiola && field.width() != 9 {
            return Err("A first Piola-Kirchhoff stress needs nine components.".into());
        }
        Ok(Stress {
            known,
            measure,
            places,
            points: field.values.shape[1],
        })
    }

    /// The displacement, where the stress belongs to the deformed body or its forces act there.
    pub fn displacement_for(&self, stress: &Stress) -> Result<Option<Known<'a>>, String> {
        match stress.measure {
            Measure::SmallStrain => Ok(None),
            _ => self.field(DISPLACEMENT).map(Some),
        }
    }

    fn formulation(&self, cells: &Cells) -> Result<Formulation, String> {
        match (self.given.formulation, &cells.formulation) {
            (Some(given), _) => Ok(given),
            (None, Some(Err(reason))) => Err(format!(
                "The run describes its elements in a way that Studio cannot read: {reason}."
            )),
            (None, Some(Ok(own))) => Ok(*own),
            (None, None) => Ok(Formulation::default()),
        }
    }

    /// A stress whose forces are those of the elements.
    pub fn stress_for_forces(&self) -> Result<Stress<'a>, String> {
        let stress = self.stress()?;
        for cells in &self.mesh.cells {
            let formulation = self.formulation(cells)?;
            if formulation.hourglass_control == Some(true) {
                return Err(
                    "The elements have hourglass control. Its forces are not in the stress, \
                            so forces and work from the stress would be wrong."
                        .into(),
                );
            }
            if formulation.f_bar == Some(true) {
                return Err(
                    "The elements are of the F-bar kind. Their forces do not follow from the \
                            stress in the usual way, and Studio cannot compute them yet."
                        .into(),
                );
            }
            let is_full = formulation.integration == Some(Integration::Full);
            if is_full && cells.vtk_type == 12 && stress.points < 8 {
                return Err(
                    "The stress has fewer integration points than the elements, so it is a \
                            mean. Forces and work need all points."
                        .into(),
                );
            }
            self.rule(cells, stress.points)?;
        }
        Ok(stress)
    }

    /// Nothing says whether elements with one point hold back hourglass shapes with extra forces.
    pub fn may_have_hourglass_forces(&self, stress: &Stress) -> bool {
        stress.points == 1
            && self.mesh.cells.iter().any(|cells| {
                let own = self.formulation(cells).unwrap_or_default();
                cells.vtk_type == 12 && own.hourglass_control.is_none()
            })
    }

    /// Nothing says whether the forces of the elements follow from the stress in the usual way.
    pub fn may_be_f_bar(&self) -> bool {
        self.mesh.cells.iter().any(|cells| {
            let own = self.formulation(cells).unwrap_or_default();
            matches!(cells.vtk_type, 10 | 12) && own.f_bar.is_none()
        })
    }

    /// The name of the order of the integration points: that of the run, unless the user corrects it.
    /// `None` when nobody names one.
    pub fn order<'b>(&'b self, cells: &'b Cells, points: usize) -> Option<&'b str> {
        let is_for = |name: &&str| Rule::points_named(cells.vtk_type, name).is_some();
        let own = cells.point_order.as_deref();
        // All orders that could be named are known to be wrong then.
        if is_own_order(own) {
            return own;
        }
        let known = own.filter(|_| Rule::name_of(cells.vtk_type, points, own).is_some());
        let given = |name: &'b Option<String>| name.as_deref().filter(is_for);
        given(&self.given.corrected_order)
            .or(known)
            .or_else(|| given(&self.given.point_order))
            .or(own)
    }

    pub fn rule(&self, cells: &Cells, points: usize) -> Result<Rule, String> {
        let order = self.order(cells, points);
        Rule::of(cells.vtk_type, points, order).ok_or_else(|| {
            if is_own_order(order) {
                return "The elements have integration points of their own, as the run says. \
                        They are in no order that Studio knows, so nothing can be computed from the \
                        stress at them, whatever order is named."
                    .into();
            }
            if order.is_none() && Rule::names(cells.vtk_type, points).next().is_some() {
                return format!(
                    "The run does not name the order of the {points} integration points in elements of \
                     the VTK type {}, and there is no usual one. Name it.",
                    cells.vtk_type
                );
            }
            format!(
                "Studio does not know the places of the {points} integration points in elements of \
                 the VTK type {}.",
                cells.vtk_type
            )
        })
    }

    /// The points over which the mass of an element is lumped.
    pub fn mass_rule(&self, cells: &Cells) -> Result<Rule, String> {
        // With hourglass control the elements have one point, which gives their mass too.
        let is_reduced = self.formulation(cells)?.hourglass_control == Some(true);
        let points = match cells.vtk_type {
            12 if is_reduced => 1,
            10 => 1,
            13 => 6,
            24 => 4,
            25 => 27,
            _ => 8,
        };
        Rule::of_shape(cells.vtk_type, points).ok_or_else(|| {
            "Studio does not know over which points the mass of these elements is lumped. It needs a \
             field of the masses at the nodes."
                .into()
        })
    }

    /// What is assumed of the masses that follow from the densities.
    pub fn assumed_of_mass(&self) -> Option<&'static str> {
        let mut cells = self.mesh.cells.iter();
        cells.any(|cells| cells.vtk_type == 13).then_some(
            "The masses of the wedges are lumped with six points. An installed element can have other \
             points for its mass, which the run does not say. That matters for distorted elements only.",
        )
    }

    pub fn analysis(&self) -> Result<Analysis, String> {
        match (self.given.analysis, &self.results.analysis) {
            (Some(given), _) => Ok(given),
            (None, Some(Ok(own))) => Ok(*own),
            (None, Some(Err(reason))) => Err(format!(
                "Studio cannot read whether the run is static or dynamic: {reason}. Say it."
            )),
            (None, None) => {
                Err("The run does not say whether it is static or dynamic. Say it.".into())
            }
        }
    }

    /// The accelerations, in a dynamic run.
    pub fn acceleration(&self) -> Result<Option<Known<'a>>, String> {
        match self.analysis()? {
            Analysis::Static => Ok(None),
            Analysis::Dynamic => self.field(ACCELERATION).map(Some).map_err(|missing| {
                format!(
                    "This run is dynamic, so forces on nodes need the accelerations too. {missing}"
                )
            }),
        }
    }

    /// Whether the run itself names the law of a region.
    fn has_own_law(&self, region: i64) -> bool {
        let own = self.own.iter();
        let mut own = own.filter(|material| material.region.is_none_or(|own| own == region));
        own.any(|material| material.law.is_some())
    }

    fn material(&self, region: i64) -> Result<&Material, String> {
        let of = |wanted: Option<i64>| self.materials.iter().find(|m| m.region == wanted);
        of(Some(region)).or_else(|| of(None)).ok_or_else(|| {
            let mut all = self.mesh.materials.iter();
            let unread = all.find_map(|m| m.as_ref().err());
            let unread =
                unread.map(|reason| format!("The run has one that cannot be read: {reason}."));
            let why = self.unclear.clone().or(unread);
            format!(
                "The material of {} is not known.{}",
                self.name_of(region),
                why.map(|why| format!(" {why}")).unwrap_or_default()
            )
        })
    }

    /// The index says that these regions are of one material: it has the same number in all of them, or there is one
    /// entry for the whole mesh.
    pub fn are_of_one(&self, regions: &BTreeSet<i64>) -> bool {
        let all: Result<Vec<&Material>, _> = regions.iter().map(|n| self.material(*n)).collect();
        all.is_ok_and(|all| {
            all.windows(2).all(|two| {
                std::ptr::eq(two[0], two[1])
                    || (two[0].number.is_some() && two[0].number == two[1].number)
            })
        })
    }

    pub fn name_of(&self, region: i64) -> String {
        match self.mesh.element_region {
            Some(_) => self.mesh.region_words(region),
            None => "the mesh".into(),
        }
    }

    pub fn densities(
        &self,
        regions: &BTreeSet<i64>,
    ) -> Result<BTreeMap<i64, Constant<'_>>, String> {
        let of_region = |region: &i64| {
            let material = self.material(*region)?;
            material.check_density()?;
            let value = (material.density)
                .ok_or_else(|| format!("The density of {} is not known.", self.name_of(*region)))?;
            let unit = material.density_unit.as_deref();
            Ok((*region, Constant { value, unit }))
        };
        regions.iter().map(of_region).collect()
    }

    /// The constants of a linear elastic law, where the stress alone gives the stored energy.
    pub fn elastic(&self, regions: &BTreeSet<i64>) -> Result<BTreeMap<i64, Elastic<'_>>, String> {
        self.elastic_of(regions, false)
    }

    /// The same for a material that can be damaged, for the places where it is not. The caller has to find
    /// these.
    pub fn elastic_where_whole(
        &self,
        regions: &BTreeSet<i64>,
    ) -> Result<BTreeMap<i64, Elastic<'_>>, String> {
        self.elastic_of(regions, true)
    }

    /// The law is elastic with known constants, so half of stress times strain is the energy that the material
    /// can give back. A work density of the run is that too, or more where damage has taken up some of it.
    /// With large deformation half of stress times strain holds for one elastic law only, so a work density goes
    /// first where nothing can be damaged.
    pub fn gives_its_energy(&self, regions: &BTreeSet<i64>, can_be_damaged: bool) -> bool {
        let is_elastic = |region: &i64| {
            matches!(
                self.law(*region),
                Some(Law::Elastic | Law::ElasticWithDamage)
            )
        };
        let is_damaged = |region: &i64| {
            self.has_damage(*region) || self.law(*region) == Some(&Law::ElasticWithDamage)
        };
        let stress = self.stress().ok();
        let is_large = self.results.deformation == Some(Deformation::Large)
            || stress.is_some_and(|stress| stress.measure != Measure::SmallStrain);
        regions.iter().all(is_elastic)
            && (!is_large || regions.iter().any(is_damaged))
            && self.elastic_of(regions, can_be_damaged).is_ok()
    }

    /// What the case says that a crack takes up, for each phase field of a region.
    pub fn toughness(&self, region: i64) -> &[Toughness] {
        self.material(region).map_or(&[], |own| &own.toughness)
    }

    fn elastic_of(
        &self,
        regions: &BTreeSet<i64>,
        can_be_damaged: bool,
    ) -> Result<BTreeMap<i64, Elastic<'_>>, String> {
        let stress = self.field(STRESS).ok().and_then(|stress| stress.unit);
        let has_unit = units::is_known(Kind::Stress, stress);
        let of_region = |region: &i64| {
            let (material, name) = (self.material(*region)?, self.name_of(*region));
            let reason = match &material.law {
                _ if material.has_damage == Some(true) && !can_be_damaged => DAMAGED,
                None => "does not name its law",
                Some(Law::Unknown(law)) => {
                    &format!("has the law {law:?}, which Studio does not know")
                }
                Some(Law::Hyperelastic) => "is hyperelastic",
                Some(Law::Porous | Law::Other) => match &material.kind {
                    Some(kind) => &format!(
                        "has a law that Studio does not know well enough: the run says {kind:?}"
                    ),
                    None => "has a law that Studio does not know well enough",
                },
                _ if material.is_anisotropic == Some(true) => "is not isotropic",
                _ if material.is_variable == Some(true) => "has constants that vary",
                Some(Law::ElasticWithDamage) if !can_be_damaged => DAMAGED,
                _ if material.has_equation_of_state == Some(true) => {
                    "has an equation of state, whose pressure holds heat too"
                }
                _ => "",
            };
            if !reason.is_empty() {
                return Err(format!(
                    "No stored energy follows from the stress alone, because the material of {name} {reason}."
                ));
            }
            material.check_elastic()?;
            match (material.youngs_modulus, material.poissons_ratio) {
                (Some(value), Some(ratio)) => {
                    let unit = material.modulus_unit.as_deref();
                    // The stress is divided by it, so an unknown factor between them is an error.
                    match (has_unit, units::is_known(Kind::Modulus, unit)) {
                        (true, false) => Err(format!(
                            "Stored energy needs the unit of Young's modulus of {name}, because the \
                             stress has one."
                        )),
                        (false, true) => Err(format!(
                            "Stored energy needs the unit of the stress, because Young's modulus of \
                             {name} has one."
                        )),
                        _ => Ok((*region, (Constant { value, unit }, ratio))),
                    }
                }
                _ => Err(format!(
                    "Young's modulus and Poisson's ratio of {name} are not both known."
                )),
            }
        };
        regions.iter().map(of_region).collect()
    }

    /// The equivalent plastic strain, where the plastic work is Mises stress times its increment.
    pub fn plastic_strain(&self, regions: &BTreeSet<i64>) -> Result<Known<'a>, String> {
        for region in regions {
            let material = self.material(*region)?;
            if material.has_kinematic_hardening == Some(true) {
                return Err(format!(
                    "The material of {} has kinematic hardening. Its plastic work is not Mises stress \
                     times plastic strain.",
                    self.name_of(*region)
                ));
            }
            if !matches!(material.law, Some(Law::VonMises | Law::Elastic)) {
                return Err(format!(
                    "Plastic work from the Mises stress holds for materials after von Mises only. The \
                     material of {} is not named as one{}.",
                    self.name_of(*region),
                    (material.kind.as_ref())
                        .map(|kind| format!(": the run says {kind:?}"))
                        .unwrap_or_default()
                ));
            }
            // In an index a mark that is left out means no. A user who names the law has not said so.
            if self.asks_for_hardening(*region) && material.has_kinematic_hardening.is_none() {
                return Err(format!(
                    "Nobody has said whether the material of {} has kinematic hardening. Its plastic \
                     work would then be another one. Say it.",
                    self.name_of(*region)
                ));
            }
        }
        self.field(facts::PLASTIC_STRAIN)
    }

    /// The field with the work of the stress, when somebody names one.
    pub fn work_density(&self) -> Result<Option<Known<'a>>, String> {
        self.density_of_work(facts::WORK_DENSITY)
    }

    /// The same for one of the quantities that are work for each volume before any displacement.
    pub fn density_of_work(&self, quantity: &'static str) -> Result<Option<Known<'a>>, String> {
        let is_it = |(_, field): (&str, &Field)| field.quantity.as_deref() == Some(quantity);
        let is_named = self.given.fields.contains_key(quantity) || self.all_fields().any(is_it);
        is_named.then(|| self.field(quantity)).transpose()
    }

    pub fn law(&self, region: i64) -> Option<&Law> {
        self.material(region).ok()?.law.as_ref()
    }

    pub fn has_damage(&self, region: i64) -> bool {
        (self.material(region)).is_ok_and(|material| material.has_damage == Some(true))
    }

    /// What the run calls a material whose law it does not settle.
    pub fn kind(&self, region: i64) -> Option<&str> {
        self.material(region).ok()?.kind.as_deref()
    }

    pub fn is_linear(&self, region: i64) -> bool {
        matches!(self.law(region), Some(Law::Elastic | Law::VonMises))
    }

    pub fn is_plastic(&self, regions: &BTreeSet<i64>) -> bool {
        let mut laws = regions.iter().map(|region| self.law(*region));
        laws.any(|law| law == Some(&Law::VonMises))
    }

    pub fn hardening(&self, region: i64) -> Option<bool> {
        self.material(region).ok()?.has_kinematic_hardening
    }

    /// Young's modulus, with whether its unit is known, and Poisson's ratio, where Studio can use them.
    pub fn moduli(&self, region: i64) -> (Option<(f64, bool)>, Option<f64>) {
        let Ok(material) = self.material(region) else {
            return (None, None);
        };
        let is_known = units::is_known(Kind::Modulus, material.modulus_unit.as_deref());
        let modulus = material.youngs_modulus.filter(|x| facts::is_modulus(*x));
        let ratio = material.poissons_ratio.filter(|x| facts::is_ratio(*x));
        (modulus.map(|value| (value, is_known)), ratio)
    }

    /// Whether the user has to say if the yield surface of a region moves.
    pub fn asks_for_hardening(&self, region: i64) -> bool {
        self.law(region) == Some(&Law::VonMises) && !self.has_own_law(region)
    }

    /// A stress for energies at the integration points: one that belongs to a volume of the body.
    pub fn true_stress(&self) -> Result<Stress<'a>, String> {
        let stress = self.stress()?;
        match stress.measure {
            Measure::FirstPiola => Err(
                "Stored energy and plastic work need a Cauchy or small strain \
                                        stress, not a first Piola-Kirchhoff one."
                    .into(),
            ),
            _ => {
                for cells in &self.mesh.cells {
                    self.rule(cells, stress.points)?;
                }
                Ok(stress)
            }
        }
    }
}

/// The units of length, mass and time that the user has named for the whole run. The error says that the
/// run itself names another unit.
fn system_of(results: &Results, given: &Given) -> Result<Option<[f64; 3]>, String> {
    let Some(name) = &given.units else {
        return Ok(None);
    };
    let Some(system) = units::system(name)? else {
        return Ok(None);
    };
    let other = named_units(results).find(|(kind, unit)| {
        let wanted = units::name_in(*kind, system);
        let factor = |unit| units::in_si(*kind, unit);
        factor(unit) != wanted.and_then(factor)
    });
    match other {
        Some((what, unit)) => Err(format!(
            "The run names the unit {unit:?} for a {}, which is not one of {name}. Name each unit.",
            what.words()
        )),
        None => Ok(Some(system)),
    }
}

/// The unit of the times of a run. A run does not name it, so it follows from its other units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeUnit {
    pub in_si: f64,
    /// The user has named the units of the whole run.
    pub is_given: bool,
}

impl TimeUnit {
    /// `None` when nothing tells it.
    pub fn of(results: &Results, given: &Given) -> Result<Option<Self>, String> {
        let is = |is_given: bool| move |in_si: f64| Self { in_si, is_given };
        Ok(match system_of(results, given)? {
            Some([_, _, time]) => Some(time).map(is(true)),
            None => units::time_with(named_units(results)).map(is(false)),
        })
    }

    pub fn name(&self) -> &'static str {
        if self.in_si == 1. {
            "s"
        } else {
            "ms"
        }
    }
}

/// A field with what the user has said about it, and the unit of length, for a run with a mesh or a
/// grid.
pub fn with_answers(
    results: &Results,
    given: &Given,
    name: &str,
    field: &Field,
) -> Result<(Field, Option<String>), String> {
    let system = system_of(results, given)?;
    let in_system = |kind| Some(units::name_in(kind, system?)?.to_string());
    let quantity = quantity_of(given, name, field);
    let own = quantity.and_then(|quantity| given.fields.get(quantity));
    let own = own.filter(|own| own.name == name);
    let unit = own.and_then(|own| own.unit.clone());
    let measure = own.and_then(|own| own.measure.clone());
    let length = given.length_unit.as_deref().or(length_unit_of(results));
    let length = length.map(String::from);
    let of_system = || in_system(units::kind_of(quantity?)?);
    let named = Field {
        unit: unit.or(field.unit.clone()).or_else(of_system),
        measure: measure.or(field.measure.clone()),
        quantity: quantity.map(String::from),
        ..field.clone()
    };
    Ok((named, length.or_else(|| in_system(Kind::Length))))
}

/// What a field is, from the user or from the run.
pub fn quantity_of<'a>(given: &'a Given, name: &str, field: &'a Field) -> Option<&'a str> {
    let mut fields = given.fields.iter();
    let of_user = fields.find(|(_, field)| field.name == name);
    of_user.map_or(field.quantity.as_deref(), |(quantity, _)| Some(quantity))
}

/// As the run names it.
pub fn length_unit_of(results: &Results) -> Option<&str> {
    match &results.shape {
        Shape::Mesh(mesh) => mesh.length_unit.as_deref(),
        Shape::Grid(grid) => grid.length_unit.as_deref(),
    }
}

/// The run itself has a unit for something that has one.
pub fn has_named_units(results: &Results) -> bool {
    named_units(results).next().is_some()
}

/// The units that the run itself names and Studio knows, for what an analysis takes from it.
fn named_units(results: &Results) -> impl Iterator<Item = (Kind, &str)> {
    let mesh = match &results.shape {
        Shape::Mesh(mesh) => Some(mesh),
        Shape::Grid(_) => None,
    };
    let length = length_unit_of(results).map(|unit| (Kind::Length, unit));
    let materials = mesh
        .into_iter()
        .flat_map(|mesh| mesh.materials.iter().flatten());
    let of_materials = materials.flat_map(|material| {
        let density = material.density_unit.as_deref();
        let modulus = material.modulus_unit.as_deref();
        [
            density.map(|unit| (Kind::Density, unit)),
            modulus.map(|unit| (Kind::Modulus, unit)),
        ]
    });
    let fields = results.steps.iter().flat_map(|step| step.fields.values());
    let of_fields = fields.filter_map(|field| {
        let kind = units::kind_of(field.quantity.as_deref()?)?;
        Some((kind, field.unit.as_deref()?))
    });
    let all = length
        .into_iter()
        .chain(of_materials.flatten())
        .chain(of_fields);
    all.filter(|(kind, unit)| units::is_known(*kind, Some(unit)))
}
const DAMAGED: &str = "has damage, which lowers its stiffness";

/// Materials with other words about them: those of the same region, or of all for one without a
/// region, which is that of the whole mesh too. What is said later goes first, constant by constant, and
/// the rest stays.
fn joined<'a>(own: impl Iterator<Item = &'a Material>, given: &[Material]) -> Vec<Material> {
    let mut all: Vec<Material> = own.cloned().collect();
    for new in given {
        let at = |region| all.iter().position(|m: &Material| m.region == region);
        match (new.region, at(new.region), at(None)) {
            (None, _, whole) => {
                all.iter_mut().for_each(|m| m.take(new));
                if whole.is_none() {
                    all.push(new.clone());
                }
            }
            (_, Some(own), _) => all[own].take(new),
            (Some(_), None, Some(whole)) => {
                let mut own = all[whole].clone();
                own.region = new.region;
                own.take(new);
                all.push(own);
            }
            _ => all.push(new.clone()),
        }
    }
    all
}
